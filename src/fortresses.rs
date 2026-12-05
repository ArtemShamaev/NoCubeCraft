//! Nether fortresses come to life when a player first comes near: chests are stocked, nether
//! wart is planted on the soul sand, and guards appear. Blazes keep gathering on the platforms
//! and wither skeletons in the halls for as long as someone is about. The walls themselves are
//! part of the generated world (see `terrain::fortress`).

use bevy::prelude::*;

use crate::{
    AppState,
    containers::ChestState,
    items::{Item, PropKind, Stack},
    mobs::{self, Mob, MobKind, rand01},
    net::AvatarOf,
    player::Player,
    props::{self, WHEAT_GROW_SECS},
    terrain::{Fortress, Terrain, is_nether},
    villages::Founded,
};

/// Players this close bring a fortress to life.
const FOUND_RADIUS: f32 = 90.0;
/// Fortress ids are kept among the villages' in the save, set apart by this mask.
const ID_MASK: u32 = 0xf0f0_f0f0;
/// How often the platforms and halls are checked for guards.
const GUARD_SECS: f32 = 6.0;
/// Blazes per platform and wither skeletons per post, and the most of each in the world.
const BLAZES_PER_PLATFORM: usize = 2;
const WITHERS_PER_POST: usize = 1;
const MOB_CAP: usize = 8;
/// A spawner stays quiet while a player is this close, or none is this far.
const SPAWN_NEAR: f32 = 10.0;
const SPAWN_FAR: f32 = 60.0;

pub struct FortressesPlugin;

impl Plugin for FortressesPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (found, guard).run_if(in_state(AppState::Game)).run_if(crate::net::authority));
    }
}

fn near_players(terrain: &Terrain, players: &[Vec3], radius: f32) -> Vec<std::sync::Arc<Fortress>> {
    let mut found: Vec<std::sync::Arc<Fortress>> = Vec::new();
    for p in players.iter().filter(|p| is_nether(**p)) {
        for f in terrain.fortresses_near(p.xz() - radius, p.xz() + radius) {
            if f.center.xz().distance(p.xz()) < radius + 90.0 && !found.iter().any(|g| g.id == f.id) {
                found.push(f);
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
    for fortress in near_players(&terrain, &around, FOUND_RADIUS) {
        let id = fortress.id ^ ID_MASK;
        if founded.0.contains(&id) || !terrain.is_ready_around(fortress.center + Vec3::Y * 0.5) {
            continue;
        }
        founded.0.push(id);
        info!("a fortress came to life at {}", fortress.center);
        for (i, at) in fortress.chests.iter().enumerate() {
            let seed = id ^ (i as u32).wrapping_mul(0x9e37_79b9);
            // Facing the middle of the room.
            let to = (fortress.center - *at).with_y(0.0);
            let yaw = (-to.x).atan2(-to.z);
            let chest = props::spawn(
                &mut commands,
                PropKind::Chest,
                Transform::from_translation(*at).with_rotation(Quat::from_rotation_y(yaw)),
                0.0,
            );
            commands.entity(chest).insert(loot(seed));
        }
        for (i, at) in fortress.warts.iter().enumerate() {
            let age = rand01(id ^ (i as u32 * 31)) * WHEAT_GROW_SECS;
            props::spawn(&mut commands, PropKind::NetherWart, Transform::from_translation(*at), age);
        }
    }
}

/// What a fortress chest holds.
fn loot(seed: u32) -> ChestState {
    const TABLE: [(Item, u32, u32, f32); 7] = [
        (Item::Diamond, 1, 3, 0.55),
        (Item::IronIngot, 2, 6, 0.8),
        (Item::Emerald, 1, 3, 0.4),
        (Item::Obsidian, 2, 8, 0.45),
        (Item::BlazeRod, 1, 2, 0.35),
        (Item::NetherWart, 3, 7, 0.6),
        (Item::Gunpowder, 2, 5, 0.4),
    ];
    stock(seed, &TABLE)
}

/// A chest holding each item of a table of (item, fewest, most, chance) by its chance.
pub fn stock(seed: u32, table: &[(Item, u32, u32, f32)]) -> ChestState {
    let mut chest = ChestState::default();
    let mut slot = 0;
    for (i, &(item, least, most, chance)) in table.iter().enumerate() {
        if rand01(seed ^ (i as u32 * 0x2f1)) < chance {
            let count = least + (rand01(seed ^ (i as u32 * 0x91)) * (most - least + 1) as f32) as u32;
            let n = chest.slots.len();
            chest.slots[slot * 3 % n] = Some(Stack::new(item, count.min(most)));
            slot += 1;
        }
    }
    chest
}

/// Blazes gather on the platforms, wither skeletons stand in the halls and corridors.
fn guard(
    mut commands: Commands,
    time: Res<Time>,
    terrain: Res<Terrain>,
    players: Query<&Transform, Or<(With<Player>, With<AvatarOf>)>>,
    mobs: Query<(&Mob, &Transform)>,
    mut since: Local<f32>,
) {
    *since += time.delta_secs();
    if *since < GUARD_SECS {
        return;
    }
    *since = 0.0;
    let around: Vec<Vec3> = players.iter().map(|t| t.translation).collect();
    let seed = (time.elapsed_secs() * 100.0) as u32;
    let count = |kind: MobKind| mobs.iter().filter(|(m, _)| m.kind == kind && m.alive()).count();
    let (mut blazes, mut withers) = (count(MobKind::Blaze), count(MobKind::WitherSkeleton));
    for fortress in near_players(&terrain, &around, FOUND_RADIUS) {
        let mut post = |at: Vec3, kind: MobKind, most: usize, radius: f32, total: &mut usize, lift: f32| {
            let nearest = around.iter().map(|p| p.distance(at)).fold(f32::MAX, f32::min);
            let here =
                mobs.iter().filter(|(m, t)| m.kind == kind && m.alive() && t.translation.distance(at) < radius).count();
            if here >= most || *total >= MOB_CAP || !(SPAWN_NEAR..SPAWN_FAR).contains(&nearest) {
                return;
            }
            if rand01(seed ^ (at.x as i32 as u32).wrapping_mul(31) ^ (at.z as i32 as u32)) < 0.6
                && terrain.is_ready_around(at + Vec3::Y * 0.5)
            {
                mobs::spawn(&mut commands, kind, at + Vec3::Y * lift, rand01(seed) * std::f32::consts::TAU);
                *total += 1;
            }
        };
        for &at in &fortress.spawners {
            post(at + Vec3::Y * 0.5, MobKind::Blaze, BLAZES_PER_PLATFORM, 14.0, &mut blazes, 1.0);
        }
        for &at in &fortress.guards {
            post(at, MobKind::WitherSkeleton, WITHERS_PER_POST, 10.0, &mut withers, 0.1);
        }
    }
}
