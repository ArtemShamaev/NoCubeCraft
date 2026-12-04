//! Villages come to life when a player first comes near: villagers move into the houses, crops
//! sprout on the farms, torches light the lamps, and the smithy's chest is stocked. The streets
//! and buildings themselves are part of the generated world (see `terrain::village`).

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{
    AppState,
    containers::ChestState,
    items::{Item, PropKind, Stack},
    mobs::rand01,
    net::AvatarOf,
    player::Player,
    props::{self, WHEAT_GROW_SECS},
    terrain::{Building, BuildingKind, Terrain, Village},
    villagers::{self, Home, Profession, Villager},
};

/// Players this close bring a village to life.
const FOUND_RADIUS: f32 = 120.0;
/// Every so often a village with room to spare and at least two villagers gains another.
const BIRTH_SECS: f32 = 90.0;

pub struct VillagesPlugin;

impl Plugin for VillagesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Founded>()
            .add_systems(Update, (found, grow).run_if(in_state(AppState::Game)).run_if(crate::net::authority))
            .add_systems(OnExit(AppState::Game), |mut founded: ResMut<Founded>| founded.0.clear());
    }
}

/// Ids of villages already brought to life; saved with the world.
#[derive(Resource, Default, Clone, Serialize, Deserialize)]
pub struct Founded(pub Vec<u32>);

/// Villages within `radius` of any player.
fn villages_around(terrain: &Terrain, players: &[Vec3], radius: f32) -> Vec<std::sync::Arc<Village>> {
    let mut found: Vec<std::sync::Arc<Village>> = Vec::new();
    for p in players {
        for v in terrain.villages_near(p.xz() - radius, p.xz() + radius) {
            if v.center.xz().distance(p.xz()) < radius && !found.iter().any(|f| f.id == v.id) {
                found.push(v);
            }
        }
    }
    found
}

fn found(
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
    let around: Vec<Vec3> = players.iter().map(|t| t.translation).collect();
    for village in villages_around(&terrain, &around, FOUND_RADIUS) {
        if founded.0.contains(&village.id) || !terrain.is_ready_around(village.center + Vec3::Y * 0.5) {
            continue;
        }
        founded.0.push(village.id);
        info!("a village came to life at {}", village.center);
        for (i, b) in village.buildings.iter().enumerate() {
            furnish(&mut commands, &village, b, village.id ^ (i as u32).wrapping_mul(0x9e37_79b9));
        }
    }
}

/// Props and people for one building.
fn furnish(commands: &mut Commands, village: &Village, b: &Building, seed: u32) {
    let (w, d) = (b.width() as f32, b.depth() as f32);
    // Facing out of the door, and facing into the room from the back wall.
    let yaw = (-b.front.x as f32).atan2(-b.front.y as f32);
    let place = |commands: &mut Commands, kind: PropKind, at: Vec3| {
        props::spawn(commands, kind, Transform::from_translation(at).with_rotation(Quat::from_rotation_y(yaw)), 0.0)
    };
    match b.kind {
        BuildingKind::Farm | BuildingKind::BigFarm => {
            for x in 1..b.width() - 1 {
                if x % 6 == 0 || x % 6 == 3 {
                    continue;
                }
                for z in 1..b.depth() - 1 {
                    let at = b.at(Vec2::new(x as f32 + 0.5, z as f32 + 0.5), 0.0);
                    let age = rand01(seed ^ (x * 31 + z) as u32) * WHEAT_GROW_SECS;
                    props::spawn(commands, PropKind::Wheat, Transform::from_translation(at), age);
                }
            }
        }
        BuildingKind::Lamp => {
            place(commands, PropKind::Torch, b.at(Vec2::splat(0.5), 2.0));
        }
        BuildingKind::Well => {}
        kind => {
            place(commands, PropKind::Torch, b.at(Vec2::new(1.5, d - 1.5), 0.0));
            let professions: &[Profession] = match kind {
                BuildingKind::Library => {
                    place(commands, PropKind::CraftingTable, b.at(Vec2::new(w - 1.5, d - 1.5), 0.0));
                    &[Profession::Librarian]
                }
                BuildingKind::Smithy => {
                    place(commands, PropKind::Furnace, b.at(Vec2::new(1.5, d - 1.5), 0.0));
                    place(commands, PropKind::Furnace, b.at(Vec2::new(2.5, d - 1.5), 0.0));
                    let chest = place(commands, PropKind::Chest, b.at(Vec2::new(w - 1.5, d - 1.5), 0.0));
                    commands.entity(chest).insert(smithy_loot(seed));
                    &[Profession::Blacksmith]
                }
                BuildingKind::Butcher => &[Profession::Butcher],
                BuildingKind::Church => &[Profession::Priest],
                BuildingKind::LargeHouse => &[Profession::Farmer, Profession::random(seed ^ 0x77)],
                _ => &[Profession::random(seed)],
            };
            let home = Home { village: village.id, center: village.center, inside: b.inside(), door: b.door() };
            for (i, &profession) in professions.iter().enumerate() {
                let at = b.inside() + Vec3::new(i as f32 * 0.8, 0.1, 0.0);
                villagers::spawn(commands, &home, profession, at, seed ^ i as u32);
            }
        }
    }
}

/// What a village blacksmith keeps in the chest, as in Minecraft.
fn smithy_loot(seed: u32) -> ChestState {
    const TABLE: [(Item, u32, u32, f32); 7] = [
        (Item::IronIngot, 2, 6, 0.9),
        (Item::Bread, 1, 3, 0.8),
        (Item::Obsidian, 16, 48, 0.5),
        (Item::IronPickaxe, 1, 1, 0.3),
        (Item::IronSword, 1, 1, 0.3),
        (Item::Diamond, 1, 3, 0.25),
        (Item::Wood, 4, 8, 0.6),
    ];
    let mut chest = ChestState::default();
    let mut slot = 0;
    for (i, &(item, least, most, chance)) in TABLE.iter().enumerate() {
        let roll = rand01(seed ^ (i as u32 * 0x2f1));
        if roll < chance {
            let count = least + (rand01(seed ^ (i as u32 * 0x91)) * (most - least + 1) as f32) as u32;
            let n = chest.slots.len();
            chest.slots[slot * 3 % n] = Some(Stack::new(item, count.min(most)));
            slot += 1;
        }
    }
    chest
}

/// Villages with room for more grow, as long as two villagers are left to raise a child.
fn grow(
    mut commands: Commands,
    time: Res<Time>,
    terrain: Res<Terrain>,
    founded: Res<Founded>,
    players: Query<&Transform, Or<(With<Player>, With<AvatarOf>)>>,
    people: Query<&Villager>,
    mut since: Local<f32>,
) {
    *since += time.delta_secs();
    if *since < BIRTH_SECS {
        return;
    }
    *since = 0.0;
    let around: Vec<Vec3> = players.iter().map(|t| t.translation).collect();
    for village in villages_around(&terrain, &around, FOUND_RADIUS) {
        if !founded.0.contains(&village.id) {
            continue;
        }
        let homes: Vec<&Building> = village.buildings.iter().filter(|b| b.kind.is_house()).collect();
        let living = people.iter().filter(|p| p.village == village.id).count();
        if living < 2 || living > homes.len() {
            continue;
        }
        let seed = village.id ^ (time.elapsed_secs() as u32).wrapping_mul(0x85eb_ca6b);
        let house = homes[seed as usize % homes.len()];
        let home = Home { village: village.id, center: village.center, inside: house.inside(), door: house.door() };
        let at = village.center + Vec3::new(3.5, 0.2, 0.0);
        villagers::spawn(&mut commands, &home, Profession::random(seed), at, seed);
    }
}
