//! Bastions come to life when a player first comes near: their chests are stocked, and piglins
//! patrol the halls and bridges while brutes guard the vault of gold. The walls themselves are
//! part of the generated world (see `terrain::bastion`).

use bevy::prelude::*;

use crate::{
    AppState,
    fortresses::stock,
    items::{Item, PropKind},
    mobs::{self, Mob, MobKind, rand01},
    net::AvatarOf,
    player::Player,
    props,
    terrain::{Bastion, Terrain, is_nether},
    villages::Founded,
};

/// Players this close bring a bastion to life.
const FOUND_RADIUS: f32 = 90.0;
/// Bastion ids are kept among the villages' in the save, set apart by this mask.
const ID_MASK: u32 = 0x0f0f_0f0f;
/// How often the posts are checked for guards.
const GUARD_SECS: f32 = 6.0;
/// Piglins per post and brutes per vault post, and the most of each in the world.
const PIGLINS_PER_POST: usize = 1;
const BRUTES_PER_POST: usize = 1;
const PIGLIN_CAP: usize = 8;
const BRUTE_CAP: usize = 4;
/// A post stays quiet while a player is this close, or none is this far.
const SPAWN_NEAR: f32 = 8.0;
const SPAWN_FAR: f32 = 60.0;

pub struct BastionsPlugin;

impl Plugin for BastionsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (found, guard).run_if(in_state(AppState::Game)).run_if(crate::net::authority));
    }
}

fn near_players(terrain: &Terrain, players: &[Vec3], radius: f32) -> Vec<std::sync::Arc<Bastion>> {
    let mut found: Vec<std::sync::Arc<Bastion>> = Vec::new();
    for p in players.iter().filter(|p| is_nether(**p)) {
        for b in terrain.bastions_near(p.xz() - radius, p.xz() + radius) {
            if b.center.xz().distance(p.xz()) < radius + 90.0 && !found.iter().any(|g| g.id == b.id) {
                found.push(b);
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
    for bastion in near_players(&terrain, &around, FOUND_RADIUS) {
        let id = bastion.id ^ ID_MASK;
        if founded.0.contains(&id) || !terrain.is_ready_around(bastion.center + Vec3::Y * 0.5) {
            continue;
        }
        founded.0.push(id);
        info!("a bastion came to life at {}", bastion.center);
        for (i, at) in bastion.chests.iter().enumerate() {
            let seed = id ^ (i as u32).wrapping_mul(0x9e37_79b9);
            // The vault's chests (the keep's first four) hold more.
            let table: &[_] = if i < 4 { &VAULT_LOOT } else { &HALL_LOOT };
            // Facing the middle of the room.
            let to = (bastion.center - *at).with_y(0.0);
            let yaw = (-to.x).atan2(-to.z);
            let chest = props::spawn(
                &mut commands,
                PropKind::Chest,
                Transform::from_translation(*at).with_rotation(Quat::from_rotation_y(yaw)),
                0.0,
            );
            commands.entity(chest).insert(stock(seed, table));
        }
    }
}

/// What the vault's chests hold: gold above all, and rarely netherite.
const VAULT_LOOT: [(Item, u32, u32, f32); 11] = [
    (Item::GoldIngot, 4, 14, 0.9),
    (Item::GoldBlock, 1, 2, 0.45),
    (Item::AncientDebris, 1, 2, 0.3),
    (Item::NetheriteScrap, 1, 3, 0.3),
    (Item::NetheriteIngot, 1, 1, 0.07),
    (Item::DiamondPickaxe, 1, 1, 0.15),
    (Item::DiamondSword, 1, 1, 0.15),
    (Item::Obsidian, 3, 9, 0.5),
    (Item::EnderPearl, 1, 3, 0.4),
    (Item::Emerald, 2, 6, 0.4),
    (Item::Arrow, 6, 16, 0.4),
];

/// What the chests in the halls hold.
const HALL_LOOT: [(Item, u32, u32, f32); 7] = [
    (Item::GoldIngot, 1, 6, 0.7),
    (Item::IronIngot, 2, 8, 0.6),
    (Item::Arrow, 4, 12, 0.5),
    (Item::Emerald, 1, 3, 0.3),
    (Item::Obsidian, 2, 6, 0.3),
    (Item::EnderPearl, 1, 2, 0.2),
    (Item::DiamondAxe, 1, 1, 0.06),
];

/// Piglins patrol the halls and bridges, brutes stand over the gold.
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
    let (mut piglins, mut brutes) = (count(MobKind::Piglin), count(MobKind::PiglinBrute));
    for bastion in near_players(&terrain, &around, FOUND_RADIUS) {
        let mut post = |at: Vec3, kind: MobKind, most: usize, total: &mut usize, cap: usize| {
            let nearest = around.iter().map(|p| p.distance(at)).fold(f32::MAX, f32::min);
            let here =
                mobs.iter().filter(|(m, t)| m.kind == kind && m.alive() && t.translation.distance(at) < 10.0).count();
            if here >= most || *total >= cap || !(SPAWN_NEAR..SPAWN_FAR).contains(&nearest) {
                return;
            }
            if rand01(seed ^ (at.x as i32 as u32).wrapping_mul(31) ^ (at.z as i32 as u32)) < 0.6
                && terrain.is_ready_around(at + Vec3::Y * 0.5)
            {
                mobs::spawn(&mut commands, kind, at + Vec3::Y * 0.1, rand01(seed) * std::f32::consts::TAU);
                *total += 1;
            }
        };
        for &at in &bastion.vault {
            post(at, MobKind::PiglinBrute, BRUTES_PER_POST, &mut brutes, BRUTE_CAP);
        }
        for &at in &bastion.guards {
            post(at, MobKind::Piglin, PIGLINS_PER_POST, &mut piglins, PIGLIN_CAP);
        }
    }
}
