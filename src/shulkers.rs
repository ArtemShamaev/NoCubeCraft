//! Shulkers: purple shells that sit in End cities and never walk. A shulker keeps its lid down
//! (and takes little damage) until a player is in sight; then it opens, looks, and fires a slow
//! bullet that homes in. A bullet hurts a little and sets the player floating upwards for a
//! while; it can be knocked out of the air. Hurt, a shulker may blink to another spot nearby.

use std::{collections::HashSet, f32::consts::TAU};

use avian3d::prelude::*;
use bevy::{light::NotShadowCaster, prelude::*};
use bevy_replicon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{
    AppState, Creative,
    body::{Body, Layer, MoveBodies},
    mobs::{self, Mob, MobKind, SHULKER_PEEK_SECS, rand01},
    net::AvatarOf,
    player::{self, Player},
    props::Break,
    sound::{PlaySound, Sfx},
    survival::{Hurt, Vitals},
    terrain::{Terrain, is_end},
};

/// A shulker sees players this far.
const RANGE: f32 = 16.0;
/// Seconds into the peek when the bullet leaves, and the pause before the next peek.
const FIRE_AT: f32 = 1.2;
const PEEK_EVERY: f32 = 3.5;
const BULLET_SPEED: f32 = 3.5;
/// How quickly a bullet turns to follow its target, and how far it looks for one.
const BULLET_TURN: f32 = 1.6;
const BULLET_SIGHT: f32 = 24.0;
const BULLET_SECS: f32 = 12.0;
const BULLET_DAMAGE: f32 = 2.0;
const LEVITATE_SECS: f32 = 8.0;
/// Chance of blinking away when hurt, and how far.
const BLINK_CHANCE: f32 = 0.4;
const BLINK_RANGE: f32 = 8.0;
/// Cities' shulkers appear when a player comes this close to them (and the city this close).
const SPAWN_RADIUS: f32 = 50.0;
const CITY_RADIUS: f32 = 120.0;

pub struct ShulkersPlugin;

impl Plugin for ShulkersPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Spawned>()
            .replicate::<BulletLook>()
            .add_observer(show_bullet)
            .add_systems(Startup, setup)
            .add_systems(OnExit(AppState::Game), |mut spawned: ResMut<Spawned>| spawned.0.clear())
            .add_systems(
                Update,
                (adopt, behave)
                    .chain()
                    .before(MoveBodies)
                    .run_if(in_state(AppState::Game))
                    .run_if(|time: Res<Time<Virtual>>| !time.is_paused())
                    .run_if(crate::net::authority),
            )
            .add_systems(
                Update,
                (guard, swat, fly).chain().after(MoveBodies).run_if(in_state(AppState::Game)).run_if(crate::net::authority),
            );
    }
}

/// What a shulker remembers between peeks.
#[derive(Component)]
struct Shulker {
    /// Seconds until it may peek again.
    cooldown: f32,
    fired: bool,
    /// Its health when last looked at, to notice a hit.
    health: f32,
}

/// A shulker's bullet in flight; the host's business.
#[derive(Component)]
pub struct Bullet {
    velocity: Vec3,
    age: f32,
}

/// Marks a bullet for everyone to see.
#[derive(Component, Serialize, Deserialize)]
struct BulletLook;

/// City shulkers already brought to life this session (the ones killed stay dead until then).
#[derive(Resource, Default)]
struct Spawned(HashSet<u32>);

#[derive(Resource)]
struct BulletAssets {
    mesh: Handle<Mesh>,
    material: Handle<StandardMaterial>,
}

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    commands.insert_resource(BulletAssets {
        mesh: meshes.add(Sphere::new(0.16).mesh().ico(2).expect("small subdivision count")),
        material: materials.add(StandardMaterial {
            base_color: Color::srgb(0.9, 0.75, 1.0),
            emissive: LinearRgba::rgb(5.0, 2.5, 7.0),
            ..default()
        }),
    });
}

fn show_bullet(add: On<Add<BulletLook>>, mut commands: Commands, assets: Res<BulletAssets>) {
    commands
        .entity(add.entity)
        .insert((
            Mesh3d(assets.mesh.clone()),
            MeshMaterial3d(assets.material.clone()),
            NotShadowCaster,
            RigidBody::Kinematic,
            Collider::sphere(0.3),
            CollisionLayers::new(Layer::Walkthrough, LayerMask::NONE),
        ))
        .with_child(PointLight { color: Color::srgb(0.8, 0.6, 1.0), intensity: 60_000.0, range: 6.0, ..default() });
}

/// Shulkers just made (by a city or the console) start out shut.
fn adopt(mut commands: Commands, new: Query<(Entity, &Mob), Without<Shulker>>) {
    for (entity, mob) in &new {
        if mob.kind == MobKind::Shulker {
            let cooldown = 1.0 + 2.0 * rand01(entity.to_bits() as u32);
            commands.entity(entity).insert(Shulker { cooldown, fired: true, health: mob.health });
        }
    }
}

/// A spot to blink to: solid ground with room above, a few metres from `from`.
fn blink_spot(terrain: &Terrain, from: Vec3, seed: u32) -> Option<Vec3> {
    (0..8).find_map(|k| {
        let s = seed.wrapping_add(k * 0x9e37);
        let angle = rand01(s) * TAU;
        let away = 3.0 + rand01(s ^ 0x51) * (BLINK_RANGE - 3.0);
        let top = from + Vec3::new(angle.cos() * away, 2.0 + rand01(s ^ 0x77) * 3.0, angle.sin() * away);
        let hit = terrain.raycast(top, Vec3::NEG_Y, 10.0).filter(|h| h.normal == IVec3::Y)?;
        let at = top - Vec3::Y * hit.distance;
        let room = terrain.raycast(at + Vec3::Y * 0.05, Vec3::Y, 1.2).is_none();
        (room && terrain.is_ready_around(at + Vec3::Y * 0.5)).then_some(at + Vec3::Y * 0.02)
    })
}

#[allow(clippy::too_many_arguments)]
fn behave(
    mut commands: Commands,
    time: Res<Time>,
    terrain: Res<Terrain>,
    creative: Res<Creative>,
    mut shulkers: Query<(Entity, &mut Shulker, &mut Mob, &mut Body, &mut Transform), Without<Player>>,
    host: Query<(&Transform, Option<&Body>), (With<Player>, Without<Shulker>)>,
    guests: Query<&Transform, (With<AvatarOf>, Without<Player>, Without<Shulker>)>,
    mut sounds: MessageWriter<PlaySound>,
) {
    let dt = time.delta_secs();
    let mut players: Vec<Vec3> = guests.iter().map(|t| t.translation).collect();
    if !creative.0 {
        players.extend(host.iter().filter(|(_, b)| b.is_some()).map(|(t, _)| t.translation));
    }
    for (entity, mut shulker, mut mob, mut body, mut transform) in &mut shulkers {
        if !mob.alive() {
            continue;
        }
        let seed = (entity.to_bits() as u32).wrapping_mul(2_654_435_761) ^ (time.elapsed_secs() * 10.0) as u32;
        shulker.cooldown -= dt;
        // Hurt: now and then it blinks away, lid shut.
        if mob.health < shulker.health && rand01(seed) < BLINK_CHANCE {
            if let Some(to) = blink_spot(&terrain, transform.translation, seed) {
                transform.translation = to;
                body.velocity = Vec3::ZERO;
                mob.since_attack = SHULKER_PEEK_SECS;
            }
        }
        shulker.health = mob.health;

        let here = transform.translation;
        let eye = here + Vec3::Y * 0.5;
        let nearest = players
            .iter()
            .copied()
            .filter(|p| p.distance(here) < RANGE)
            .min_by(|a, b| a.distance(here).total_cmp(&b.distance(here)));
        let line = nearest.map(|p| p + Vec3::Y * player::HEIGHT * 0.5 - eye);
        let seen = line.is_some_and(|l| terrain.raycast(eye, l, l.length()).is_none());
        if mob.shut() {
            if shulker.cooldown <= 0.0 && seen {
                mob.since_attack = 0.0;
                shulker.fired = false;
                shulker.cooldown = PEEK_EVERY + 2.0 * rand01(seed ^ 0x3b);
            }
            continue;
        }
        let Some(line) = line else { continue };
        let toward = line.with_y(0.0);
        if toward.length() > 0.1 {
            let to = Quat::from_rotation_y((-toward.x).atan2(-toward.z));
            transform.rotation = transform.rotation.slerp(to, 1.0 - (-6.0 * dt).exp());
        }
        if !shulker.fired && mob.since_attack >= FIRE_AT && seen {
            shulker.fired = true;
            let from = here + Vec3::Y * 0.9;
            let aim = (eye + line - from).normalize_or_zero();
            commands.spawn((
                DespawnOnExit(AppState::Game),
                Replicated,
                BulletLook,
                Bullet { velocity: aim * BULLET_SPEED, age: 0.0 },
                Transform::from_translation(from),
            ));
            sounds.write(PlaySound::at(Sfx::Fireball, from));
        }
    }
}

/// City shulkers come to life when a player comes near, once each.
fn guard(
    mut commands: Commands,
    time: Res<Time>,
    terrain: Res<Terrain>,
    mut spawned: ResMut<Spawned>,
    players: Query<&Transform, Or<(With<Player>, With<AvatarOf>)>>,
    mut since: Local<f32>,
) {
    *since += time.delta_secs();
    if *since < 3.0 {
        return;
    }
    *since = 0.0;
    for p in &players {
        let at = p.translation;
        if !is_end(at) {
            continue;
        }
        for city in terrain.end().cities_near(at.xz(), CITY_RADIUS) {
            for (i, &spot) in city.shulkers.iter().enumerate() {
                let key = city.id ^ (i as u32).wrapping_mul(0x9e37_79b9);
                if spawned.0.contains(&key) || spot.distance(at) > SPAWN_RADIUS || !terrain.is_ready_around(spot + Vec3::Y * 0.5)
                {
                    continue;
                }
                spawned.0.insert(key);
                mobs::spawn(&mut commands, MobKind::Shulker, spot + Vec3::Y * 0.05, rand01(key) * TAU);
            }
        }
    }
}

/// A bullet struck by a player (hand or arrow) bursts.
fn swat(mut commands: Commands, mut breaks: MessageReader<FromClient<Break>>, bullets: Query<(), With<Bullet>>) {
    for Break(entity) in breaks.read().map(|b| &b.message) {
        if bullets.contains(*entity) {
            commands.entity(*entity).despawn();
        }
    }
}

/// Bullets steer towards the nearest player, and burst on a wall or on whoever they reach.
fn fly(
    mut commands: Commands,
    time: Res<Time>,
    terrain: Res<Terrain>,
    creative: Res<Creative>,
    mut vitals: ResMut<Vitals>,
    mut bullets: Query<(Entity, &mut Bullet, &mut Transform)>,
    player: Single<(&Transform, Option<&mut Body>), (With<Player>, Without<Bullet>)>,
    guests: Query<(&Transform, &AvatarOf), (Without<Player>, Without<Bullet>)>,
    mut hurts: MessageWriter<ToClients<Hurt>>,
) {
    let dt = time.delta_secs();
    let (host, mut host_body) = player.into_inner();
    let middle = Vec3::Y * player::HEIGHT * 0.5;
    // Whom they may follow: guests by their id, the host (who has none) unless creative.
    let mut prey: Vec<(Vec3, Option<ClientId>)> =
        guests.iter().map(|(t, a)| (t.translation + middle, Some(a.0))).collect();
    if !creative.0 && host_body.is_some() {
        prey.push((host.translation + middle, None));
    }
    for (entity, mut bullet, mut transform) in &mut bullets {
        bullet.age += dt;
        let here = transform.translation;
        let target = prey
            .iter()
            .filter(|(p, _)| p.distance(here) < BULLET_SIGHT)
            .min_by(|a, b| a.0.distance(here).total_cmp(&b.0.distance(here)));
        if let Some(&(at, _)) = target {
            let wanted = (at - here).normalize_or_zero() * BULLET_SPEED;
            bullet.velocity = bullet.velocity.lerp(wanted, 1.0 - (-BULLET_TURN * dt).exp());
        }
        let step = bullet.velocity * dt;
        let wall = Dir3::new(step).ok().and_then(|d| terrain.raycast(here, *d, step.length()));
        if bullet.age > BULLET_SECS || wall.is_some() {
            commands.entity(entity).despawn();
            continue;
        }
        transform.translation += step;
        let Some(&(_, who)) = target.filter(|(p, _)| p.distance(transform.translation) < 0.55) else { continue };
        match who {
            Some(client) => {
                hurts.write(ToClients {
                    targets: SendTargets::Single(client),
                    message: Hurt { amount: BULLET_DAMAGE, push: Vec3::ZERO, levitate: LEVITATE_SECS },
                });
            }
            None => {
                vitals.damage(BULLET_DAMAGE);
                if let Some(body) = &mut host_body {
                    body.levitate = LEVITATE_SECS;
                }
            }
        }
        commands.entity(entity).despawn();
    }
}
