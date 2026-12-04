//! Things of the Ender: pearls thrown to teleport, eyes thrown to find strongholds and set into
//! portal frames, and endermen, who step out of the way of whatever hurts them.

use std::f32::consts::{PI, TAU};

use bevy::{light::NotShadowCaster, prelude::*};
use bevy_replicon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{
    AppState, Creative, Mode,
    body::{Body, MoveBodies},
    drops::Drop,
    effects::Debris,
    end,
    hud::Toast,
    items::{Inventory, Item},
    mobs::{Mob, MobKind, rand01},
    player::{self, Player, PlayerCamera},
    sound::{PlaySound, Sfx},
    survival::Vitals,
    terrain::{Material, Terrain},
};

const REACH: f32 = 5.0;
const PEARL_SPEED: f32 = 20.0;
const PEARL_GRAVITY: f32 = 20.0;
/// Health a pearl's landing costs.
const PEARL_DAMAGE: f32 = 5.0;
/// An eye flies this long towards a stronghold, at most this far, and then falls.
const EYE_FLIGHT_SECS: f32 = 2.0;
const EYE_REACH: f32 = 48.0;
const EYE_HEIGHT: f32 = 6.0;
/// Chance that a fallen eye can be picked up again.
const EYE_SURVIVES: f32 = 0.8;
const BLINK_SECS: f32 = 1.5;
const WATER_DAMAGE: f32 = 3.0;

pub struct EnderPlugin;

impl Plugin for EnderPlugin {
    fn build(&self, app: &mut App) {
        app.add_client_message::<Throw>(Channel::Ordered)
            .add_server_message::<Warp>(Channel::Ordered)
            .replicate::<ThrownLook>()
            .add_observer(show_thrown)
            .add_systems(Startup, setup)
            .add_systems(Update, use_items.run_if(in_state(Mode::Playing)))
            .add_systems(Update, warp.run_if(in_state(AppState::Game)))
            .add_systems(
                Update,
                (launch, fly).chain().after(MoveBodies).run_if(in_state(AppState::Game)).run_if(crate::net::authority),
            )
            .add_systems(Update, blink.run_if(in_state(AppState::Game)).run_if(crate::net::authority));
    }
}

/// A player throwing a pearl or an eye.
#[derive(Message, Serialize, Deserialize, Clone, Copy)]
pub struct Throw {
    pub eye: bool,
    pub from: Vec3,
    pub direction: Vec3,
}

/// A pearl landed: the thrower goes there, and is hurt.
#[derive(Message, Serialize, Deserialize)]
struct Warp {
    to: Vec3,
    damage: f32,
}

/// What a flying pearl or eye is, for everyone to see; the flight is the host's business.
#[derive(Component, Serialize, Deserialize)]
struct ThrownLook {
    eye: bool,
}

#[derive(Component)]
struct Flight {
    owner: ClientId,
    velocity: Vec3,
    age: f32,
    /// For eyes: where the flight began and how far it goes, towards where.
    start: Vec3,
    way: Vec2,
    reach: f32,
}

#[derive(Resource)]
struct Looks {
    ball: Handle<Mesh>,
    pearl: Handle<StandardMaterial>,
    eye: Handle<StandardMaterial>,
}

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let glow = |color: Color, emissive: LinearRgba| StandardMaterial { base_color: color, emissive, ..default() };
    commands.insert_resource(Looks {
        ball: meshes.add(Sphere::new(0.5).mesh().ico(2).expect("small subdivision count")),
        pearl: materials.add(glow(Color::srgb(0.1, 0.5, 0.45), LinearRgba::rgb(0.2, 2.0, 1.6))),
        eye: materials.add(glow(Color::srgb(0.2, 0.7, 0.4), LinearRgba::rgb(0.6, 4.0, 2.0))),
    });
}

fn show_thrown(add: On<Add<ThrownLook>>, mut commands: Commands, looks_of: Query<&ThrownLook>, looks: Res<Looks>) {
    let Ok(thrown) = looks_of.get(add.entity) else { return };
    let (material, size) =
        if thrown.eye { (looks.eye.clone(), 0.3) } else { (looks.pearl.clone(), 0.22) };
    commands.entity(add.entity).insert(Visibility::default()).with_children(|p| {
        p.spawn((
            Mesh3d(looks.ball.clone()),
            MeshMaterial3d(material),
            Transform::from_scale(Vec3::splat(size)),
            NotShadowCaster,
        ));
        p.spawn(PointLight { color: Color::srgb(0.4, 1.0, 0.7), intensity: 40_000.0, range: 6.0, ..default() });
    });
}

/// Right button with a pearl or an eye: throw it; an eye aimed at a portal frame goes into it.
fn use_items(
    mouse: Res<ButtonInput<MouseButton>>,
    cursor: Single<&bevy::window::CursorOptions>,
    creative: Res<Creative>,
    camera: Single<&GlobalTransform, With<PlayerCamera>>,
    alive: Query<(), (With<Player>, With<Body>)>,
    mut inventory: ResMut<Inventory>,
    mut terrain: ResMut<Terrain>,
    mut toast: ResMut<Toast>,
    mut throws: MessageWriter<Throw>,
    mut sounds: MessageWriter<PlaySound>,
) {
    if !mouse.just_pressed(MouseButton::Right) || !player::cursor_grabbed(&cursor) || alive.is_empty() {
        return;
    }
    let Some(item) = inventory.selected().map(|s| s.item).filter(|i| matches!(i, Item::EnderPearl | Item::EyeOfEnder))
    else {
        return;
    };
    let (origin, forward) = (camera.translation(), *camera.forward());
    if item == Item::EyeOfEnder
        && let Some(hit) = terrain.raycast(origin, forward, REACH)
        && let Some(metre) = end::frame_at(&terrain, hit.cell)
    {
        if terrain.block(hit.cell).material == Material::EndPortalFrameEye {
            toast.show("В этой рамке уже есть око".into());
            return;
        }
        end::put_eye(&mut terrain, metre);
        sounds.write(PlaySound::at(Sfx::Portal, (metre.as_vec3() + 0.5) * 4.0 * crate::terrain::CELL));
        if !creative.0 {
            inventory.consume_selected(1);
        }
        return;
    }
    if !creative.0 {
        inventory.consume_selected(1);
    }
    let eye = item == Item::EyeOfEnder;
    throws.write(Throw { eye, from: origin + forward * 0.4, direction: forward });
    sounds.write(PlaySound::at(Sfx::Bow, origin));
    if eye {
        toast.show("Око Края летит к ближайшей крепости".into());
    }
}

fn launch(mut commands: Commands, mut throws: MessageReader<FromClient<Throw>>, terrain: Res<Terrain>) {
    for FromClient { client_id, message } in throws.read() {
        let Throw { eye, from, direction } = *message;
        let (velocity, way, reach) = if eye {
            let to = terrain.nearest_stronghold(from.xz()).center() - from.xz();
            let reach = if to.length() < 8.0 { 0.0 } else { to.length().min(EYE_REACH) };
            (Vec3::ZERO, to.normalize_or_zero(), reach)
        } else {
            (direction.normalize_or_zero() * PEARL_SPEED, Vec2::ZERO, 0.0)
        };
        commands.spawn((
            DespawnOnExit(AppState::Game),
            Replicated,
            ThrownLook { eye },
            Flight { owner: *client_id, velocity, age: 0.0, start: from, way, reach },
            Transform::from_translation(from),
        ));
    }
}

/// Moves pearls and eyes along their paths.
fn fly(
    mut commands: Commands,
    time: Res<Time>,
    terrain: Res<Terrain>,
    mut things: Query<(Entity, &ThrownLook, &mut Flight, &mut Transform)>,
    mut warps: MessageWriter<ToClients<Warp>>,
    mut drops: MessageWriter<Drop>,
    mut debris: MessageWriter<Debris>,
    mut sounds: MessageWriter<PlaySound>,
) {
    let dt = time.delta_secs();
    for (entity, look, mut flight, mut transform) in &mut things {
        flight.age += dt;
        let from = transform.translation;
        if look.eye {
            if flight.age < EYE_FLIGHT_SECS {
                let s = flight.age / EYE_FLIGHT_SECS;
                let along = flight.reach * s * (2.0 - s);
                let rise = EYE_HEIGHT * (s * PI * 0.9).sin();
                transform.translation = flight.start + Vec3::new(flight.way.x * along, rise, flight.way.y * along);
                continue;
            }
            flight.velocity.y -= 14.0 * dt;
            let step = flight.velocity * dt;
            if terrain.raycast(from, Vec3::NEG_Y, step.length() + 0.2).is_none() && flight.age < 12.0 {
                transform.translation += step;
                continue;
            }
            commands.entity(entity).despawn();
            let seed = entity.to_bits() as u32 ^ (flight.age * 1000.0) as u32;
            if rand01(seed) < EYE_SURVIVES {
                drops.write(Drop::pop(Item::EyeOfEnder, 1, from, seed));
            } else {
                debris.write(Debris { at: from, size: 0.4, material: Material::EndStone });
                sounds.write(PlaySound::at(Sfx::Hit, from));
            }
            continue;
        }
        flight.velocity.y -= PEARL_GRAVITY * dt;
        let step = flight.velocity * dt;
        let Ok(dir) = Dir3::new(step) else { continue };
        match terrain.raycast(from, *dir, step.length()) {
            Some(hit) => {
                let point = from + *dir * hit.distance;
                let normal = hit.normal.as_vec3();
                let feet = point + normal * 0.4 - Vec3::Y * if hit.normal.y == 0 { 0.8 } else { 0.0 };
                warps.write(ToClients {
                    targets: SendTargets::Single(flight.owner),
                    message: Warp { to: feet, damage: PEARL_DAMAGE },
                });
                commands.entity(entity).despawn();
            }
            None if flight.age > 12.0 => commands.entity(entity).despawn(),
            None => transform.translation += step,
        }
    }
}

/// The thrower arrives where the pearl landed, a little the worse for it.
fn warp(
    mut commands: Commands,
    mut warps: MessageReader<Warp>,
    creative: Res<Creative>,
    mut vitals: ResMut<Vitals>,
    mut player: Query<(Entity, &mut Transform), (With<Player>, With<Body>)>,
    mut sounds: MessageWriter<PlaySound>,
) {
    for Warp { to, damage } in warps.read() {
        let Ok((entity, mut transform)) = player.single_mut() else { continue };
        player::teleport(&mut commands, entity, &mut transform, *to);
        if !creative.0 {
            vitals.damage(*damage);
        }
        sounds.write(PlaySound::ui(Sfx::Portal));
    }
}

/// Cooldown after an enderman has stepped aside.
#[derive(Component)]
struct Blinked(f32);

/// A spot to stand within a few strides of `from`, if the ground there is dry and roomy.
fn blink_target(terrain: &Terrain, from: Vec3, seed: u32) -> Option<Vec3> {
    for k in 0..8u32 {
        let angle = rand01(seed.wrapping_add(k * 17)) * TAU;
        let distance = 6.0 + rand01(seed.wrapping_add(k * 31 + 5)) * 10.0;
        let top = from + Vec3::new(angle.cos() * distance, 10.0, angle.sin() * distance);
        if !terrain.block((top / crate::terrain::CELL).floor().as_ivec3()).is_air() {
            continue;
        }
        let Some(hit) = terrain.raycast(top, Vec3::NEG_Y, 24.0) else { continue };
        if hit.normal != IVec3::Y {
            continue;
        }
        let ground = top - Vec3::Y * hit.distance;
        if terrain.is_water(ground + Vec3::Y * 0.1) || terrain.raycast(ground + Vec3::Y * 0.1, Vec3::Y, 3.2).is_some() {
            continue;
        }
        return Some(ground + Vec3::Y * 0.05);
    }
    None
}

/// Endermen vanish from whatever hurts them, and from water, which hurts them too.
fn blink(
    mut commands: Commands,
    time: Res<Time>,
    terrain: Res<Terrain>,
    mut endermen: Query<(Entity, &mut Mob, &mut Body, &mut Transform, Option<&mut Blinked>)>,
    mut sounds: MessageWriter<PlaySound>,
) {
    let dt = time.delta_secs();
    for (entity, mut mob, mut body, mut transform, blinked) in &mut endermen {
        if mob.kind != MobKind::Enderman || !mob.alive() {
            continue;
        }
        if let Some(mut blinked) = blinked {
            blinked.0 -= dt;
            if blinked.0 <= 0.0 {
                commands.entity(entity).remove::<Blinked>();
            }
            continue;
        }
        let wet = body.in_water;
        if wet {
            mob.health -= WATER_DAMAGE * dt;
            mob.flash = mob.flash.max(0.05);
        }
        if mob.flash < 0.2 && !wet {
            continue;
        }
        let seed = entity.to_bits() as u32 ^ (time.elapsed_secs() * 1000.0) as u32;
        if let Some(to) = blink_target(&terrain, transform.translation, seed) {
            sounds.write(PlaySound::at(Sfx::Moan, transform.translation + Vec3::Y));
            transform.translation = to;
            body.velocity = Vec3::ZERO;
            sounds.write(PlaySound::at(Sfx::Moan, to + Vec3::Y));
        }
        commands.entity(entity).insert(Blinked(if wet { 0.5 } else { BLINK_SECS }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blink_lands_on_dry_open_ground() {
        let terrain = Terrain::new(1337);
        let h = terrain.surface_height(40.0, 40.0);
        let from = Vec3::new(40.0, h + 1.0, 40.0);
        let mut found = 0;
        for seed in 0..20 {
            if let Some(to) = blink_target(&terrain, from, seed) {
                found += 1;
                assert!(to.xz().distance(from.xz()) >= 6.0 && to.xz().distance(from.xz()) <= 16.1);
                assert!(!terrain.is_water(to + Vec3::Y * 0.1));
                assert!(terrain.block(((to + Vec3::Y * 0.5) / crate::terrain::CELL).floor().as_ivec3()).is_air());
            }
        }
        assert!(found > 5, "only {found} blinks");
    }
}
