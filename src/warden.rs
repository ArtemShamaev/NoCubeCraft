//! The Warden: blind, strong and patient. It rises out of the floor when someone shrieks
//! too often, follows the latest vibration it hears (steps, digging, arrows, blasts, shrieks),
//! sniffs slowly towards players close by, and shoots a sonic boom through the rock when it
//! can't reach one. With no vibrations for a minute it burrows away.

use bevy::prelude::*;
use bevy_replicon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{
    AppState, Creative,
    body::{Body, MoveBodies},
    effects::Debris,
    mobs::{Mob, MobKind},
    net::AvatarOf,
    player::{self, Player},
    sculk::{self, FxAssets, Shriek, Vibration},
    sound::{PlaySound, Sfx},
    survival::{Hurt, Vitals},
    terrain::Material,
};

/// Vibrations this close are heard.
const HEARING: f32 = 26.0;
/// It smells players this close even when they make no sound, and walks slowly towards them.
const SNIFF: f32 = 12.0;
/// Seconds after the last vibration while it still runs; later it only shuffles.
const ALERT_SECS: f32 = 14.0;
/// Seconds without a vibration before it burrows away, and how long burrowing takes.
const BURROW_AFTER: f32 = 60.0;
const BURROW_SECS: f32 = 2.5;
const EMERGE_SECS: f32 = 3.2;
const REACH: f32 = 2.4;
const HIT_DAMAGE: f32 = 12.0;
const HIT_SECS: f32 = 1.6;
const BOOM_RANGE: f32 = 16.0;
const BOOM_DAMAGE: f32 = 9.0;
const BOOM_WINDUP: f32 = 1.3;
const BOOM_SECS: f32 = 4.5;
/// Seconds of failing to get closer before it gives up walking and booms.
const STUCK_SECS: f32 = 1.5;
const HEIGHT: f32 = 2.9;
/// Speeds (m/s) when it has a target and when it only sniffs.
const RUN: f32 = 5.2;
const WALK: f32 = 1.0;

pub struct WardenPlugin;

impl Plugin for WardenPlugin {
    fn build(&self, app: &mut App) {
        app.replicate::<Warden>()
            .add_server_message::<SonicBoom>(Channel::Ordered)
            .add_systems(
                Update,
                (adopt, think)
                    .chain()
                    .before(MoveBodies)
                    .run_if(in_state(AppState::Game))
                    .run_if(|time: Res<Time<Virtual>>| !time.is_paused())
                    .run_if(crate::net::authority),
            )
            .add_systems(
                Update,
                (rise.after(crate::mobs::swell), show_boom)
                    .run_if(in_state(AppState::Game)),
            );
    }
}

#[derive(Component, Serialize, Deserialize, Default, Clone)]
pub struct Warden {
    /// Seconds left of rising out of the floor.
    emerging: f32,
    /// Seconds left of sinking back into it.
    burrowing: Option<f32>,
    since_vibration: f32,
    /// Where the last vibration came from, or the player it sniffs after.
    target: Option<Vec3>,
    hit_cooldown: f32,
    /// Seconds spent walking without getting closer.
    stuck: f32,
    /// Seconds until the sonic boom goes off, and until it may charge another.
    boom: Option<f32>,
    boom_cooldown: f32,
}

/// A sonic boom from one point to another, for everyone to see and hear.
#[derive(Message, Serialize, Deserialize, Clone, Copy)]
struct SonicBoom {
    from: Vec3,
    to: Vec3,
}

/// Wardens just made (by shrieks or the console) start out rising.
fn adopt(
    mut commands: Commands,
    new: Query<(Entity, &Mob, &Transform), Without<Warden>>,
    mut debris: MessageWriter<Debris>,
    mut sounds: MessageWriter<PlaySound>,
) {
    for (entity, mob, transform) in &new {
        if mob.kind != MobKind::Warden {
            continue;
        }
        // Summoned by the console in broad view: rise all the same.
        commands.entity(entity).insert(Warden { emerging: EMERGE_SECS, ..default() });
        for i in 0..6 {
            let a = i as f32 * std::f32::consts::TAU / 6.0;
            let at = transform.translation + Vec3::new(a.cos(), 0.3, a.sin()) * 0.9;
            debris.write(Debris { at, size: 0.8, material: Material::Deepslate });
        }
        sounds.write(PlaySound::at(Sfx::Growl, transform.translation + Vec3::Y));
    }
}

#[allow(clippy::too_many_arguments)]
fn think(
    mut commands: Commands,
    time: Res<Time>,
    creative: Res<Creative>,
    mut vitals: ResMut<Vitals>,
    mut wardens: Query<(Entity, &mut Warden, &mut Mob, &mut Body, &mut Transform), Without<Player>>,
    mut host: Query<(&Transform, Option<&mut Body>), (With<Player>, Without<Warden>)>,
    guests: Query<(&Transform, &AvatarOf), (Without<Player>, Without<Warden>)>,
    mut vibrations: MessageReader<Vibration>,
    mut shrieks: MessageReader<Shriek>,
    (mut hurts, mut booms, mut sounds): (
        MessageWriter<ToClients<Hurt>>,
        MessageWriter<ToClients<SonicBoom>>,
        MessageWriter<PlaySound>,
    ),
) {
    let dt = time.delta_secs();
    let mut heard: Vec<Vec3> = vibrations.read().map(|v| v.at).collect();
    heard.extend(shrieks.read().map(|s| s.target));
    let mut players: Vec<(ClientId, Vec3)> = guests.iter().map(|(t, a)| (a.0, t.translation)).collect();
    players.extend(host.iter().filter(|(_, b)| b.is_some()).map(|(t, _)| (ClientId::Server, t.translation)));
    if creative.0 {
        players.retain(|(id, _)| *id != ClientId::Server);
    }

    for (entity, mut warden, mob, mut body, mut transform) in &mut wardens {
        let here = transform.translation;
        warden.hit_cooldown = (warden.hit_cooldown - dt).max(0.0);
        warden.boom_cooldown = (warden.boom_cooldown - dt).max(0.0);
        body.wish = Vec3::ZERO;
        body.jump = false;
        if !mob.alive() {
            continue;
        }
        if warden.emerging > 0.0 {
            warden.emerging -= dt;
            continue;
        }
        if let Some(left) = &mut warden.burrowing {
            *left -= dt;
            if *left <= 0.0 {
                commands.entity(entity).despawn();
            }
            continue;
        }
        let closest = heard.iter().copied().filter(|p| p.distance(here) < HEARING);
        if let Some(at) = closest.min_by(|a, b| a.distance(here).total_cmp(&b.distance(here))) {
            // The latest sound wins; of several at once, the closest.
            warden.target = Some(at);
            warden.since_vibration = 0.0;
        } else {
            warden.since_vibration += dt;
        }
        if warden.since_vibration > BURROW_AFTER {
            warden.burrowing = Some(BURROW_SECS);
            continue;
        }

        let nearest = players
            .iter()
            .copied()
            .min_by(|a, b| a.1.distance(here).total_cmp(&b.1.distance(here)))
            .filter(|(_, p)| p.distance(here) < SNIFF.max(BOOM_RANGE));
        // Even a creeping player is smelled when close.
        if let Some((_, p)) = nearest
            && p.distance(here) < SNIFF
            && warden.target.is_none_or(|t| t.distance(here) < 1.5)
        {
            warden.target = Some(p);
        }
        let alert = warden.since_vibration < ALERT_SECS;
        let flat_to = |p: Vec3| (p - here).with_y(0.0);

        // Sonic boom: charging, or about to.
        if let Some(left) = &mut warden.boom {
            *left -= dt;
            if let Some((_, p)) = nearest {
                face(&mut transform, flat_to(p), dt);
            }
            if *left <= 0.0 {
                warden.boom = None;
                warden.boom_cooldown = BOOM_SECS;
                let from = here + Vec3::Y * HEIGHT * 0.75;
                for &(id, p) in &players {
                    let chest = p + Vec3::Y * player::HEIGHT * 0.5;
                    if chest.distance(from) > BOOM_RANGE + 4.0 {
                        continue;
                    }
                    booms.write(ToClients { targets: SendTargets::All, message: SonicBoom { from, to: chest } });
                    let push = (chest - from).with_y(0.0).normalize_or_zero() * 5.0 + Vec3::Y * 3.0;
                    hurt(id, BOOM_DAMAGE, push, &mut vitals, &mut host, &mut hurts);
                }
            }
            continue;
        }
        if let Some((_, p)) = nearest
            && alert
            && warden.boom_cooldown <= 0.0
            && warden.stuck > STUCK_SECS
            && p.distance(here) < BOOM_RANGE
        {
            warden.boom = Some(BOOM_WINDUP);
            warden.stuck = 0.0;
            sounds.write(PlaySound::at(Sfx::Growl, here + Vec3::Y * 2.0));
            continue;
        }

        // Bite whoever is within reach, seen or not.
        if let Some((id, p)) = nearest
            && flat_to(p).length() < REACH
            && (p.y - here.y).abs() < 2.6
        {
            if warden.hit_cooldown <= 0.0 {
                warden.hit_cooldown = HIT_SECS;
                let push = flat_to(p).normalize_or_zero() * 6.0 + Vec3::Y * 4.0;
                hurt(id, HIT_DAMAGE, push, &mut vitals, &mut host, &mut hurts);
                sounds.write(PlaySound::at(Sfx::Hit, p + Vec3::Y));
            }
            face(&mut transform, flat_to(p), dt);
            continue;
        }

        let Some(target) = warden.target else { continue };
        let to = flat_to(target);
        if to.length() < 1.0 {
            warden.target = None;
            warden.stuck = 0.0;
            continue;
        }
        let speed = if alert { RUN } else { WALK };
        let wish = to.normalize_or_zero() * speed;
        body.wish = wish;
        // Hop up what is in the way, and give up on what can't be climbed.
        let blocked = body.velocity.with_y(0.0).length() < speed * 0.3;
        body.jump = blocked && body.ground_normal.is_some();
        warden.stuck = if blocked && alert { warden.stuck + dt } else { (warden.stuck - dt).max(0.0) };
        face(&mut transform, to, dt);
    }
}

fn face(transform: &mut Transform, direction: Vec3, dt: f32) {
    if direction.length() > 0.1 {
        let target = Quat::from_rotation_y((-direction.x).atan2(-direction.z));
        transform.rotation = transform.rotation.slerp(target, 1.0 - (-6.0 * dt).exp());
    }
}

/// Hurts the host directly or a guest by message.
fn hurt(
    id: ClientId,
    amount: f32,
    push: Vec3,
    vitals: &mut Vitals,
    host: &mut Query<(&Transform, Option<&mut Body>), (With<Player>, Without<Warden>)>,
    hurts: &mut MessageWriter<ToClients<Hurt>>,
) {
    if id == ClientId::Server {
        vitals.damage(amount);
        if let Some(mut body) = host.iter_mut().find_map(|(_, b)| b) {
            body.velocity += push;
            body.ground_normal = None;
        }
    } else {
        hurts.write(ToClients { targets: SendTargets::Single(id), message: Hurt { amount, push, levitate: 0.0 } });
    }
}

/// While it rises or burrows, the Warden's body is lowered into the floor.
fn rise(wardens: Query<(&Warden, &Children)>, mut parts: Query<&mut Transform>) {
    for (warden, children) in &wardens {
        let sunk = if warden.emerging > 0.0 {
            warden.emerging / EMERGE_SECS
        } else {
            warden.burrowing.map_or(0.0, |left| 1.0 - left / BURROW_SECS)
        };
        let Some(&first) = children.first() else { continue };
        if let Ok(mut t) = parts.get_mut(first) {
            t.translation.y = -(HEIGHT + 0.2) * sunk.clamp(0.0, 1.0);
        }
    }
}

fn show_boom(
    mut commands: Commands,
    mut booms: MessageReader<SonicBoom>,
    assets: Res<FxAssets>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut sounds: MessageWriter<PlaySound>,
) {
    for boom in booms.read() {
        sculk::beam(&mut commands, &assets, &mut materials, boom.from, boom.to);
        let dir = (boom.to - boom.from).normalize_or_zero();
        for i in 1..6 {
            let at = boom.from + (boom.to - boom.from) * (i as f32 / 6.0);
            sculk::ring(&mut commands, &assets, &mut materials, at, dir, 1.6, 0.6, i as f32 * 0.06);
        }
        sounds.write(PlaySound::at(Sfx::Explode, boom.from));
        sounds.write(PlaySound::at(Sfx::Explode, boom.to));
    }
}
