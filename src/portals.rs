//! Nether portals: an obsidian frame lit with flint and steel fills with a shimmering sheet.
//! Standing in it for a few seconds carries a player to the other world, to the portal there,
//! which is built on the spot if there isn't one yet. A metre in the Nether is eight here.

use std::collections::{HashSet, VecDeque};

use bevy::{
    light::NotShadowCaster,
    pbr::{ExtendedMaterial, MaterialExtension},
    prelude::*,
    render::render_resource::AsBindGroup,
    shader::ShaderRef,
};
use bevy_replicon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{
    AppState, Creative,
    body::Body,
    hud::Toast,
    player::{self, Player},
    sound::{PlaySound, Sfx},
    terrain::{Block, CELL, LAVA_Y, Material, SEA_LEVEL, Terrain, is_nether, linked},
};

/// Seconds to stand in a portal before it takes you.
const TRAVEL_SECS: f32 = 3.0;
const CREATIVE_TRAVEL_SECS: f32 = 0.4;
/// The opening's limits, in cells.
const MIN_WIDTH: i32 = 4;
const MIN_HEIGHT: i32 = 8;
const MAX_SIDE: i32 = 24;
/// A portal arriving this close to an existing one uses it instead of building another.
const NETHER_LINK: f32 = 16.0;
const OVERWORLD_LINK: f32 = 128.0;
/// New portals get this long before their frame is checked: the blocks may still be on the way.
const GRACE_SECS: f32 = 3.0;

pub struct PortalsPlugin;

impl Plugin for PortalsPlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "shaders/portal.wesl");
        app.add_plugins(MaterialPlugin::<PortalMaterial>::default())
            .add_client_message::<Light>(Channel::Ordered)
            .replicate::<Portal>()
            .add_observer(show)
            .add_systems(Startup, setup)
            .add_systems(Update, (open, check_frames).run_if(in_state(AppState::Game)).run_if(crate::net::authority))
            .add_systems(Update, travel.run_if(in_state(AppState::Game)));
    }
}

/// The opening of a lit portal: its corner cells, flat along X or along Z.
#[derive(Component, Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub struct Portal {
    pub lo: IVec3,
    pub hi: IVec3,
}

impl Portal {
    /// The axis the opening spans besides up: 0 for X, 2 for Z.
    fn axis(&self) -> usize {
        if self.lo.z == self.hi.z { 0 } else { 2 }
    }

    fn normal(&self) -> Vec3 {
        if self.axis() == 0 { Vec3::Z } else { Vec3::X }
    }

    pub fn center(&self) -> Vec3 {
        (self.lo.as_vec3() + self.hi.as_vec3() + 1.0) * CELL / 2.0
    }

    fn size(&self) -> Vec2 {
        let d = (self.hi - self.lo + 1).as_vec3() * CELL;
        Vec2::new(d[self.axis()], d.y)
    }

    /// Whether a point is in the opening.
    fn contains(&self, p: Vec3) -> bool {
        let d = (p - self.center()).abs();
        let half = self.size() / 2.0;
        let along = if self.axis() == 0 { d.x } else { d.z };
        along < half.x && d.y < half.y && d.dot(self.normal()) < 0.45
    }

    /// Where someone coming through stands: in front of it, on its floor.
    fn arrival(&self) -> Vec3 {
        let c = self.center();
        c.with_y(self.lo.y as f32 * CELL + 0.05) + self.normal() * 1.4
    }

    fn cells(&self) -> impl Iterator<Item = IVec3> + '_ {
        (self.lo.y..=self.hi.y).flat_map(move |y| {
            (self.lo.x..=self.hi.x).flat_map(move |x| (self.lo.z..=self.hi.z).map(move |z| IVec3::new(x, y, z)))
        })
    }

    /// The frame around the opening, in its own plane.
    fn rim(&self) -> impl Iterator<Item = IVec3> + '_ {
        let axis = self.axis();
        let mut side = IVec3::ZERO;
        side[axis] = 1;
        self.cells()
            .flat_map(move |c| [c + side, c - side, c + IVec3::Y, c - IVec3::Y])
            .filter(move |c| c.y < self.lo.y || c.y > self.hi.y || c[axis] < self.lo[axis] || c[axis] > self.hi[axis])
    }

    fn intact(&self, terrain: &Terrain) -> bool {
        self.cells().all(|c| terrain.block(c).is_air())
            && self.rim().all(|c| terrain.block(c).material == Material::Obsidian)
    }
}

/// The opening of an obsidian frame around the empty cell `start`, if it makes a portal:
/// a rectangle at least a metre wide and two tall, walled all round by obsidian in its plane.
pub fn find_frame(terrain: &Terrain, start: IVec3) -> Option<Portal> {
    if !terrain.block(start).is_air() {
        return None;
    }
    'axes: for axis in [0, 2] {
        let mut side = IVec3::ZERO;
        side[axis] = 1;
        let mut seen = HashSet::from([start]);
        let mut queue = VecDeque::from([start]);
        let (mut lo, mut hi) = (start, start);
        while let Some(c) = queue.pop_front() {
            for next in [c + side, c - side, c + IVec3::Y, c - IVec3::Y] {
                if seen.contains(&next) {
                    continue;
                }
                let block = terrain.block(next);
                if !block.is_air() {
                    if block.material != Material::Obsidian {
                        continue 'axes;
                    }
                    continue;
                }
                lo = lo.min(next);
                hi = hi.max(next);
                if (hi - lo).max_element() >= MAX_SIDE {
                    continue 'axes;
                }
                seen.insert(next);
                queue.push_back(next);
            }
        }
        let size = hi - lo + 1;
        let (width, height) = (size[axis], size.y);
        if width >= MIN_WIDTH && height >= MIN_HEIGHT && seen.len() as i32 == width * height {
            return Some(Portal { lo, hi });
        }
    }
    None
}

/// A player lit a frame.
#[derive(Message, Serialize, Deserialize, Clone, Copy)]
pub struct Light(pub Portal);

/// Seconds since a portal was lit, where the world is kept.
#[derive(Component)]
struct Fresh(f32);

fn open(mut commands: Commands, mut lights: MessageReader<FromClient<Light>>, portals: Query<&Portal>) {
    for light in lights.read() {
        let portal = light.message.0;
        if portals.iter().any(|p| *p == portal) {
            continue;
        }
        spawn(&mut commands, portal);
    }
}

/// A portal as kept by the world's owner; saved portals come back this way too.
pub fn spawn(commands: &mut Commands, portal: Portal) {
    commands.spawn((
        DespawnOnExit(AppState::Game),
        Replicated,
        portal,
        Fresh(0.0),
        Transform::from_translation(portal.center()),
    ));
}

/// A portal whose frame was broken or whose opening was filled goes out.
fn check_frames(
    mut commands: Commands,
    time: Res<Time>,
    terrain: Res<Terrain>,
    mut portals: Query<(Entity, &Portal, &mut Fresh)>,
    mut sounds: MessageWriter<PlaySound>,
    mut since: Local<f32>,
) {
    *since += time.delta_secs();
    for (_, _, mut fresh) in &mut portals {
        fresh.0 += time.delta_secs();
    }
    if *since < 0.5 {
        return;
    }
    *since = 0.0;
    for (entity, portal, fresh) in &portals {
        if fresh.0 > GRACE_SECS && !portal.intact(&terrain) {
            commands.entity(entity).despawn();
            sounds.write(PlaySound::at(Sfx::DigStone, portal.center()));
        }
    }
}

pub type PortalMaterial = ExtendedMaterial<StandardMaterial, PortalExtension>;

/// A swirling violet veil.
#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
pub struct PortalExtension {}

impl MaterialExtension for PortalExtension {
    fn fragment_shader() -> ShaderRef {
        "embedded://nocubecraft/shaders/portal.wesl".into()
    }
}

#[derive(Resource)]
struct PortalLook(Handle<PortalMaterial>);

fn setup(mut commands: Commands, mut materials: ResMut<Assets<PortalMaterial>>) {
    let material = materials.add(ExtendedMaterial {
        base: StandardMaterial {
            base_color: Color::srgba(0.5, 0.15, 0.9, 0.75),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            cull_mode: None,
            double_sided: true,
            ..default()
        },
        extension: PortalExtension {},
    });
    commands.insert_resource(PortalLook(material));
}

/// The veil and its glow, on the host and on guests.
fn show(
    add: On<Add<Portal>>,
    mut commands: Commands,
    portals: Query<&Portal>,
    look: Res<PortalLook>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let Ok(portal) = portals.get(add.entity) else { return };
    let size = portal.size();
    let turn = if portal.axis() == 0 { Quat::IDENTITY } else { Quat::from_rotation_y(std::f32::consts::FRAC_PI_2) };
    commands.entity(add.entity).insert(Visibility::default()).with_children(|p| {
        p.spawn((
            Mesh3d(meshes.add(Rectangle::new(size.x, size.y))),
            MeshMaterial3d(look.0.clone()),
            Transform::from_rotation(turn),
            NotShadowCaster,
        ));
        p.spawn(PointLight { color: Color::srgb(0.6, 0.25, 1.0), intensity: 150_000.0, range: 8.0, ..default() });
    });
}

/// How long the local player has stood in a portal.
#[derive(Default)]
struct Travel {
    inside: f32,
}

/// Standing in a portal long enough carries the player through.
fn travel(
    mut commands: Commands,
    time: Res<Time>,
    creative: Res<Creative>,
    mut terrain: ResMut<Terrain>,
    player: Single<(Entity, &mut Player, &mut Transform), With<Body>>,
    portals: Query<&Portal>,
    mut lights: MessageWriter<Light>,
    mut toast: ResMut<Toast>,
    mut sounds: MessageWriter<PlaySound>,
    mut state: Local<Travel>,
) {
    let (entity, mut player, mut transform) = player.into_inner();
    let middle = transform.translation + Vec3::Y * 0.9;
    if !portals.iter().any(|p| p.contains(middle)) {
        state.inside = 0.0;
        return;
    }
    if state.inside == 0.0 {
        sounds.write(PlaySound::ui(Sfx::Portal));
    }
    state.inside += time.delta_secs();
    let needed = if creative.0 { CREATIVE_TRAVEL_SECS } else { TRAVEL_SECS };
    if state.inside < needed {
        return;
    }
    state.inside = 0.0;
    let to_nether = !is_nether(transform.translation);
    let target = linked(transform.translation);
    let reach = if to_nether { NETHER_LINK } else { OVERWORLD_LINK };
    let existing = portals
        .iter()
        .filter(|p| is_nether(p.center()) == to_nether)
        .map(|p| (p, p.center().xz().distance(target)))
        .filter(|(_, d)| *d < reach)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(p, _)| *p);
    let portal = existing.unwrap_or_else(|| {
        let base = if to_nether { nether_site(&terrain, target) } else { overworld_site(&terrain, target) };
        let portal = build(&mut terrain, base);
        lights.write(Light(portal));
        portal
    });
    player::teleport(&mut commands, entity, &mut transform, portal.arrival());
    // Facing away from the portal, into the new world.
    let out = portal.normal();
    player.yaw = (-out.x).atan2(-out.z);
    sounds.write(PlaySound::ui(Sfx::Portal));
    toast.show(
        if to_nether {
            "Незер. Осторожно: лава"
        } else {
            "Вы вернулись в обычный мир"
        }
        .into(),
    );
}

pub fn nether_site(terrain: &Terrain, near: Vec2) -> Vec3 {
    terrain.nether_landing(near).unwrap_or(Vec3::new(near.x, LAVA_Y + 8.0, near.y))
}

/// Dry ground near a point, as the world was generated.
pub fn overworld_site(terrain: &Terrain, near: Vec2) -> Vec3 {
    let mut p = IVec2::ZERO;
    let mut step = IVec2::X;
    for i in 0..400 {
        let xz = near + p.as_vec2() * 3.0;
        let h = terrain.surface_height(xz.x, xz.y);
        if h > SEA_LEVEL + 0.5 {
            return Vec3::new(xz.x, (h / CELL).round() * CELL, xz.y);
        }
        p += step;
        if i % 2 == 1 {
            step = step.perp();
        }
    }
    Vec3::new(near.x, SEA_LEVEL + 1.0, near.y)
}

/// Builds a lit-to-be frame with its feet at `base`: two metres by three of opening, half a
/// metre of obsidian round it, room to stand on both sides and a floor under that room.
pub fn build(terrain: &mut Terrain, base: Vec3) -> Portal {
    let c = (base / CELL).floor().as_ivec3();
    let portal = Portal { lo: IVec3::new(c.x - 4, c.y, c.z), hi: IVec3::new(c.x + 3, c.y + 11, c.z) };
    let mut changes = Vec::new();
    for z in c.z - 6..=c.z + 7 {
        for x in portal.lo.x - 4..=portal.hi.x + 4 {
            for y in portal.lo.y - 2..=portal.hi.y + 3 {
                let cell = IVec3::new(x, y, z);
                let in_frame = (z == c.z || z == c.z + 1)
                    && (portal.lo.x - 2..=portal.hi.x + 2).contains(&x)
                    && y <= portal.hi.y + 2;
                let opening = (portal.lo.x..=portal.hi.x).contains(&x) && (portal.lo.y..=portal.hi.y).contains(&y);
                let block = if in_frame && !opening {
                    Block::solid(Material::Obsidian)
                } else if y >= portal.lo.y {
                    Block::AIR
                } else if terrain.block(cell).is_air() {
                    // Something to stand on, wherever there was nothing.
                    Block::solid(Material::Obsidian)
                } else {
                    continue;
                };
                changes.push((cell, block));
            }
        }
    }
    terrain.set_blocks(changes);
    portal
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_built_portal_is_a_frame_that_lights() {
        let mut terrain = Terrain::new(5);
        let base = overworld_site(&terrain, Vec2::new(40.0, -20.0));
        let portal = build(&mut terrain, base);
        assert!(portal.intact(&terrain));
        assert_eq!(find_frame(&terrain, portal.lo + IVec3::new(2, 3, 0)), Some(portal));
        assert!(portal.contains(portal.center()));
        assert!(!portal.contains(portal.arrival() + Vec3::Y));
        // Knocking a hole in the frame breaks it.
        terrain.set_blocks([(portal.hi + IVec3::Y, Block::AIR)]);
        assert!(!portal.intact(&terrain));
    }

    #[test]
    fn an_open_space_is_no_portal() {
        let terrain = Terrain::new(5);
        let h = terrain.surface_height(0.5, 0.5);
        let above = (Vec3::new(0.5, h + 6.0, 0.5) / CELL).floor().as_ivec3();
        assert_eq!(find_frame(&terrain, above), None);
    }
}
