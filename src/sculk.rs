//! Sculk: sensors feel vibrations (footsteps, jumps, digging and building, explosions, arrows
//! landing) within eight metres and set nearby shriekers off. A shriek darkens the screens of
//! players near it and raises the warning level of the player who caused it; at the fourth a
//! Warden rises beside them. The warning fades slowly. Players sneaking make no vibrations.

use std::collections::HashMap;

use bevy::{light::NotShadowCaster, prelude::*};
use bevy_replicon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{
    AppState,
    body::Body,
    explosions::Explode,
    mobs::{Mob, MobKind, Summon, rand01},
    net::AvatarOf,
    player::Player,
    sound::{PlaySound, Sfx},
    terrain::{Material, Terrain},
};

/// Sensors and shriekers hear vibrations this close.
pub const HEAR_RADIUS: f32 = 8.0;
/// A sensor that felt something sets off shriekers this close to it.
const LINK_RADIUS: f32 = 12.0;
const SENSOR_COOLDOWN: f32 = 2.0;
const SHRIEKER_COOLDOWN: f32 = 8.0;
/// Players this close to a shriek are blinded by darkness for a while.
const DARKNESS_RADIUS: f32 = 36.0;
const DARKNESS_SECS: f32 = 10.0;
/// Shrieks (at most one counts per player in this time) before the Warden comes.
const SHRIEKS_FOR_WARDEN: u32 = 4;
const WARNING_GAP_SECS: f32 = 10.0;
/// Seconds for the warning level to drop by one.
const WARNING_DECAY_SECS: f32 = 240.0;
/// Walking faster than this (m/s) or rising faster is heard; sneaking is 1.3.
const STEP_SPEED: f32 = 2.4;
const JUMP_SPEED: f32 = 3.0;
const LISTEN_SECS: f32 = 0.25;

pub struct SculkPlugin;

impl Plugin for SculkPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Vibration>()
            .add_server_message::<Shriek>(Channel::Ordered)
            .init_resource::<Darkness>()
            .init_resource::<Quiet>()
            .init_resource::<Warnings>()
            .add_systems(Startup, setup)
            .add_systems(OnEnter(AppState::Game), spawn_veil)
            .add_systems(
                Update,
                (footsteps, edits, blasts, hear, forget).chain().run_if(in_state(AppState::Game)).run_if(crate::net::authority),
            )
            .add_systems(Update, (on_shriek, dim, fade_fx).run_if(in_state(AppState::Game)))
            .add_systems(OnExit(AppState::Game), |mut d: ResMut<Darkness>| d.0 = 0.0);
    }
}

/// Something made a noise at `at`; `by` is the player who did it, if one did.
#[derive(Message, Clone, Copy)]
pub struct Vibration {
    pub at: Vec3,
    pub by: Option<ClientId>,
}

/// A shrieker shrieked at `at`, at the player standing at `target`.
#[derive(Message, Serialize, Deserialize, Clone, Copy)]
pub struct Shriek {
    pub at: Vec3,
    pub target: Vec3,
}

/// Whether a player's movement makes a vibration: sneaking and flying are silent.
pub fn vibrates(horizontal_speed: f32, rising_speed: f32, sneaking: bool, flying: bool) -> bool {
    !sneaking && !flying && (horizontal_speed > STEP_SPEED || rising_speed > JUMP_SPEED)
}

/// Seconds of darkness left for this player.
#[derive(Resource, Default)]
pub struct Darkness(pub f32);

/// Cooldowns of the sensors and shriekers, by the metre block they stand in.
#[derive(Resource, Default)]
struct Quiet(HashMap<IVec3, f32>);

#[derive(Default)]
struct Warning {
    level: f32,
    gap: f32,
}

#[derive(Resource, Default)]
struct Warnings(HashMap<ClientId, Warning>);

/// Everyone playing, with where they stand.
type Host<'w, 's> = Query<'w, 's, (&'static Transform, Option<&'static Body>), With<Player>>;
type Guests<'w, 's> = Query<'w, 's, (&'static Transform, &'static AvatarOf), Without<Player>>;

fn everyone(host: &Host, guests: &Guests) -> Vec<(ClientId, Vec3)> {
    let mut all: Vec<_> = guests.iter().map(|(t, a)| (a.0, t.translation)).collect();
    all.extend(host.iter().map(|(t, _)| (ClientId::Server, t.translation)));
    all
}

/// Players that walk or jump make vibrations, heard from their feet.
fn footsteps(
    time: Res<Time>,
    host: Host,
    guests: Guests,
    mut last: Local<HashMap<ClientId, Vec3>>,
    mut since: Local<f32>,
    mut vibrations: MessageWriter<Vibration>,
) {
    *since += time.delta_secs();
    if *since < LISTEN_SECS {
        return;
    }
    let dt = std::mem::take(&mut *since);
    // Guests' poses carry no sneak flag: their speed gives them away instead.
    let (sneaking, flying) = host.iter().next().and_then(|(_, b)| b).map_or((false, false), |b| (b.sneak, b.flying));
    for (id, at) in everyone(&host, &guests) {
        let Some(before) = last.insert(id, at) else { continue };
        let moved = at - before;
        // Teleports and respawns are not footsteps.
        if moved.length() > 6.0 {
            continue;
        }
        let host_pose = id == ClientId::Server;
        let (sneaking, flying) = (host_pose && sneaking, host_pose && flying);
        if vibrates(moved.with_y(0.0).length() / dt, moved.y / dt, sneaking, flying) {
            vibrations.write(Vibration { at, by: Some(id) });
        }
    }
}

/// Digging and building are heard where the blocks changed.
fn edits(mut terrain: ResMut<Terrain>, mut vibrations: MessageWriter<Vibration>) {
    for at in terrain.bypass_change_detection().take_noise() {
        vibrations.write(Vibration { at, by: None });
    }
}

fn blasts(mut blasts: MessageReader<FromClient<Explode>>, mut vibrations: MessageWriter<Vibration>) {
    for blast in blasts.read() {
        vibrations.write(Vibration { at: blast.message.at, by: None });
    }
}

/// Sensors feel vibrations; shriekers shriek when linked to a sensor or shaken directly.
fn hear(
    time: Res<Time>,
    terrain: Res<Terrain>,
    mut quiet: ResMut<Quiet>,
    mut warnings: ResMut<Warnings>,
    mut vibrations: MessageReader<Vibration>,
    host: Host,
    guests: Guests,
    mobs: Query<(&Mob, &Transform)>,
    (mut shrieks, mut sounds, mut summons): (
        MessageWriter<ToClients<Shriek>>,
        MessageWriter<PlaySound>,
        MessageWriter<Summon>,
    ),
) {
    let dt = time.delta_secs();
    quiet.0.retain(|_, left| {
        *left -= dt;
        *left > 0.0
    });
    for gap in warnings.0.values_mut() {
        gap.gap = (gap.gap - dt).max(0.0);
        gap.level = (gap.level - dt / WARNING_DECAY_SECS).max(0.0);
    }
    let players = everyone(&host, &guests);
    for vibration in vibrations.read() {
        let found = terrain.find_cells(vibration.at, HEAR_RADIUS, &[Material::SculkSensor, Material::SculkShrieker]);
        // One entry per sensor: its metre block and what it is made of.
        let mut blocks: HashMap<IVec3, (Vec3, Material)> = HashMap::new();
        for cell in found {
            let material = terrain.block(cell).material;
            blocks.entry(cell.div_euclid(IVec3::splat(4))).or_insert(((cell.as_vec3() + 0.5) * crate::terrain::CELL, material));
        }
        let mut shriek_at: Vec<(IVec3, Vec3)> = Vec::new();
        for (key, (at, material)) in blocks {
            if quiet.0.contains_key(&key) {
                continue;
            }
            if material == Material::SculkShrieker {
                shriek_at.push((key, at));
                continue;
            }
            quiet.0.insert(key, SENSOR_COOLDOWN);
            sounds.write(PlaySound::at(Sfx::Click, at));
            for cell in terrain.find_cells(at, LINK_RADIUS, &[Material::SculkShrieker]) {
                let key = cell.div_euclid(IVec3::splat(4));
                if !quiet.0.contains_key(&key) && !shriek_at.iter().any(|(k, _)| *k == key) {
                    shriek_at.push((key, (cell.as_vec3() + 0.5) * crate::terrain::CELL));
                }
            }
        }
        for (key, at) in shriek_at {
            quiet.0.insert(key, SHRIEKER_COOLDOWN);
            // Whoever caused it, or else whoever is closest.
            let culprit = vibration.by.and_then(|id| players.iter().copied().find(|(p, _)| *p == id)).or_else(|| {
                players
                    .iter()
                    .copied()
                    .filter(|(_, p)| p.distance(at) < 24.0)
                    .min_by(|a, b| a.1.distance(at).total_cmp(&b.1.distance(at)))
            });
            let target = culprit.map_or(at, |(_, p)| p);
            shrieks.write(ToClients { targets: SendTargets::All, message: Shriek { at, target } });
            let Some((id, player_at)) = culprit else { continue };
            let warning = warnings.0.entry(id).or_default();
            if warning.gap > 0.0 {
                continue;
            }
            warning.gap = WARNING_GAP_SECS;
            warning.level += 1.0;
            if warning.level as u32 >= SHRIEKS_FOR_WARDEN {
                warning.level = 0.0;
                if !mobs.iter().any(|(m, t)| m.kind == MobKind::Warden && t.translation.distance(player_at) < 60.0) {
                    let spot = warden_spot(&terrain, player_at, time.elapsed_secs());
                    let toward = (player_at - spot).with_y(0.0);
                    summons.write(Summon { kind: MobKind::Warden, at: spot, yaw: (-toward.x).atan2(-toward.z) + std::f32::consts::PI });
                }
            }
        }
    }
}

/// Where a Warden rises near a player: open floor a few metres away.
fn warden_spot(terrain: &Terrain, around: Vec3, seed: f32) -> Vec3 {
    let start = (rand01(seed.to_bits()) * 12.0) as i32;
    for k in 0..12 {
        let angle = (start + k) as f32 * std::f32::consts::TAU / 12.0;
        let p = around + Vec3::new(angle.cos(), 0.0, angle.sin()) * 7.0 + Vec3::Y * 3.0;
        let Some(hit) = terrain.raycast(p, Vec3::NEG_Y, 9.0) else { continue };
        let ground = p - Vec3::Y * hit.distance;
        if terrain.raycast(ground + Vec3::Y * 0.1, Vec3::Y, 3.4).is_none() {
            return ground + Vec3::Y * 0.05;
        }
    }
    around + Vec3::Y * 0.1
}

/// Lets warnings of players who left go.
fn forget(mut warnings: ResMut<Warnings>, host: Host, guests: Guests) {
    let here = everyone(&host, &guests);
    warnings.0.retain(|id, _| here.iter().any(|(p, _)| p == id));
}

// ---- What everyone sees and hears ----

#[derive(Resource)]
pub struct FxAssets {
    ring: Handle<Mesh>,
    beam: Handle<Mesh>,
}

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>) {
    commands.insert_resource(FxAssets {
        ring: meshes.add(Annulus::new(0.46, 0.5)),
        beam: meshes.add(Cylinder::new(1.0, 1.0).mesh().resolution(12)),
    });
}

/// A short-lived glowing shape that grows and fades.
#[derive(Component)]
pub struct Fx {
    age: f32,
    life: f32,
    from: Vec3,
    to: Vec3,
    color: Vec3,
}

fn glow(materials: &mut Assets<StandardMaterial>, color: Vec3) -> Handle<StandardMaterial> {
    materials.add(StandardMaterial {
        base_color: Color::srgba(color.x, color.y, color.z, 0.8),
        unlit: true,
        alpha_mode: AlphaMode::Add,
        cull_mode: None,
        double_sided: true,
        ..default()
    })
}

/// A ring around `normal` (up for one on the ground) that swells out to `radius` metres and fades.
#[allow(clippy::too_many_arguments)]
pub fn ring(
    commands: &mut Commands,
    assets: &FxAssets,
    materials: &mut Assets<StandardMaterial>,
    at: Vec3,
    normal: Vec3,
    radius: f32,
    life: f32,
    delay: f32,
) {
    let color = Vec3::new(0.2, 0.9, 0.95);
    commands.spawn((
        Fx { age: -delay, life, from: Vec3::splat(0.3), to: Vec3::splat(radius), color },
        Mesh3d(assets.ring.clone()),
        MeshMaterial3d(glow(materials, color)),
        Transform::from_translation(at).with_rotation(Quat::from_rotation_arc(Vec3::Z, normal)).with_scale(Vec3::ZERO),
        NotShadowCaster,
        DespawnOnExit(AppState::Game),
    ));
}

/// A beam between two points that thins out as it fades.
pub fn beam(
    commands: &mut Commands,
    assets: &FxAssets,
    materials: &mut Assets<StandardMaterial>,
    from: Vec3,
    to: Vec3,
) {
    let length = from.distance(to).max(0.1);
    let color = Vec3::new(0.4, 1.0, 0.95);
    let middle = (from + to) / 2.0;
    let rotation = Quat::from_rotation_arc(Vec3::Y, (to - from).normalize_or_zero());
    commands.spawn((
        Fx { age: 0.0, life: 0.7, from: Vec3::new(0.55, length, 0.55), to: Vec3::new(0.05, length, 0.05), color },
        Mesh3d(assets.beam.clone()),
        MeshMaterial3d(glow(materials, color)),
        Transform::from_translation(middle).with_rotation(rotation).with_scale(Vec3::new(0.55, length, 0.55)),
        NotShadowCaster,
        DespawnOnExit(AppState::Game),
    ));
}

fn fade_fx(
    mut commands: Commands,
    time: Res<Time>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut fx: Query<(Entity, &mut Fx, &mut Transform, &MeshMaterial3d<StandardMaterial>)>,
) {
    for (entity, mut fx, mut transform, material) in &mut fx {
        fx.age += time.delta_secs();
        if fx.age >= fx.life {
            commands.entity(entity).despawn();
            continue;
        }
        let t = (fx.age / fx.life).max(0.0);
        transform.scale = fx.from.lerp(fx.to, t);
        if let Some(mut m) = materials.get_mut(&material.0) {
            let c = fx.color * (1.0 - t);
            m.base_color = Color::srgba(c.x, c.y, c.z, 1.0);
        }
    }
}

/// Everyone hears a shriek and sees its rings; players close by go dark.
fn on_shriek(
    mut commands: Commands,
    mut shrieks: MessageReader<Shriek>,
    assets: Res<FxAssets>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut sounds: MessageWriter<PlaySound>,
    mut darkness: ResMut<Darkness>,
    player: Query<&Transform, With<Player>>,
) {
    for shriek in shrieks.read() {
        sounds.write(PlaySound::at(Sfx::Moan, shriek.at));
        sounds.write(PlaySound::at(Sfx::Growl, shriek.at));
        for i in 0..3 {
            ring(&mut commands, &assets, &mut materials, shriek.at + Vec3::Y * 0.6, Vec3::Y, 7.0, 1.2, i as f32 * 0.35);
        }
        if player.iter().any(|t| t.translation.distance(shriek.at) < DARKNESS_RADIUS) {
            darkness.0 = DARKNESS_SECS;
        }
    }
}

#[derive(Component)]
struct Veil;

fn spawn_veil(mut commands: Commands) {
    commands.spawn((
        Veil,
        DespawnOnExit(AppState::Game),
        Node { position_type: PositionType::Absolute, width: percent(100), height: percent(100), ..default() },
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.0)),
        GlobalZIndex(-1),
        Pickable::IGNORE,
    ));
}

/// The darkness effect pulses over the view and fades away.
fn dim(time: Res<Time>, mut darkness: ResMut<Darkness>, mut veil: Query<&mut BackgroundColor, With<Veil>>) {
    darkness.0 = (darkness.0 - time.delta_secs()).max(0.0);
    let left = darkness.0;
    let strength = (left / 1.5).min(1.0).min((DARKNESS_SECS - left) * 4.0 + 0.2).clamp(0.0, 1.0);
    let pulse = 0.8 + 0.2 * (time.elapsed_secs() * 2.6).sin();
    for mut color in &mut veil {
        color.0 = Color::srgba(0.0, 0.0, 0.02, 0.72 * strength * pulse);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sneaking_makes_no_vibration() {
        assert!(vibrates(4.3, 0.0, false, false), "walking is heard");
        assert!(vibrates(5.6, 0.0, false, false), "running is heard");
        assert!(vibrates(0.5, 7.0, false, false), "jumping is heard");
        assert!(!vibrates(1.3, 0.0, false, false), "creeping speed is not");
        assert!(!vibrates(4.3, 7.0, true, false), "sneaking is silent whatever the speed");
        assert!(!vibrates(11.0, 0.0, false, true), "flying is silent");
        assert!(!vibrates(0.0, 0.0, false, false), "standing still is silent");
    }

    #[test]
    fn sensors_in_range_are_found() {
        use crate::terrain::Block;
        let mut terrain = Terrain::new(1);
        let sensor = IVec3::new(40, -200, 40);
        terrain.set_blocks([(sensor, Block::solid(Material::SculkSensor))]);
        let wanted = [Material::SculkSensor];
        let near = Vec3::new(10.0, -49.9, 10.0) + Vec3::new(1.0, 0.0, 1.0);
        assert_eq!(terrain.find_cells(near, HEAR_RADIUS, &wanted), vec![sensor]);
        let far = near + Vec3::new(HEAR_RADIUS + 3.0, 0.0, 0.0);
        assert!(terrain.find_cells(far, HEAR_RADIUS, &wanted).is_empty());
        // The edit itself was heard at its own place.
        let noise = terrain.take_noise();
        assert_eq!(noise.len(), 1);
        assert!(noise[0].distance(near) < 2.0);
    }
}
