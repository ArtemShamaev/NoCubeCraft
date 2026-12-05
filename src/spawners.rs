//! Monster spawners, as in Minecraft: while a player is within 16 m, every 10 to 40 seconds a
//! spawner tries to put 1 to 4 of its creatures on free spots within 4 m, unless 6 already stand
//! around it. Daylight, torches and the global mob cap mean nothing to it; `mobSpawning false`
//! and peaceful difficulty do. Dungeons and fortress platforms place spawners as part of the
//! generated world, and each remembers which creature it breeds; spawners put down by players
//! breed zombies. Dungeon chests are stocked when a player first comes near.

use std::{collections::HashMap, f32::consts::TAU};

use bevy::prelude::*;

use crate::{
    AppState,
    containers::ChestState,
    items::{Item, PropKind, Stack},
    mobs::{self, Mob, MobKind, rand01},
    net::AvatarOf,
    player::Player,
    props,
    rules::Rules,
    terrain::{Brood, CELL, Material, Terrain, is_nether},
    villages::Founded,
};

/// A spawner works while a player is this close.
const ACTIVE_RANGE: f32 = 16.0;
/// Creatures appear this far from the spawner, sideways.
const SPAWN_RADIUS: f32 = 4.0;
/// Its own creatures this close count towards the crowd.
const CROWD_RADIUS: f32 = 8.0;
const MAX_NEARBY: usize = 6;
const MAX_BATCH: u32 = 4;
/// Seconds between attempts: at least, and at most.
const DELAY: (f32, f32) = (10.0, 40.0);
/// Free height a walker needs, and a flyer's room, in metres.
const CLEARANCE: f32 = 1.9;
/// How often the spawners round the players are looked up, and tries per creature to find a spot.
const SCAN_SECS: f32 = 3.0;
const SPOT_TRIES: u32 = 4;
/// Players this close bring a dungeon's chests to life; its id is kept among the villages'
/// in the save, set apart by this mask.
const FOUND_RADIUS: f32 = 90.0;
const ID_MASK: u32 = 0x5a5a_a5a5;

pub struct SpawnersPlugin;

impl Plugin for SpawnersPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (breed, stock_dungeons).run_if(in_state(AppState::Game)).run_if(crate::net::authority));
    }
}

fn creature(brood: Brood) -> MobKind {
    match brood {
        Brood::Zombie => MobKind::Zombie,
        Brood::Skeleton => MobKind::Skeleton,
        Brood::Spider => MobKind::Spider,
        Brood::Blaze => MobKind::Blaze,
    }
}

/// Seconds until the next attempt.
fn next_delay(seed: u32) -> f32 {
    DELAY.0 + rand01(seed) * (DELAY.1 - DELAY.0)
}

/// How many creatures an attempt tries for.
fn batch(seed: u32) -> usize {
    1 + (rand01(seed) * MAX_BATCH as f32) as usize % MAX_BATCH as usize
}

/// How many creatures an attempt may add, with `nearby` of its own already standing round it.
fn room(nearby: usize, wanted: usize) -> usize {
    wanted.min(MAX_NEARBY.saturating_sub(nearby))
}

/// Spawners ignore the global caps, but not the world's rules about monsters.
fn allowed(rules: &Rules) -> bool {
    rules.mob_spawning && !rules.peaceful
}

/// Counts a timer down; true once it runs out, with a new delay set.
fn tick(timer: &mut f32, dt: f32, seed: u32) -> bool {
    *timer -= dt;
    if *timer > 0.0 {
        return false;
    }
    *timer = next_delay(seed);
    true
}

struct Active {
    /// The metre block the spawner stands in.
    key: IVec3,
    centre: Vec3,
    brood: Brood,
}

#[derive(Default)]
struct Watch {
    since_scan: f32,
    active: Vec<Active>,
    timers: HashMap<IVec3, f32>,
}

/// The spawners within reach of the players that are still there.
fn nearby_spawners(terrain: &Terrain, players: &[Vec3]) -> Vec<Active> {
    let mut found: Vec<Active> = Vec::new();
    for &p in players {
        let nether = is_nether(p);
        let reach = Vec2::splat(ACTIVE_RANGE + 1.0);
        for (centre, brood) in terrain.spawners_near(nether, p.xz() - reach, p.xz() + reach) {
            let key = centre.floor().as_ivec3();
            let standing = terrain.block((centre / CELL).floor().as_ivec3()).material == Material::Spawner;
            if standing && centre.distance(p) <= ACTIVE_RANGE && !found.iter().any(|a| a.key == key) {
                found.push(Active { key, centre, brood });
            }
        }
        for key in terrain.edited_spawners(p, ACTIVE_RANGE) {
            if !found.iter().any(|a| a.key == key) {
                found.push(Active { key, centre: key.as_vec3() + 0.5, brood: Brood::Zombie });
            }
        }
    }
    found
}

fn breed(
    mut commands: Commands,
    time: Res<Time>,
    terrain: Res<Terrain>,
    rules: Res<Rules>,
    players: Query<&Transform, Or<(With<Player>, With<AvatarOf>)>>,
    mobs: Query<(&Mob, &Transform)>,
    mut watch: Local<Watch>,
) {
    let dt = time.delta_secs();
    watch.since_scan += dt;
    if watch.since_scan >= SCAN_SECS {
        watch.since_scan = 0.0;
        let around: Vec<Vec3> = players.iter().map(|t| t.translation).collect();
        let found = nearby_spawners(&terrain, &around);
        let now = time.elapsed_secs();
        // A spawner out of reach forgets its timer, a new one starts a fresh countdown.
        watch.timers.retain(|key, _| found.iter().any(|a| a.key == *key));
        for a in &found {
            watch.timers.entry(a.key).or_insert_with(|| next_delay(now.to_bits() ^ a.key.x as u32 ^ a.key.z as u32));
        }
        watch.active = found;
    }
    if !allowed(&rules) {
        return;
    }
    let Watch { active, timers, .. } = &mut *watch;
    for a in active.iter() {
        let seed = (time.elapsed_secs() * 1000.0) as u32 ^ (a.key.x as u32).wrapping_mul(0x9e37_79b9) ^ a.key.z as u32;
        let Some(timer) = timers.get_mut(&a.key) else { continue };
        if !tick(timer, dt, seed) || !terrain.is_ready_around(a.centre) {
            continue;
        }
        let kind = creature(a.brood);
        let nearby = mobs
            .iter()
            .filter(|(m, t)| m.kind == kind && m.alive() && t.translation.distance(a.centre) < CROWD_RADIUS)
            .count();
        for i in 0..room(nearby, batch(seed ^ 0x51)) as u32 {
            let seed = seed ^ i.wrapping_mul(0x85eb_ca6b);
            if let Some(at) = free_spot(&terrain, a, kind == MobKind::Blaze, seed) {
                mobs::spawn(&mut commands, kind, at, rand01(seed ^ 0x77) * TAU);
            }
        }
    }
}

/// A place within reach of the spawner where a creature fits: walkers on solid ground, flyers
/// anywhere with room.
fn free_spot(terrain: &Terrain, spawner: &Active, flyer: bool, seed: u32) -> Option<Vec3> {
    let solid = |p: Vec3| !terrain.block((p / CELL).floor().as_ivec3()).is_air();
    let room = |p: Vec3| (0..(CLEARANCE / CELL) as i32).all(|k| !solid(p + Vec3::Y * (CELL * (k as f32 + 0.5))));
    for t in 0..SPOT_TRIES {
        let seed = seed ^ t.wrapping_mul(0x2f1);
        let side = Vec2::new(rand01(seed) - 0.5, rand01(seed ^ 0x3c6e) - 0.5) * 2.0 * SPAWN_RADIUS;
        let base = Vec3::new(spawner.centre.x + side.x, spawner.key.y as f32, spawner.centre.z + side.y);
        if flyer {
            let at = base + Vec3::Y * (1.0 + rand01(seed ^ 0x9d) * 2.0);
            if room(at - Vec3::Y * 0.5) && room(at + Vec3::X * 0.8) && room(at - Vec3::X * 0.8) {
                return Some(at);
            }
            continue;
        }
        // The nearest floor within a metre of the spawner's own, going up from below it.
        let floor = (-4..=8).map(|k| base + Vec3::Y * (k as f32 * CELL)).find(|p| {
            solid(*p - Vec3::Y * 0.5 * CELL) && !solid(*p + Vec3::Y * 0.5 * CELL) && room(*p)
        });
        if let Some(floor) = floor {
            return Some(floor + Vec3::Y * 0.05);
        }
    }
    None
}

/// Dungeon chests come to life once, when someone is near.
fn stock_dungeons(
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
    for p in players.iter().map(|t| t.translation).filter(|p| !is_nether(*p)) {
        let reach = Vec2::splat(FOUND_RADIUS);
        for dungeon in terrain.dungeons_near(p.xz() - reach, p.xz() + reach) {
            let id = dungeon.id ^ ID_MASK;
            if founded.0.contains(&id) || !terrain.is_ready_around(dungeon.entry + Vec3::Y * 0.5) {
                continue;
            }
            founded.0.push(id);
            info!("a dungeon came to life at {}", dungeon.entry);
            for (i, at) in dungeon.chests.iter().enumerate() {
                let seed = id ^ (i as u32).wrapping_mul(0x9e37_79b9);
                // Facing the middle of the room.
                let to = (dungeon.spawner - *at).with_y(0.0);
                let yaw = (-to.x).atan2(-to.z);
                let chest = props::spawn(
                    &mut commands,
                    PropKind::Chest,
                    Transform::from_translation(*at).with_rotation(Quat::from_rotation_y(yaw)),
                    0.0,
                );
                commands.entity(chest).insert(loot(seed));
            }
        }
    }
}

/// What a dungeon chest holds, as in Minecraft: food, string, bones and bits of iron, now and
/// then something precious.
fn loot(seed: u32) -> ChestState {
    const TABLE: [(Item, u32, u32, f32); 14] = [
        (Item::Bread, 1, 3, 0.5),
        (Item::Wheat, 1, 4, 0.4),
        (Item::IronIngot, 1, 4, 0.6),
        (Item::GoldIngot, 1, 3, 0.35),
        (Item::Coal, 1, 4, 0.5),
        (Item::Thread, 1, 4, 0.5),
        (Item::Gunpowder, 1, 4, 0.5),
        (Item::Bone, 1, 4, 0.5),
        (Item::Arrow, 2, 8, 0.4),
        (Item::RottenFlesh, 1, 3, 0.3),
        (Item::Emerald, 1, 2, 0.15),
        (Item::Diamond, 1, 1, 0.12),
        (Item::EnderPearl, 1, 1, 0.1),
        (Item::Bow, 1, 1, 0.1),
    ];
    let mut chest = ChestState::default();
    let n = chest.slots.len();
    let mut slot = 1;
    for (i, &(item, least, most, chance)) in TABLE.iter().enumerate() {
        if rand01(seed ^ (i as u32 * 0x2f1)) < chance {
            let count = least + (rand01(seed ^ (i as u32 * 0x91)) * (most - least + 1) as f32) as u32;
            chest.slots[slot % n] = Some(Stack::new(item, count.min(most)));
            // Every other slot, so the loot is scattered; 27 is odd, so none repeats too soon.
            slot += 2;
        }
    }
    chest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attempts_come_every_ten_to_forty_seconds_with_one_to_four_creatures() {
        for seed in 0..500 {
            let d = next_delay(seed);
            assert!((10.0..40.0).contains(&d), "{d}");
            assert!((1..=4).contains(&batch(seed)));
        }
        let (mut lo, mut hi) = (f32::MAX, f32::MIN);
        for seed in 0..500 {
            lo = lo.min(next_delay(seed));
            hi = hi.max(next_delay(seed));
        }
        assert!(lo < 13.0 && hi > 37.0, "delays should spread over the whole range: {lo}..{hi}");
        assert!((1..=4).all(|n| (0..2000).any(|s| batch(s) == n)));
    }

    #[test]
    fn a_timer_fires_once_and_restarts() {
        let mut timer = 1.0;
        assert!(!tick(&mut timer, 0.4, 1));
        assert!(!tick(&mut timer, 0.4, 1));
        assert!(tick(&mut timer, 0.4, 1));
        assert!(timer >= 10.0, "{timer}");
        assert!(!tick(&mut timer, 1.0, 1));
    }

    #[test]
    fn at_most_six_stand_round_a_spawner() {
        assert_eq!(room(0, 4), 4);
        assert_eq!(room(4, 4), 2);
        assert_eq!(room(6, 3), 0);
        assert_eq!(room(9, 3), 0);
        assert_eq!(room(5, 1), 1);
    }

    #[test]
    fn the_world_rules_can_stop_spawners() {
        let mut rules = Rules::default();
        assert!(allowed(&rules));
        rules.peaceful = true;
        assert!(!allowed(&rules));
        rules = Rules { mob_spawning: false, ..Rules::default() };
        assert!(!allowed(&rules));
    }

    #[test]
    fn dungeon_loot_fits_the_chest_and_varies() {
        let sizes: Vec<usize> =
            (0..40).map(|s| loot(s * 977).slots.iter().filter(|s| s.is_some()).count()).collect();
        assert!(sizes.iter().all(|n| *n <= 14));
        assert!(sizes.iter().any(|n| *n >= 4) && sizes.iter().any(|n| *n != sizes[0]));
    }
}
