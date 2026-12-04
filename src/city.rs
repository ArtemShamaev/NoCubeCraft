//! Ancient cities come to life: soul lanterns glow around whoever walks the streets, and the
//! chests are stocked the first time a player comes near. The streets and halls themselves
//! are part of the generated world (see `terrain::ancient_city`).

use bevy::{light::NotShadowCaster, math::Vec3Swizzles, prelude::*};

use crate::{
    AppState,
    containers::ChestState,
    items::{Item, PropKind, Stack},
    mobs::rand01,
    net::AvatarOf,
    player::Player,
    props,
    terrain::Terrain,
    villages::Founded,
};

/// Players this close (across) bring a city's chests to life.
const FOUND_RADIUS: f32 = 90.0;
/// Lanterns this close to the player are lit, at most this many at once.
const LIGHT_RADIUS: f32 = 42.0;
const MAX_LIGHTS: usize = 32;
const LOOT_ROLLS: [(Item, u32, u32, f32); 11] = [
    (Item::Diamond, 1, 3, 0.45),
    (Item::DiamondPickaxe, 1, 1, 0.12),
    (Item::DiamondSword, 1, 1, 0.12),
    (Item::DiamondAxe, 1, 1, 0.1),
    (Item::DiamondShovel, 1, 1, 0.1),
    (Item::Emerald, 2, 7, 0.7),
    (Item::EchoShard, 1, 3, 0.5),
    (Item::IronIngot, 3, 9, 0.8),
    (Item::Bread, 2, 6, 0.7),
    (Item::Obsidian, 4, 12, 0.5),
    (Item::DeepslateBricks, 8, 32, 0.4),
];

pub struct CityPlugin;

impl Plugin for CityPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup)
            .add_systems(Update, stock.run_if(in_state(AppState::Game)).run_if(crate::net::authority))
            .add_systems(Update, light.run_if(in_state(AppState::Game)));
    }
}

#[derive(Resource)]
struct LanternAssets {
    orb: Handle<Mesh>,
    glow: Handle<StandardMaterial>,
}

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    commands.insert_resource(LanternAssets {
        orb: meshes.add(Sphere::new(0.2).mesh().ico(2).expect("small subdivision count")),
        glow: materials.add(StandardMaterial {
            base_color: Color::srgb(0.4, 0.9, 1.0),
            emissive: LinearRgba::rgb(2.0, 8.0, 10.0),
            ..default()
        }),
    });
}

/// Fills a city's chests the first time someone comes near.
fn stock(
    mut commands: Commands,
    time: Res<Time>,
    terrain: Res<Terrain>,
    mut founded: ResMut<Founded>,
    players: Query<&Transform, Or<(With<Player>, With<AvatarOf>)>>,
    mut since: Local<f32>,
) {
    *since += time.delta_secs();
    if *since < 2.0 {
        return;
    }
    *since = 0.0;
    for t in &players {
        let at = t.translation;
        for city in terrain.cities_near(at.xz() - FOUND_RADIUS, at.xz() + FOUND_RADIUS) {
            if founded.0.contains(&city.id) || city.center.xz().distance(at.xz()) > FOUND_RADIUS + 40.0 {
                continue;
            }
            founded.0.push(city.id);
            info!("an ancient city woke at {}", city.center);
            for (i, &(chest_at, yaw)) in city.chests.iter().enumerate() {
                let seed = city.id ^ (i as u32).wrapping_mul(0x9e37_79b9);
                let chest = props::spawn(
                    &mut commands,
                    PropKind::Chest,
                    Transform::from_translation(chest_at).with_rotation(Quat::from_rotation_y(yaw)),
                    0.0,
                );
                commands.entity(chest).insert(loot(seed));
            }
        }
    }
}

/// What a chest in the ancient city holds.
fn loot(seed: u32) -> ChestState {
    let mut chest = ChestState::default();
    let n = chest.slots.len();
    let mut slot = (rand01(seed) * n as f32) as usize;
    for (i, &(item, least, most, chance)) in LOOT_ROLLS.iter().enumerate() {
        if rand01(seed ^ (i as u32 * 0x2f1 + 7)) >= chance {
            continue;
        }
        let count = least + (rand01(seed ^ (i as u32 * 0x91 + 3)) * (most - least + 1) as f32) as u32;
        chest.slots[slot % n] = Some(Stack::new(item, count.min(most)));
        slot += 3;
    }
    chest
}

#[derive(Component)]
struct Lantern(IVec3);

/// Lanterns near the player get an orb and a cold blue light; far ones are put out.
fn light(
    mut commands: Commands,
    time: Res<Time>,
    terrain: Res<Terrain>,
    assets: Res<LanternAssets>,
    player: Query<&Transform, With<Player>>,
    lit: Query<(Entity, &Lantern)>,
    mut since: Local<f32>,
) {
    *since += time.delta_secs();
    let Ok(player) = player.single() else { return };
    if *since < 0.5 {
        return;
    }
    *since = 0.0;
    let at = player.translation;
    let mut wanted: Vec<Vec3> = terrain
        .cities_near(at.xz() - LIGHT_RADIUS, at.xz() + LIGHT_RADIUS)
        .iter()
        .flat_map(|c| c.lanterns.iter().copied())
        .filter(|p| p.distance(at) < LIGHT_RADIUS)
        .collect();
    wanted.sort_by(|a, b| a.distance(at).total_cmp(&b.distance(at)));
    wanted.truncate(MAX_LIGHTS);
    let key = |p: Vec3| (p * 4.0).round().as_ivec3();
    for (entity, lantern) in &lit {
        if !wanted.iter().any(|p| key(*p) == lantern.0) {
            commands.entity(entity).despawn();
        }
    }
    for p in wanted {
        if lit.iter().any(|(_, l)| l.0 == key(p)) {
            continue;
        }
        commands.spawn((
            Lantern(key(p)),
            DespawnOnExit(AppState::Game),
            Mesh3d(assets.orb.clone()),
            MeshMaterial3d(assets.glow.clone()),
            Transform::from_translation(p),
            NotShadowCaster,
            children![PointLight {
                color: Color::srgb(0.4, 0.85, 1.0),
                intensity: 900_000.0,
                range: 24.0,
                ..default()
            }],
        ));
    }
}
