//! The way to the End and what is kept of it: End portals (the stronghold's, the fountain's and
//! the gateway's) and their dark starry sheets, strongholds and cities coming to life with
//! torches and chests, the void under the islands, and what the world remembers of the dragon.

use std::f32::consts::FRAC_PI_2;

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
    containers::ChestState,
    hud::Toast,
    items::{Item, PropKind, Stack},
    mobs::rand01,
    net::AvatarOf,
    player::{self, Player},
    props,
    sound::{PlaySound, Sfx},
    survival::Vitals,
    terrain::{ARRIVAL, Block, Material, Stronghold, Terrain, VOID_Y, is_end},
};

/// Seconds to stand in a portal before it takes you.
const TRAVEL_SECS: f32 = 0.7;
const CREATIVE_TRAVEL_SECS: f32 = 0.3;
/// Strongholds and cities come to life when someone comes this close.
const STRONGHOLD_RADIUS: f32 = 60.0;
const CITY_RADIUS: f32 = 120.0;

pub struct EndPlugin;

impl Plugin for EndPlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "shaders/end_portal.wesl");
        app.add_plugins(MaterialPlugin::<EndPortalMaterial>::default())
            .init_resource::<EndProgress>()
            .replicate::<EndPortal>()
            .add_observer(show)
            .add_systems(Startup, setup)
            .add_systems(OnExit(AppState::Game), |mut end: ResMut<EndProgress>| *end = EndProgress::default())
            .add_systems(
                Update,
                (watch_frames, exit_portals, furnish).run_if(in_state(AppState::Game)).run_if(crate::net::authority),
            )
            .add_systems(Update, (travel, void).run_if(in_state(AppState::Game)));
    }
}

/// What the world remembers of the End; saved with it.
#[derive(Resource, Default, Clone, Serialize, Deserialize, Debug)]
pub struct EndProgress {
    /// The dragon has been killed.
    pub slain: bool,
    /// Health of the living dragon, if it has been met.
    pub dragon_health: Option<f32>,
    /// The crystals stand on the pillars (and stay gone once destroyed).
    pub crystals_placed: bool,
    /// The dragon egg has been given.
    pub egg_given: bool,
    /// Strongholds and cities already brought to life.
    pub furnished: Vec<u32>,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum PortalKind {
    /// In a stronghold, to the End.
    Stronghold,
    /// In the fountain, back to the overworld.
    Exit,
    /// On the plinth, to the outer islands.
    Gateway,
}

/// A sheet of starry dark over an opening; stepping into it takes you elsewhere.
#[derive(Component, Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub struct EndPortal {
    pub kind: PortalKind,
    pub center: Vec3,
}

impl EndPortal {
    /// Half the width of the part of the sheet that takes you.
    fn half(&self) -> f32 {
        if self.kind == PortalKind::Gateway { 1.2 } else { 1.5 }
    }

    fn contains(&self, p: Vec3) -> bool {
        let d = p - self.center;
        d.x.abs() < self.half() && d.z.abs() < self.half() && d.y > -2.0 && d.y < 1.0
    }
}

/// A portal as kept by the world's owner.
pub fn spawn_portal(commands: &mut Commands, kind: PortalKind, center: Vec3) {
    commands.spawn((
        DespawnOnExit(AppState::Game),
        Replicated,
        EndPortal { kind, center },
        Transform::from_translation(center),
    ));
}

/// Where a frame's cells are: the metre cell's 4×4×4 block.
fn frame_cells(metre: IVec3) -> impl Iterator<Item = IVec3> {
    let base = metre * 4;
    (0..4).flat_map(move |y| (0..4).flat_map(move |z| (0..4).map(move |x| base + IVec3::new(x, y, z))))
}

/// How many of a stronghold's frames hold an eye.
pub fn eyes_in(terrain: &Terrain, stronghold: &Stronghold) -> usize {
    stronghold
        .frames
        .iter()
        .filter(|m| terrain.block(*m * 4 + IVec3::new(1, 1, 1)).material == Material::EndPortalFrameEye)
        .count()
}

/// Turns the frame at `metre` into one holding an eye: a bump of glowing stone on top.
pub fn put_eye(terrain: &mut Terrain, metre: IVec3) {
    let eye = Block::solid(Material::EndPortalFrameEye);
    let base = metre * 4;
    let mut changes: Vec<(IVec3, Block)> = frame_cells(metre)
        .filter(|c| terrain.block(*c).material == Material::EndPortalFrame)
        .map(|c| (c, eye))
        .collect();
    changes.extend((1..3).flat_map(|z| (1..3).map(move |x| (base + IVec3::new(x, 3, z), eye))));
    terrain.set_blocks(changes);
}

/// The frame under a cell, if it is one: its metre cell.
pub fn frame_at(terrain: &Terrain, cell: IVec3) -> Option<IVec3> {
    matches!(terrain.block(cell).material, Material::EndPortalFrame | Material::EndPortalFrameEye)
        .then(|| IVec3::new(cell.x.div_euclid(4), cell.y.div_euclid(4), cell.z.div_euclid(4)))
}

/// Once all twelve frames hold eyes, the pit fills with a sheet.
fn watch_frames(
    mut commands: Commands,
    time: Res<Time>,
    terrain: Res<Terrain>,
    players: Query<&Transform, Or<(With<Player>, With<AvatarOf>)>>,
    portals: Query<&EndPortal>,
    mut since: Local<f32>,
) {
    *since += time.delta_secs();
    if *since < 1.0 {
        return;
    }
    *since = 0.0;
    for p in &players {
        for s in terrain.strongholds_near(p.translation.xz() - 20.0, p.translation.xz() + 20.0) {
            let open = portals.iter().any(|e| e.center == s.portal);
            if !open && eyes_in(&terrain, &s) == 12 {
                spawn_portal(&mut commands, PortalKind::Stronghold, s.portal);
            }
        }
    }
}

/// The fountain lights and the gateway opens once the dragon is dead, also in a saved world.
fn exit_portals(
    mut commands: Commands,
    end: Res<EndProgress>,
    portals: Query<&EndPortal>,
    players: Query<&Transform, Or<(With<Player>, With<AvatarOf>)>>,
) {
    if !end.slain || !players.iter().any(|t| is_end(t.translation)) {
        return;
    }
    for (kind, center) in [(PortalKind::Exit, crate::terrain::EXIT_PORTAL), (PortalKind::Gateway, crate::terrain::GATEWAY_PORTAL)] {
        if !portals.iter().any(|p| p.kind == kind) {
            spawn_portal(&mut commands, kind, center);
        }
    }
}

/// What a chest holds: each line is item, least, most and the chance of it being there.
fn loot(seed: u32, table: &[(Item, u32, u32, f32)]) -> ChestState {
    let mut chest = ChestState::default();
    let mut slot = 0;
    for (i, &(item, least, most, chance)) in table.iter().enumerate() {
        if rand01(seed ^ (i as u32 * 0x2f1)) < chance {
            let count = least + (rand01(seed ^ (i as u32 * 0x91)) * (most - least + 1) as f32) as u32;
            let n = chest.slots.len();
            chest.slots[slot * 5 % n] = Some(Stack::new(item, count.min(most)));
            slot += 1;
        }
    }
    chest
}

const STRONGHOLD_LOOT: [(Item, u32, u32, f32); 7] = [
    (Item::Bread, 1, 3, 0.7),
    (Item::IronIngot, 1, 5, 0.7),
    (Item::Arrow, 4, 16, 0.4),
    (Item::Diamond, 1, 2, 0.2),
    (Item::EnderPearl, 1, 2, 0.15),
    (Item::Obsidian, 2, 8, 0.3),
    (Item::Coal, 2, 8, 0.6),
];

const CITY_LOOT: [(Item, u32, u32, f32); 7] = [
    (Item::Diamond, 2, 6, 0.8),
    (Item::IronIngot, 4, 9, 0.9),
    (Item::Emerald, 2, 6, 0.7),
    (Item::DiamondSword, 1, 1, 0.15),
    (Item::DiamondPickaxe, 1, 1, 0.15),
    (Item::Purpur, 8, 24, 0.6),
    (Item::BlazePowder, 2, 6, 0.4),
];

/// Torches and chests for strongholds and cities a player has come near.
fn furnish(
    mut commands: Commands,
    time: Res<Time>,
    terrain: Res<Terrain>,
    mut end: ResMut<EndProgress>,
    players: Query<&Transform, Or<(With<Player>, With<AvatarOf>)>>,
    mut since: Local<f32>,
) {
    *since += time.delta_secs();
    if *since < 2.0 {
        return;
    }
    *since = 0.0;
    for p in &players {
        let at = p.translation.xz();
        if is_end(p.translation) {
            for city in terrain.end().cities_near(at, CITY_RADIUS) {
                if end.furnished.contains(&city.id) {
                    continue;
                }
                end.furnished.push(city.id);
                for (i, spot) in city.chests.iter().enumerate() {
                    let chest = props::spawn(
                        &mut commands,
                        PropKind::Chest,
                        Transform::from_translation(spot.at).with_rotation(Quat::from_rotation_y(spot.yaw)),
                        0.0,
                    );
                    let mut state = loot(city.id ^ i as u32, &CITY_LOOT);
                    if spot.elytra {
                        state.slots[13] = Some(Stack::new(Item::Elytra, 1));
                    }
                    commands.entity(chest).insert(state);
                }
            }
        } else if p.translation.y < 20.0 {
            for s in terrain.strongholds_near(at - STRONGHOLD_RADIUS, at + STRONGHOLD_RADIUS) {
                if end.furnished.contains(&s.id) || s.center().distance(at) > STRONGHOLD_RADIUS {
                    continue;
                }
                end.furnished.push(s.id);
                for spot in &s.torches {
                    props::spawn(&mut commands, PropKind::Torch, Transform::from_translation(*spot), 0.0);
                }
                for (i, spot) in s.chests.iter().enumerate() {
                    let chest = props::spawn(&mut commands, PropKind::Chest, Transform::from_translation(*spot), 0.0);
                    commands.entity(chest).insert(loot(s.id ^ i as u32, &STRONGHOLD_LOOT));
                }
            }
        }
    }
}

/// Standing in a portal long enough carries the player through.
fn travel(
    mut commands: Commands,
    time: Res<Time>,
    creative: Res<Creative>,
    terrain: Res<Terrain>,
    player: Single<(Entity, &mut Player, &mut Transform), With<Body>>,
    portals: Query<&EndPortal>,
    mut toast: ResMut<Toast>,
    mut sounds: MessageWriter<PlaySound>,
    mut inside: Local<f32>,
) {
    let (entity, mut player, mut transform) = player.into_inner();
    let middle = transform.translation + Vec3::Y * 0.1;
    let Some(portal) = portals.iter().find(|p| p.contains(middle)) else {
        *inside = 0.0;
        return;
    };
    if *inside == 0.0 {
        sounds.write(PlaySound::ui(Sfx::Portal));
    }
    *inside += time.delta_secs();
    if *inside < if creative.0 { CREATIVE_TRAVEL_SECS } else { TRAVEL_SECS } {
        return;
    }
    *inside = 0.0;
    let (to, text) = match portal.kind {
        PortalKind::Stronghold => {
            // Facing the island, away from the edge.
            player.yaw = FRAC_PI_2;
            (ARRIVAL + Vec3::Y * 0.05, "Край. Ни неба, ни солнца: только острова и дракон")
        }
        PortalKind::Exit => (player.spawn, "Вы вернулись домой"),
        PortalKind::Gateway => match terrain.end().first_city() {
            Some(city) => (city.landing() + Vec3::Y * 0.05, "Шлюз выбросил вас на далёкий остров"),
            None => return,
        },
    };
    player::teleport(&mut commands, entity, &mut transform, to);
    sounds.write(PlaySound::ui(Sfx::Portal));
    toast.show(text.into());
}

/// Falling off the islands is falling for good.
fn void(
    mut commands: Commands,
    creative: Res<Creative>,
    mut vitals: ResMut<Vitals>,
    mut toast: ResMut<Toast>,
    player: Single<(Entity, &mut Transform), (With<Player>, With<Body>)>,
) {
    let (entity, mut transform) = player.into_inner();
    if !is_end(transform.translation) || transform.translation.y > VOID_Y || vitals.health <= 0.0 {
        return;
    }
    if creative.0 {
        player::teleport(&mut commands, entity, &mut transform, ARRIVAL);
        toast.show("Пустота вернула вас на платформу".into());
    } else {
        vitals.damage(1000.0);
        toast.show("Вы упали в пустоту".into());
    }
}

pub type EndPortalMaterial = ExtendedMaterial<StandardMaterial, EndPortalExtension>;

/// Black with stars drifting deep inside it.
#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
pub struct EndPortalExtension {}

impl MaterialExtension for EndPortalExtension {
    fn fragment_shader() -> ShaderRef {
        "embedded://nocubecraft/shaders/end_portal.wesl".into()
    }
}

#[derive(Resource)]
struct Looks {
    sheet: Handle<EndPortalMaterial>,
    beam: Handle<StandardMaterial>,
    mesh: Handle<Mesh>,
    column: Handle<Mesh>,
}

fn setup(
    mut commands: Commands,
    mut materials: ResMut<Assets<EndPortalMaterial>>,
    mut standard: ResMut<Assets<StandardMaterial>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    commands.insert_resource(Looks {
        sheet: materials.add(ExtendedMaterial {
            base: StandardMaterial { unlit: true, cull_mode: None, double_sided: true, ..default() },
            extension: EndPortalExtension {},
        }),
        beam: standard.add(StandardMaterial {
            base_color: Color::srgba(0.7, 0.5, 1.0, 0.3),
            emissive: LinearRgba::rgb(2.0, 1.0, 4.0),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            cull_mode: None,
            ..default()
        }),
        mesh: meshes.add(Rectangle::new(1.0, 1.0)),
        column: meshes.add(Cylinder::new(0.5, 1.0)),
    });
}

/// The sheet (and for the exit and gateway a column of light), on the host and on guests.
fn show(add: On<Add<EndPortal>>, mut commands: Commands, portals: Query<&EndPortal>, looks: Res<Looks>) {
    let Ok(portal) = portals.get(add.entity) else { return };
    let size = if portal.kind == PortalKind::Gateway { 1.0 } else { 3.0 };
    commands.entity(add.entity).insert(Visibility::default()).with_children(|p| {
        p.spawn((
            Mesh3d(looks.mesh.clone()),
            MeshMaterial3d(looks.sheet.clone()),
            Transform::from_rotation(Quat::from_rotation_x(-FRAC_PI_2)).with_scale(Vec3::new(size, size, 1.0)),
            NotShadowCaster,
        ));
        p.spawn(PointLight { color: Color::srgb(0.6, 0.5, 1.0), intensity: 200_000.0, range: 10.0, ..default() });
        if portal.kind != PortalKind::Stronghold {
            p.spawn((
                Mesh3d(looks.column.clone()),
                MeshMaterial3d(looks.beam.clone()),
                Transform::from_xyz(0.0, 100.0, 0.0).with_scale(Vec3::new(size * 0.8, 200.0, size * 0.8)),
                NotShadowCaster,
            ));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eyes_in_all_twelve_frames_open_the_portal() {
        let mut terrain = Terrain::new(1337);
        let s = terrain.nearest_stronghold(Vec2::new(5.0, 5.0));
        assert_eq!(eyes_in(&terrain, &s), 0);
        for (i, frame) in s.frames.iter().enumerate() {
            let cell = *frame * 4 + IVec3::new(2, 1, 2);
            assert_eq!(frame_at(&terrain, cell), Some(*frame), "frame {i}");
            put_eye(&mut terrain, *frame);
            assert_eq!(eyes_in(&terrain, &s), i + 1);
        }
        // A frame with an eye is still a frame, and the bump rises above it.
        let top = s.frames[0] * 4 + IVec3::new(1, 3, 1);
        assert_eq!(terrain.block(top).material, Material::EndPortalFrameEye);
        assert!(terrain.block(s.frames[0] * 4 + IVec3::new(0, 3, 0)).is_air());
    }

    #[test]
    fn a_portal_takes_those_standing_in_it() {
        let p = EndPortal { kind: PortalKind::Stronghold, center: Vec3::new(10.5, -39.25, 3.5) };
        assert!(p.contains(p.center - Vec3::Y * 0.5));
        assert!(!p.contains(p.center + Vec3::new(2.0, 0.0, 0.0)));
        assert!(!p.contains(p.center + Vec3::Y * 2.0));
    }

    #[test]
    fn loot_fills_some_slots() {
        let chest = loot(7, &CITY_LOOT);
        assert!(chest.slots.iter().flatten().count() >= 2);
    }
}
