//! Villagers: they stroll about their village by day, go indoors at night, run from zombies,
//! and trade with players for emeralds. A profession decides what each one offers.

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy_replicon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{
    AppState,
    body::{Body, MoveBodies},
    items::Item,
    mobs::{Mob, MobKind, rand01},
    net::{Avatar, AvatarOf, Look},
    player::Player,
    sky::TimeOfDay,
};

/// Players never have this token, so villagers are never taken for one.
pub const TOKEN: u64 = u64::MAX;
const WALK: f32 = 1.8;
const RUN: f32 = 3.8;
const ARRIVED: f32 = 1.0;
/// Someone who can't get somewhere in this long gives up and thinks again.
const STUCK_SECS: f32 = 20.0;
/// How far from the well villagers stroll.
const ROAM: f32 = 24.0;
/// Zombies this close send villagers running.
const DANGER: f32 = 8.0;
/// Villagers stop to look at players this close.
const CURIOUS: f32 = 4.0;
/// This close to the middle of their room counts as indoors.
const INDOORS: f32 = 2.5;
pub const HEALTH: f32 = 20.0;

pub struct VillagersPlugin;

impl Plugin for VillagersPlugin {
    fn build(&self, app: &mut App) {
        app.replicate::<Trader>().add_observer(shape).add_systems(
            Update,
            live.before(MoveBodies)
                .run_if(in_state(AppState::Game))
                .run_if(crate::net::authority)
                .run_if(|time: Res<Time<Virtual>>| !time.is_paused()),
        );
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
pub enum Profession {
    Farmer,
    Librarian,
    Priest,
    Blacksmith,
    Butcher,
}

impl Profession {
    pub fn name(self) -> &'static str {
        match self {
            Profession::Farmer => "Фермер",
            Profession::Librarian => "Библиотекарь",
            Profession::Priest => "Священник",
            Profession::Blacksmith => "Кузнец",
            Profession::Butcher => "Мясник",
        }
    }

    /// A newcomer's profession: farmers are the most common.
    pub fn random(seed: u32) -> Self {
        const ODDS: [Profession; 7] = [
            Profession::Farmer,
            Profession::Farmer,
            Profession::Farmer,
            Profession::Librarian,
            Profession::Priest,
            Profession::Blacksmith,
            Profession::Butcher,
        ];
        ODDS[(rand01(seed) * ODDS.len() as f32) as usize % ODDS.len()]
    }

    /// The skin (one of `avatars::SKINS`) that goes with the trade.
    fn skin(self) -> u8 {
        match self {
            Profession::Farmer => 7,
            Profession::Librarian => 1,
            Profession::Priest => 2,
            Profession::Blacksmith => 5,
            Profession::Butcher => 6,
        }
    }

    fn holds(self) -> Option<Item> {
        match self {
            Profession::Farmer => Some(Item::Wheat),
            Profession::Blacksmith => Some(Item::IronIngot),
            Profession::Butcher => Some(Item::Porkchop),
            Profession::Librarian | Profession::Priest => None,
        }
    }
}

/// What everyone sees of a villager's trade: the profession, and the seed of their offers.
#[derive(Component, Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub struct Trader {
    pub profession: Profession,
    pub seed: u32,
}

#[derive(Component, Clone, Serialize, Deserialize)]
pub struct Villager {
    pub village: u32,
    /// The well, the room this villager sleeps in, and the way in and out of it.
    center: Vec3,
    home: Vec3,
    door: Vec3,
    pub health: f32,
    task: Task,
    /// Seconds spent on the current task.
    since: f32,
}

impl Villager {
    pub fn hurt(&mut self, damage: f32) {
        self.health -= damage;
    }
}

#[derive(Clone, Copy, Serialize, Deserialize, Debug)]
enum Task {
    /// Standing about for this many more seconds.
    Idle(f32),
    Walk(Vec3),
    Run(Vec3),
}

/// A villager as saved with the world.
#[derive(Clone, Serialize, Deserialize)]
pub struct SavedVillager {
    pub villager: Villager,
    pub trader: Trader,
    pub at: Vec3,
}

/// Where a villager lives: the village's well, and the inside and the door of their house.
pub struct Home {
    pub village: u32,
    pub center: Vec3,
    pub inside: Vec3,
    pub door: Vec3,
}

pub fn spawn(commands: &mut Commands, home: &Home, profession: Profession, at: Vec3, seed: u32) {
    let villager = Villager {
        village: home.village,
        center: home.center,
        home: home.inside,
        door: home.door,
        health: HEALTH,
        task: Task::Idle(1.0),
        since: 0.0,
    };
    restore(commands, &SavedVillager { villager, trader: Trader { profession, seed }, at });
}

pub fn restore(commands: &mut Commands, saved: &SavedVillager) {
    let profession = saved.trader.profession;
    commands.spawn((
        DespawnOnExit(AppState::Game),
        Replicated,
        Avatar {
            name: format!("Житель, {}", profession.name().to_lowercase()),
            token: TOKEN,
            look: Look { skin: profession.skin(), held: profession.holds(), ..default() },
        },
        saved.trader,
        saved.villager.clone(),
        Body::new(0.35, 1.8),
        Transform::from_translation(saved.at),
    ));
}

/// Something to click on, here and on guests' screens.
fn shape(add: On<Add<Trader>>, mut commands: Commands) {
    let body = Body::new(0.35, 1.8);
    let collider = Collider::compound(vec![(body.center_offset(), Quat::IDENTITY, body.collider())]);
    commands.entity(add.entity).insert((RigidBody::Kinematic, collider));
}

fn live(
    mut commands: Commands,
    time: Res<Time>,
    time_of_day: Res<TimeOfDay>,
    mut people: Query<(Entity, &mut Villager, &mut Body, &mut Transform)>,
    players: Query<&Transform, (Or<(With<Player>, With<AvatarOf>)>, Without<Villager>)>,
    mobs: Query<(&Mob, &Transform), Without<Villager>>,
) {
    let dt = time.delta_secs();
    let night = time_of_day.is_night();
    let zombies: Vec<Vec3> =
        mobs.iter().filter(|(m, _)| m.kind == MobKind::Zombie && m.alive()).map(|(_, t)| t.translation).collect();
    let players: Vec<Vec3> = players.iter().map(|t| t.translation).collect();
    for (entity, mut person, mut body, mut transform) in &mut people {
        if person.health <= 0.0 {
            commands.entity(entity).despawn();
            continue;
        }
        let here = transform.translation;
        person.since += dt;
        body.wish = Vec3::ZERO;
        body.jump = false;
        let seed = (entity.to_bits() as u32) ^ (time.elapsed_secs() * 7.0) as u32;
        let danger = zombies
            .iter()
            .filter(|z| z.distance(here) < DANGER)
            .min_by(|a, b| a.distance(here).total_cmp(&b.distance(here)));
        let watched = players.iter().find(|p| p.distance(here) < CURIOUS).copied();

        // Houses are left and entered by the door.
        let indoors = here.xz().distance(person.home.xz()) < INDOORS;
        let at_door = here.xz().distance(person.door.xz()) < ARRIVED;
        let task = match person.task {
            _ if danger.is_some() => {
                let away = (here - *danger.expect("checked")).with_y(0.0).normalize_or(Vec3::X);
                Task::Run(here + away * 6.0)
            }
            Task::Run(_) => Task::Idle(1.0),
            // At night everyone heads home and stays there.
            _ if night && here.xz().distance(person.home.xz()) > ARRIVED => {
                Task::Walk(if indoors || at_door { person.home } else { person.door })
            }
            Task::Idle(_) if night => Task::Idle(1.0),
            Task::Idle(left) if left > dt => Task::Idle(if watched.is_some() { left.max(1.0) } else { left - dt }),
            Task::Idle(_) if indoors => Task::Walk(person.door),
            Task::Idle(_) => {
                let angle = rand01(seed) * std::f32::consts::TAU;
                let reach = 3.0 + rand01(seed ^ 0x55) * (ROAM - 3.0);
                Task::Walk(person.center + Vec3::new(angle.cos(), 0.0, angle.sin()) * reach)
            }
            // Out of the door, straight on to wherever they were going.
            Task::Walk(to) if at_door && to.xz().distance(person.door.xz()) < 0.1 && !night => Task::Idle(0.0),
            Task::Walk(to) if here.xz().distance(to.xz()) < ARRIVED || person.since > STUCK_SECS => {
                Task::Idle(3.0 + rand01(seed ^ 0x99) * 8.0)
            }
            walk => walk,
        };
        if std::mem::discriminant(&task) != std::mem::discriminant(&person.task) {
            person.since = 0.0;
        }
        person.task = task;

        let facing = match task {
            Task::Walk(to) | Task::Run(to) => {
                let flat = (to - here).with_y(0.0);
                let speed = if matches!(task, Task::Run(_)) { RUN } else { WALK };
                body.wish = flat.normalize_or_zero() * speed;
                body.jump = body.ground_normal.is_some() && body.velocity.with_y(0.0).length() < speed * 0.3;
                flat
            }
            Task::Idle(_) => watched.map_or(Vec3::ZERO, |p| (p - here).with_y(0.0)),
        };
        if facing.length() > 0.1 {
            let yaw = (-facing.x).atan2(-facing.z);
            transform.rotation = transform.rotation.slerp(Quat::from_rotation_y(yaw), (8.0 * dt).min(1.0));
        }
    }
}
