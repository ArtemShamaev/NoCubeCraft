//! Creatures: farm animals graze by day, monsters hunt the player at night and in dark caves;
//! which ones depends on the biome. Wolves fed bones become dogs. In the Nether, zombie pigmen
//! leave you alone until you hit one, and ghasts float about spitting fireballs.

use std::f32::consts::TAU;

use avian3d::prelude::*;
use bevy::ecs::entity::{EntityMapper, MapEntities};
use bevy::{
    prelude::*,
    world_serialization::{WorldAsset, WorldAssetRoot, WorldInstanceReady},
};
use bevy_replicon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{
    AppState, Creative,
    archery::Shoot,
    body::{Body, Layer, MoveBodies},
    drops::Drop,
    explosions::Explode,
    hud::Toast,
    items::{Inventory, Item, PropKind, Stack},
    net::{self, Avatar, AvatarOf, Notice},
    player::{self, Player},
    props::{Prop, TORCH_SAFE_RADIUS},
    rules::Rules,
    sky::TimeOfDay,
    sound::{PlaySound, Sfx},
    survival::{Hurt, Vitals},
    terrain::{Biome, CELL, DEEP_DARK_Y, LAVA_Y, Material, NetherBiome, SEA_LEVEL, Terrain, is_end, is_nether},
    villagers::Villager,
};

const MAX_ANIMALS: usize = 8;
const MAX_MONSTERS: usize = 5;
const ANIMAL_SPAWN_SECS: f32 = 4.0;
const MONSTER_SPAWN_SECS: f32 = 10.0;
const SPAWN_MIN_DISTANCE: f32 = 16.0;
const SPAWN_MAX_DISTANCE: f32 = 26.0;
const DESPAWN_DISTANCE: f32 = 110.0;

const SIGHT: f32 = 40.0;
const ATTACK_SECS: f32 = 1.2;
/// How long a body lies after dying.
const DEATH_SECS: f32 = 1.4;
/// Health per second zombies and skeletons lose in daylight.
const SUNBURN: f32 = 2.0;
/// Archers keep about this far from the player.
const SHOOT_NEAR: f32 = 7.0;
const SHOOT_FAR: f32 = 14.0;
const ARROW_SPEED: f32 = 24.0;
/// Dogs walk up when the player is further than this, and catch up from beyond the second.
const DOG_HEEL: f32 = 3.0;
const DOG_CATCH_UP: f32 = 28.0;
/// Dogs go for monsters this close to the player.
const DOG_GUARD: f32 = 12.0;
/// Chance that a bone wins a wolf over.
const TAME_CHANCE: f32 = 0.34;
/// A creeper this close starts hissing; it goes off after the fuse, unless left far behind.
const CREEPER_NEAR: f32 = 2.4;
const CREEPER_FAR: f32 = 5.0;
const CREEPER_FUSE: f32 = 1.5;
const CREEPER_BLAST: f32 = 2.5;
/// Ghasts spit fireballs this fast and this often, and keep this far up.
const FIREBALL_SPEED: f32 = 14.0;
const GHAST_SHOT_SECS: f32 = 3.5;
const GHAST_ALTITUDE: (f32, f32) = (5.0, 14.0);
/// Blazes hover low, and fire bursts of this many small fireballs, this far apart.
const BLAZE_ALTITUDE: (f32, f32) = (2.0, 5.0);
const BLAZE_BURST: u32 = 3;
const BLAZE_BURST_GAP: f32 = 0.3;
const BLAZE_SHOT_SECS: f32 = 3.5;
const BLAZE_BALL_SPEED: f32 = 16.0;
/// Angry pigmen tell others this close, and stay angry this long.
const PIGMAN_ALERT: f32 = 16.0;
const ANGER_SECS: f32 = 40.0;
/// A piglin looks at the gold it was given this long before handing back something.
const BARTER_SECS: f32 = 3.0;
/// Piglins notice players this close.
const PIGLIN_SIGHT: f32 = 24.0;
/// Health per second lost in lava by those not born to it.
const LAVA_BURN: f32 = 4.0;
/// A shulker's peek: seconds it takes to open, look and close again, the length of its Attack clip.
pub const SHULKER_PEEK_SECS: f32 = 2.5;
/// Share of a hit that gets through a shulker's closed shell.
const SHULKER_SHELL: f32 = 0.2;
/// Below the surface by this much counts as a cave, where monsters come out by day too.
const CAVE_DEPTH: f32 = 8.0;

pub struct MobsPlugin;

impl Plugin for MobsPlugin {
    fn build(&self, app: &mut App) {
        app.add_client_message::<Summon>(Channel::Ordered)
            .add_mapped_client_message::<Attack>(Channel::Ordered)
            .add_mapped_client_message::<Order>(Channel::Ordered)
            .replicate::<Mob>()
            .add_observer(dress_mob)
            .add_systems(Startup, setup)
            .add_systems(
                Update,
                (summon, bring_dogs, take_orders).run_if(in_state(AppState::Game)).run_if(crate::net::authority),
            )
            .add_systems(
                Update,
                (spawn_mobs, think)
                    .chain()
                    .before(MoveBodies)
                    .run_if(in_state(AppState::Game))
                    .run_if(|time: Res<Time<Virtual>>| !time.is_paused())
                    .run_if(crate::net::authority),
            )
            .add_systems(Update, die.after(MoveBodies).run_if(in_state(AppState::Game)).run_if(crate::net::authority))
            .add_systems(Update, (animate, swell).after(MoveBodies).run_if(in_state(AppState::Game)));
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum MobKind {
    Sheep,
    Zombie,
    Cow,
    Pig,
    Chicken,
    Spider,
    Wolf,
    Skeleton,
    Pigman,
    Ghast,
    Creeper,
    Blaze,
    WitherSkeleton,
    MagmaCube,
    Enderman,
    EnderDragon,
    Warden,
    Piglin,
    PiglinBrute,
    Shulker,
}

/// What makes each kind of creature different.
#[derive(Clone, Copy)]
pub struct Species {
    pub health: f32,
    radius: f32,
    height: f32,
    walk: f32,
    run: f32,
    /// Damage per bite or arrow; zero for animals, which flee instead.
    pub damage: f32,
    /// Items dropped: item, at least, at most.
    drops: &'static [(Item, u32, u32)],
    /// The glTF file with its model and six clips.
    model: &'static str,
    /// Leaves players alone until hurt.
    neutral: bool,
    /// Floats instead of walking.
    flying: bool,
    /// Lava doesn't hurt it.
    fireproof: bool,
    /// Clip indices in the glTF file: idle, walk, run, attack, hurt, death.
    clips: [usize; 6],
    pub scale: f32,
}

/// A creature to put into the world right away (the `summon` cheat).
#[derive(Message, Serialize, Deserialize)]
pub struct Summon {
    pub kind: MobKind,
    pub at: Vec3,
    pub yaw: f32,
}

fn summon(mut commands: Commands, mut summons: MessageReader<FromClient<Summon>>) {
    for s in summons.read() {
        spawn_mob(&mut commands, Mob::new(s.message.kind), s.message.at, s.message.yaw);
    }
}

/// A player hitting a creature, sent to wherever creatures live.
#[derive(Message, Serialize, Deserialize, Clone, Copy)]
pub struct Attack {
    pub mob: Entity,
    pub damage: f32,
    pub from: Vec3,
}

impl MapEntities for Attack {
    fn map_entities<M: EntityMapper>(&mut self, mapper: &mut M) {
        self.mob = mapper.get_mapped(self.mob);
    }
}

/// What a player tells a creature: a bone to a wolf, or "sit" to a dog.
#[derive(Message, Serialize, Deserialize, Clone, Copy)]
pub struct Order {
    pub mob: Entity,
    pub order: OrderKind,
}

#[derive(Serialize, Deserialize, Clone, Copy)]
pub enum OrderKind {
    /// Fed a bone; the roll decides if it takes.
    Tame(f32),
    Sit,
    /// Handed a piglin a gold ingot.
    Barter,
}

impl MapEntities for Order {
    fn map_entities<M: EntityMapper>(&mut self, mapper: &mut M) {
        self.mob = mapper.get_mapped(self.mob);
    }
}

fn take_orders(
    mut attacks: MessageReader<FromClient<Attack>>,
    mut orders: MessageReader<FromClient<Order>>,
    mut mobs: Query<(&mut Mob, &mut Body, &Transform)>,
    mut notices: MessageWriter<ToClients<Notice>>,
) {
    for attack in attacks.read() {
        if let Ok((mut mob, mut body, transform)) = mobs.get_mut(attack.message.mob) {
            mob.hit(&mut body, attack.message.damage, attack.message.from, transform.translation);
        }
    }
    for order in orders.read() {
        let Ok((mut mob, ..)) = mobs.get_mut(order.message.mob) else { continue };
        let text = match order.message.order {
            OrderKind::Sit if mob.tame => {
                mob.sitting = !mob.sitting;
                if mob.sitting { "Пёс сидит" } else { "Пёс идёт за вами" }
            }
            OrderKind::Sit => continue,
            OrderKind::Barter => {
                if mob.kind == MobKind::Piglin && mob.alive() && mob.barter.is_none() {
                    mob.barter = Some(BARTER_SECS);
                }
                continue;
            }
            OrderKind::Tame(roll) if mob.tame_with_bone(roll) => "Волк приручён! Теперь это ваш пёс",
            OrderKind::Tame(_) => "Волк не доверяет вам. Ещё кость?",
        };
        net::notify(&mut notices, order.client_id, text);
    }
}

impl MobKind {
    /// For the debug environment hooks; the console matches names itself.
    #[cfg(debug_assertions)]
    pub fn named(name: &str) -> Option<MobKind> {
        let name = name.replace('_', "");
        MobKind::ALL.into_iter().find(|k| format!("{k:?}").eq_ignore_ascii_case(&name))
    }

    pub const ALL: [MobKind; 20] = [
        MobKind::Sheep,
        MobKind::Zombie,
        MobKind::Cow,
        MobKind::Pig,
        MobKind::Chicken,
        MobKind::Spider,
        MobKind::Wolf,
        MobKind::Skeleton,
        MobKind::Pigman,
        MobKind::Ghast,
        MobKind::Creeper,
        MobKind::Blaze,
        MobKind::WitherSkeleton,
        MobKind::MagmaCube,
        MobKind::Enderman,
        MobKind::EnderDragon,
        MobKind::Warden,
        MobKind::Piglin,
        MobKind::PiglinBrute,
        MobKind::Shulker,
    ];

    pub fn species(self) -> &'static Species {
        match self {
            MobKind::Sheep => &Species {
                health: 8.0,
                radius: 0.45,
                height: 1.1,
                walk: 1.3,
                run: 4.5,
                damage: 0.0,
                drops: &[(Item::Mutton, 1, 2), (Item::Wool, 1, 2)],
                model: "models/sheep.glb",
                clips: [3, 7, 6, 1, 1, 0],
                scale: 0.55,
                neutral: false,
                flying: false,
                fireproof: false,
            },
            MobKind::Cow => &Species {
                health: 10.0,
                radius: 0.55,
                height: 1.4,
                walk: 1.1,
                run: 4.0,
                damage: 0.0,
                drops: &[(Item::Beef, 1, 3)],
                model: "models/cow.glb",
                clips: [12, 9, 4, 0, 6, 2],
                scale: 0.3,
                neutral: false,
                flying: false,
                fireproof: false,
            },
            MobKind::Pig => &Species {
                health: 10.0,
                radius: 0.4,
                height: 0.9,
                walk: 1.2,
                run: 4.5,
                damage: 0.0,
                drops: &[(Item::Porkchop, 1, 3)],
                model: "models/pig.glb",
                clips: [2, 7, 6, 1, 1, 0],
                scale: 0.55,
                neutral: false,
                flying: false,
                fireproof: false,
            },
            MobKind::Chicken => &Species {
                health: 4.0,
                radius: 0.25,
                height: 0.6,
                walk: 1.0,
                run: 3.5,
                damage: 0.0,
                drops: &[(Item::Chicken, 1, 1), (Item::Feather, 1, 3)],
                model: "models/chicken.glb",
                clips: [3, 4, 4, 0, 0, 1],
                scale: 0.48,
                neutral: false,
                flying: false,
                fireproof: false,
            },
            MobKind::Zombie => &Species {
                health: 20.0,
                radius: 0.35,
                height: 1.8,
                walk: 1.2,
                run: 3.0,
                damage: 2.0,
                drops: &[(Item::RottenFlesh, 0, 2)],
                model: "models/zombie.glb",
                clips: [3, 6, 5, 0, 2, 1],
                scale: 0.62,
                neutral: false,
                flying: false,
                fireproof: false,
            },
            MobKind::Spider => &Species {
                health: 14.0,
                radius: 0.6,
                height: 0.8,
                walk: 1.5,
                run: 4.2,
                damage: 2.0,
                drops: &[(Item::Thread, 0, 2)],
                model: "models/spider.glb",
                clips: [2, 4, 4, 0, 0, 1],
                scale: 0.42,
                neutral: false,
                flying: false,
                fireproof: false,
            },
            MobKind::Wolf => &Species {
                health: 12.0,
                radius: 0.4,
                height: 1.0,
                walk: 1.4,
                run: 5.0,
                damage: 3.0,
                drops: &[],
                model: "models/wolf.glb",
                clips: [11, 8, 3, 0, 5, 1],
                scale: 0.36,
                neutral: false,
                flying: false,
                fireproof: false,
            },
            MobKind::Skeleton => &Species {
                health: 16.0,
                radius: 0.35,
                height: 1.8,
                walk: 1.2,
                run: 2.8,
                damage: 2.5,
                drops: &[(Item::Bone, 0, 2), (Item::Arrow, 0, 3)],
                model: "models/skeleton.glb",
                clips: [3, 6, 5, 0, 2, 1],
                scale: 0.62,
                neutral: false,
                flying: false,
                fireproof: false,
            },
            MobKind::Pigman => &Species {
                health: 20.0,
                radius: 0.4,
                height: 1.9,
                walk: 1.2,
                run: 3.6,
                damage: 4.0,
                drops: &[(Item::RottenFlesh, 0, 1), (Item::Gunpowder, 0, 1)],
                model: "models/mobs/zombie_pigman.glb",
                clips: [0, 1, 2, 3, 4, 5],
                scale: 1.0,
                neutral: true,
                flying: false,
                fireproof: true,
            },
            MobKind::Ghast => &Species {
                health: 10.0,
                radius: 1.8,
                height: 6.0,
                walk: 1.5,
                run: 2.5,
                damage: 6.0,
                drops: &[(Item::Gunpowder, 0, 2)],
                model: "models/mobs/ghast.glb",
                clips: [0, 1, 2, 3, 4, 5],
                scale: 1.0,
                neutral: false,
                flying: true,
                fireproof: true,
            },
            MobKind::Creeper => &Species {
                health: 20.0,
                radius: 0.35,
                height: 1.7,
                walk: 1.0,
                run: 2.9,
                damage: 1.0,
                drops: &[(Item::Gunpowder, 0, 2)],
                model: "models/mobs/creeper.glb",
                clips: [0, 1, 2, 3, 4, 5],
                scale: 1.0,
                neutral: false,
                flying: false,
                fireproof: false,
            },
            MobKind::Blaze => &Species {
                health: 20.0,
                radius: 0.45,
                height: 1.8,
                walk: 1.2,
                run: 3.0,
                damage: 3.0,
                drops: &[(Item::BlazeRod, 0, 1)],
                model: "models/mobs/blaze.glb",
                clips: [0, 1, 2, 3, 4, 5],
                scale: 1.0,
                neutral: false,
                flying: true,
                fireproof: true,
            },
            MobKind::WitherSkeleton => &Species {
                health: 20.0,
                radius: 0.4,
                height: 2.4,
                walk: 1.2,
                run: 3.2,
                damage: 5.0,
                drops: &[(Item::Coal, 0, 1), (Item::Bone, 0, 2)],
                model: "models/mobs/wither_skeleton.glb",
                clips: [0, 1, 2, 3, 4, 5],
                scale: 1.0,
                neutral: false,
                flying: false,
                fireproof: true,
            },
            MobKind::MagmaCube => &Species {
                health: 16.0,
                radius: 0.5,
                height: 1.0,
                walk: 1.0,
                run: 2.6,
                damage: 3.0,
                drops: &[(Item::MagmaCream, 0, 1)],
                model: "models/mobs/magma_cube.glb",
                clips: [0, 1, 2, 3, 4, 5],
                scale: 1.0,
                neutral: false,
                flying: false,
                fireproof: true,
            },
            MobKind::Enderman => &Species {
                health: 40.0,
                radius: 0.35,
                height: 2.9,
                walk: 1.4,
                run: 4.5,
                damage: 4.0,
                drops: &[(Item::EnderPearl, 0, 1)],
                model: "models/mobs/enderman.glb",
                clips: [0, 1, 2, 3, 4, 5],
                scale: 1.0,
                neutral: true,
                flying: false,
                fireproof: false,
            },
            MobKind::EnderDragon => &Species {
                health: 200.0,
                radius: 1.0,
                height: 2.4,
                walk: 2.0,
                run: 5.0,
                damage: 10.0,
                drops: &[],
                model: "models/mobs/ender_dragon.glb",
                clips: [0, 1, 2, 3, 4, 5],
                scale: 1.0,
                neutral: false,
                flying: true,
                fireproof: true,
            },
            MobKind::Warden => &Species {
                health: 250.0,
                radius: 0.6,
                height: 2.9,
                walk: 1.0,
                run: 5.2,
                damage: 12.0,
                drops: &[],
                model: "models/mobs/warden.glb",
                clips: [0, 1, 2, 3, 4, 5],
                scale: 1.0,
                neutral: false,
                flying: false,
                fireproof: true,
            },
            MobKind::Piglin => &Species {
                health: 16.0,
                radius: 0.4,
                height: 1.9,
                walk: 1.2,
                run: 3.8,
                damage: 4.0,
                drops: &[(Item::GoldIngot, 0, 1)],
                model: "models/mobs/piglin.glb",
                clips: [0, 1, 2, 3, 4, 5],
                scale: 1.0,
                neutral: false,
                flying: false,
                fireproof: false,
            },
            MobKind::PiglinBrute => &Species {
                health: 50.0,
                radius: 0.5,
                height: 2.15,
                walk: 1.1,
                run: 3.4,
                damage: 8.0,
                drops: &[(Item::GoldBlock, 0, 1)],
                model: "models/mobs/piglin_brute.glb",
                clips: [0, 1, 2, 3, 4, 5],
                scale: 1.0,
                neutral: false,
                flying: false,
                fireproof: false,
            },
            MobKind::Shulker => &Species {
                health: 24.0,
                radius: 0.45,
                height: 0.9,
                walk: 0.0,
                run: 0.0,
                damage: 2.0,
                drops: &[(Item::ShulkerShell, 0, 1)],
                model: "models/mobs/shulker.glb",
                clips: [0, 1, 2, 3, 4, 5],
                scale: 1.0,
                neutral: false,
                flying: false,
                fireproof: true,
            },
        }
    }

    /// Sits where it was put: no wandering, no despawning when left far behind.
    pub fn stationary(self) -> bool {
        self == MobKind::Shulker
    }

    /// One of the monsters, as opposed to animals, whether it's after anyone right now or not.
    pub fn monster(self) -> bool {
        self.species().damage > 0.0
    }
}

#[derive(Component, Serialize, Deserialize)]
pub struct Mob {
    pub kind: MobKind,
    pub health: f32,
    /// Seconds left of the red flash after being hit.
    pub flash: f32,
    /// Seconds left of running away (animals).
    pub scared: f32,
    /// A wolf won over with bones: follows the player and fights for them.
    pub tame: bool,
    /// A dog told to stay put.
    pub sitting: bool,
    /// Hurt by the player or their dog, so it drops loot when it dies.
    by_player: bool,
    /// Seconds until the next wander decision or attack.
    timer: f32,
    heading: Vec3,
    /// Seconds since this mob last struck.
    pub since_attack: f32,
    /// Counts down while the death animation plays.
    dying: Option<f32>,
    /// Seconds a neutral creature stays angry after being hurt.
    pub angry: f32,
    /// Seconds a creeper has been hissing.
    pub fuse: Option<f32>,
    /// Seconds into a blaze's burst of fireballs.
    burst: Option<f32>,
    /// Seconds a piglin has left of looking at the gold it was given.
    pub barter: Option<f32>,
}

impl Mob {
    pub fn new(kind: MobKind) -> Self {
        Self {
            kind,
            health: kind.species().health,
            flash: 0.0,
            scared: 0.0,
            tame: false,
            sitting: false,
            by_player: false,
            timer: 0.0,
            heading: Vec3::ZERO,
            since_attack: 9.0,
            dying: None,
            angry: 0.0,
            fuse: None,
            burst: None,
            barter: None,
        }
    }

    pub fn alive(&self) -> bool {
        self.dying.is_none()
    }

    /// A shulker with its lid down.
    pub fn shut(&self) -> bool {
        self.kind == MobKind::Shulker && self.since_attack >= SHULKER_PEEK_SECS
    }

    /// Whether it attacks the player.
    pub fn hostile(&self) -> bool {
        self.kind.monster() && !self.tame && (!self.kind.species().neutral || self.angry > 0.0)
    }

    /// Takes a hit from the player (or their dog, or arrow) at `from`.
    pub fn hit(&mut self, body: &mut Body, damage: f32, from: Vec3, at: Vec3) {
        if !self.alive() {
            return;
        }
        let shut = self.shut();
        self.health -= if shut { damage * SHULKER_SHELL } else { damage };
        self.flash = 0.25;
        self.scared = 6.0;
        self.by_player = true;
        self.angry = ANGER_SECS;
        if self.kind.stationary() {
            return;
        }
        let away = (at - from).with_y(0.0).normalize_or_zero();
        body.velocity = away * 6.0 + Vec3::Y * 4.5;
        body.ground_normal = None;
    }

    /// Feeds a wolf a bone; true if it is now a dog.
    pub fn tame_with_bone(&mut self, roll: f32) -> bool {
        if self.kind != MobKind::Wolf || !self.alive() || roll >= TAME_CHANCE {
            return false;
        }
        self.tame = true;
        self.health = self.kind.species().health;
        true
    }
}

/// A dog, as saved with the world.
#[derive(Clone, Serialize, Deserialize)]
pub struct SavedDog {
    pub position: Vec3,
    pub health: f32,
    pub sitting: bool,
}

impl SavedDog {
    pub fn of(mob: &Mob, transform: &Transform) -> Option<Self> {
        (mob.tame && mob.alive()).then_some(Self {
            position: transform.translation,
            health: mob.health,
            sitting: mob.sitting,
        })
    }
}

/// Dogs from a save, waiting for the ground under the player to load.
#[derive(Resource)]
pub struct SavedDogs(pub Vec<SavedDog>);

fn bring_dogs(
    mut commands: Commands,
    dogs: Option<Res<SavedDogs>>,
    player: Query<&Transform, (With<Player>, With<Body>)>,
) {
    let (Some(dogs), Ok(player)) = (dogs, player.single()) else { return };
    for (i, dog) in dogs.0.iter().enumerate() {
        // A dog left far away (or in another world) comes along anyway.
        let near = dog.position.distance(player.translation) < DOG_CATCH_UP;
        let at = if near { dog.position } else { player.translation + Vec3::new(i as f32 * 0.6 - 1.0, 0.3, 1.0) };
        let mob = Mob { tame: true, sitting: dog.sitting && near, health: dog.health, ..Mob::new(MobKind::Wolf) };
        spawn_mob(&mut commands, mob, at, 0.0);
    }
    commands.remove_resource::<SavedDogs>();
}

/// A creature's model and its animation clips, loaded from `assets/models`.
struct Model {
    scene: Handle<WorldAsset>,
    graph: Handle<AnimationGraph>,
    idle: AnimationNodeIndex,
    walk: AnimationNodeIndex,
    run: AnimationNodeIndex,
    attack: AnimationNodeIndex,
    hurt: AnimationNodeIndex,
    death: AnimationNodeIndex,
    scale: f32,
}

/// One model per kind, in `MobKind::ALL` order.
#[derive(Resource)]
struct MobModels(Vec<Model>);

impl MobModels {
    fn get(&self, kind: MobKind) -> &Model {
        &self.0[kind as usize]
    }
}

fn setup(mut commands: Commands, server: Res<AssetServer>, mut graphs: ResMut<Assets<AnimationGraph>>) {
    let mut load = |kind: MobKind| {
        let Species { model: path, clips, scale, .. } = *kind.species();
        let (graph, nodes) =
            AnimationGraph::from_clips(clips.map(|i| server.load(GltfAssetLabel::Animation(i).from_asset(path))));
        Model {
            scene: server.load(GltfAssetLabel::Scene(0).from_asset(path)),
            graph: graphs.add(graph),
            idle: nodes[0],
            walk: nodes[1],
            run: nodes[2],
            attack: nodes[3],
            hurt: nodes[4],
            death: nodes[5],
            scale,
        }
    };
    commands.insert_resource(MobModels(MobKind::ALL.map(&mut load).into()));
}

/// Links a mob to the animation player inside its model, once the model has spawned.
#[derive(Component)]
struct Animated {
    player: Entity,
    playing: AnimationNodeIndex,
    /// Where it was last frame, and how fast it has been moving: guests see only positions.
    last: Vec3,
    speed: f32,
}

/// A creature that thinks: only where the world is owned. Its looks come from [`dress_mob`].
pub fn spawn_mob(commands: &mut Commands, mob: Mob, at: Vec3, yaw: f32) {
    let species = mob.kind.species();
    let mut body = Body::new(species.radius, species.height);
    body.flying = species.flying;
    commands.spawn((
        DespawnOnExit(AppState::Game),
        Replicated,
        mob,
        body,
        Transform::from_translation(at).with_rotation(Quat::from_rotation_y(yaw)),
    ));
}

/// Puts a fresh creature of a kind into the world (for fortress guards and the like).
pub fn spawn(commands: &mut Commands, kind: MobKind, at: Vec3, yaw: f32) {
    spawn_mob(commands, Mob::new(kind), at, yaw);
}

/// Model and collider for a creature, on the host and on every guest.
fn dress_mob(add: On<Add<Mob>>, mut commands: Commands, mobs: Query<&Mob>, models: Res<MobModels>) {
    let Ok(mob) = mobs.get(add.entity) else { return };
    let kind = mob.kind;
    let species = kind.species();
    let shape = Body::new(species.radius, species.height);
    let collider = Collider::compound(vec![(shape.center_offset(), Quat::IDENTITY, shape.collider())]);
    let mob = add.entity;
    commands.entity(mob).insert((RigidBody::Kinematic, collider, Visibility::default()));
    let model = models.get(kind);
    // Models face +Z; mobs walk towards -Z.
    commands
        .spawn((
            WorldAssetRoot(model.scene.clone()),
            Transform::from_rotation(Quat::from_rotation_y(std::f32::consts::PI)).with_scale(Vec3::splat(model.scale)),
            ChildOf(mob),
        ))
        .observe(
            move |ready: On<WorldInstanceReady>,
                  mut commands: Commands,
                  models: Res<MobModels>,
                  children: Query<&Children>,
                  mut players: Query<&mut AnimationPlayer>| {
                let model = models.get(kind);
                for child in children.iter_descendants(ready.entity) {
                    if let Ok(mut player) = players.get_mut(child) {
                        player.play(model.idle).repeat();
                        commands.entity(child).insert(AnimationGraphHandle(model.graph.clone()));
                        commands.entity(mob).insert(Animated {
                            player: child,
                            playing: model.idle,
                            last: Vec3::ZERO,
                            speed: 0.0,
                        });
                        break;
                    }
                }
            },
        );
}

/// A creeper swells before it blows.
pub(crate) fn swell(time: Res<Time>, mobs: Query<(&Mob, &Children)>, mut parts: Query<&mut Transform>) {
    for (mob, children) in &mobs {
        if mob.kind != MobKind::Creeper {
            continue;
        }
        let Some(&root) = children.first() else { continue };
        let Ok(mut t) = parts.get_mut(root) else { continue };
        let fuse = mob.fuse.map_or(0.0, |f| (f / CREEPER_FUSE).min(1.0));
        let flicker = if fuse > 0.0 { 1.0 + 0.05 * (time.elapsed_secs() * 20.0).sin() } else { 1.0 };
        t.scale = Vec3::splat(mob.kind.species().scale * (1.0 + 0.25 * fuse) * flicker);
    }
}

fn spawn_mobs(
    mut commands: Commands,
    time: Res<Time>,
    terrain: Res<Terrain>,
    time_of_day: Res<TimeOfDay>,
    spatial_query: SpatialQuery,
    player: Single<&Transform, (With<Player>, With<Body>)>,
    guests: Query<&Transform, With<AvatarOf>>,
    mobs: Query<&Mob>,
    props: Query<(&Prop, &Transform)>,
    rules: Res<Rules>,
    mut animal_timer: Local<f32>,
    mut monster_timer: Local<f32>,
) {
    if !rules.mob_spawning {
        return;
    }
    let dt = time.delta_secs();
    let seed = (time.elapsed_secs() * 1000.0) as u32;
    // Creatures come to life around one of the players, a different one each time.
    let around: Vec<Vec3> = guests.iter().map(|t| t.translation).chain([player.translation]).collect();
    let center = around[(rand01(seed ^ 0x7f4a) * around.len() as f32) as usize % around.len()];
    let nether = is_nether(center);
    let end = is_end(center);
    // Deep in caves it's always night.
    let cave = !nether && !end && center.y < terrain.surface_height(center.x, center.z) - CAVE_DEPTH;
    // Nothing wanders the deep dark but the Warden.
    if cave && center.y < DEEP_DARK_Y {
        return;
    }
    let night = time_of_day.is_night() || nether || end || cave;
    // Peaceful: only the daytime animals come.
    if rules.peaceful && night {
        return;
    }
    let (timer, period, max) = if night {
        (&mut *monster_timer, MONSTER_SPAWN_SECS, MAX_MONSTERS)
    } else {
        (&mut *animal_timer, ANIMAL_SPAWN_SECS, MAX_ANIMALS)
    };
    *timer += dt;
    if *timer < period
        || mobs
            .iter()
            .filter(|m| !m.tame && m.kind.monster() == night && m.kind != MobKind::Warden && !m.kind.stationary())
            .count()
            >= max
    {
        return;
    }
    *timer = 0.0;

    let angle = rand01(seed) * TAU;
    let (near, far) = if cave { (8.0, 20.0) } else { (SPAWN_MIN_DISTANCE, SPAWN_MAX_DISTANCE) };
    let distance = near + rand01(seed ^ 0x9e37) * (far - near);
    let xz = center + Vec3::new(angle.cos(), 0.0, angle.sin()) * distance;
    // Each biome has its own creatures.
    let pick = |kinds: &[MobKind]| kinds.get((rand01(seed ^ 0x3c6e) * kinds.len() as f32) as usize).copied();
    use MobKind::*;
    let kind = match (night, terrain.biome(xz.x, xz.z)) {
        _ if end => pick(&[Enderman]),
        _ if nether => pick(match terrain.nether_biome(xz.x, xz.z) {
            NetherBiome::Wastes => &[Pigman, Pigman, Ghast],
            NetherBiome::CrimsonForest => &[Pigman, Pigman, Piglin],
            NetherBiome::WarpedForest => &[Enderman],
            NetherBiome::SoulSandValley => &[Skeleton, Skeleton, Ghast],
            NetherBiome::BasaltDeltas => &[MagmaCube, MagmaCube, Ghast],
        }),
        _ if cave => pick(&[Zombie, Skeleton, Spider, Creeper]),
        (false, Biome::Plains | Biome::Forest) => pick(&[Sheep, Cow, Pig, Chicken]),
        (false, Biome::Savanna) => pick(&[Cow, Sheep]),
        (false, Biome::Swamp) => pick(&[Pig, Chicken]),
        (false, Biome::Taiga | Biome::Snowy) => pick(&[Sheep]),
        (false, Biome::Desert) => None,
        (true, Biome::Taiga | Biome::Snowy) => pick(&[Wolf, Wolf, Zombie, Skeleton, Creeper]),
        // Endermen are rare out in the open at night.
        (true, _) if rand01(seed ^ 0xe7d) < 0.07 => Some(Enderman),
        (true, _) => pick(&[Zombie, Zombie, Spider, Skeleton, Creeper]),
    };
    let Some(kind) = kind else { return };
    let solid = |p: Vec3| !terrain.block((p / CELL).floor().as_ivec3()).is_air();
    let at = if kind.species().flying {
        // Ghasts appear in the open, with room for their bulk.
        let at = xz.with_y(center.y + 6.0 + rand01(seed ^ 0x51) * 8.0);
        let room = [Vec3::ZERO, Vec3::X * 1.6, Vec3::NEG_X * 1.6, Vec3::Z * 1.6, Vec3::NEG_Z * 1.6, Vec3::Y * 3.0];
        if at.y < LAVA_Y + 2.0 || room.iter().any(|o| solid(at + *o)) {
            return;
        }
        at
    } else {
        let underground = nether || cave || end;
        let top = if underground { center.y + 8.0 } else { terrain.surface_height(xz.x, xz.z) + 20.0 };
        let reach = if underground { 16.0 } else { 60.0 };
        if !terrain.is_ready_around(xz.with_y(top - reach / 3.0)) {
            return;
        }
        // Land on whatever is actually there now, edits included.
        let filter = SpatialQueryFilter::from_mask(Layer::Solid);
        let Some(hit) = spatial_query.cast_ray(xz.with_y(top), Dir3::NEG_Y, reach, true, &filter) else { return };
        let ground = xz.with_y(top - hit.distance);
        if hit.normal.y < 0.7 || (!underground && ground.y < SEA_LEVEL + 0.5) || (nether && ground.y < LAVA_Y + 0.3) {
            return;
        }
        if (1..8).any(|k| solid(ground + Vec3::Y * (k as f32 * CELL))) {
            return;
        }
        let under = terrain.block(((ground - Vec3::Y * 0.1) / CELL).floor().as_ivec3()).material;
        if !kind.monster() && under != Material::Grass {
            return;
        }
        ground + Vec3::Y * 0.05
    };
    let lit = props.iter().any(|(p, t)| p.0 == PropKind::Torch && t.translation.distance(at) < TORCH_SAFE_RADIUS);
    if kind.monster() && lit {
        return;
    }
    spawn_mob(&mut commands, Mob::new(kind), at, angle);
}

/// Picks a direction to stroll in, or stands still, for a few seconds.
fn wander(mob: &mut Mob, seed: u32) {
    mob.timer = 2.0 + rand01(seed) * 5.0;
    let angle = rand01(seed ^ 0x51ed) * TAU;
    mob.heading = if rand01(seed ^ 0x2545) < 0.4 {
        Vec3::ZERO
    } else {
        Vec3::new(angle.cos(), 0.0, angle.sin()) * mob.kind.species().walk
    };
}

/// Whom a monster is after.
#[derive(Clone, Copy, PartialEq)]
enum Prey {
    Host,
    Guest(ClientId),
    Villager(Entity),
}

fn think(
    mut commands: Commands,
    time: Res<Time>,
    time_of_day: Res<TimeOfDay>,
    terrain: Res<Terrain>,
    (mut vitals, creative, inventory): (ResMut<Vitals>, Res<Creative>, Res<Inventory>),
    mut mobs: Query<(Entity, &mut Mob, &mut Body, &mut Transform), Without<Player>>,
    mut player: Single<(&Transform, Option<&mut Body>), With<Player>>,
    guests: Query<(&Transform, &AvatarOf, &Avatar), (Without<Player>, Without<Mob>)>,
    mut villagers: Query<(Entity, &Transform, &mut Villager), (Without<Player>, Without<Mob>)>,
    (mut shots, mut hurts, mut explode, mut sounds, mut drops): (
        MessageWriter<Shoot>,
        MessageWriter<ToClients<Hurt>>,
        MessageWriter<Explode>,
        MessageWriter<PlaySound>,
        MessageWriter<Drop>,
    ),
) {
    let dt = time.delta_secs();
    let (player_transform, player_body) = &mut *player;
    let target = player_transform.translation;
    let ready = player_body.is_some();
    let mut prey: Vec<(Vec3, Prey)> = guests.iter().map(|(t, a, _)| (t.translation, Prey::Guest(a.0))).collect();
    if ready {
        prey.push((target, Prey::Host));
    }
    if creative.0 {
        prey.clear();
    }
    // Piglins leave alone whoever holds out gold.
    let gold = |who: Prey| match who {
        Prey::Host => inventory.selected().is_some_and(|s| s.item == Item::GoldIngot),
        Prey::Guest(client) => {
            guests.iter().any(|(_, a, avatar)| a.0 == client && avatar.look.held == Some(Item::GoldIngot))
        }
        Prey::Villager(_) => false,
    };
    let greedy: Vec<(Vec3, Prey)> = prey.iter().copied().filter(|(_, who)| !gold(*who)).collect();
    let townsfolk: Vec<(Vec3, Prey)> = villagers.iter().map(|(e, t, _)| (t.translation, Prey::Villager(e))).collect();
    let everyone: Vec<Vec3> = guests.iter().map(|(t, ..)| t.translation).chain([target]).collect();
    let enemies: Vec<(Entity, Vec3)> = mobs
        .iter()
        .filter(|(_, m, ..)| m.alive() && m.hostile() && m.kind != MobKind::Warden)
        .map(|(e, _, _, t)| (e, t.translation))
        .collect();
    let angry: Vec<Vec3> = mobs
        .iter()
        .filter(|(_, m, ..)| m.kind == MobKind::Pigman && m.angry > 0.0)
        .map(|(.., t)| t.translation)
        .collect();
    let mut bites = Vec::new();
    let mut villager_bites = Vec::new();

    for (entity, mut mob, mut body, mut transform) in &mut mobs {
        // The dragon flies by its own rules (see `dragon`).
        if mob.kind == MobKind::EnderDragon {
            continue;
        }
        let here = transform.translation;
        let closest = |list: &[(Vec3, Prey)]| {
            list.iter().copied().min_by(|a, b| a.0.distance(here).total_cmp(&b.0.distance(here)))
        };
        // Zombies go for villagers as well as players.
        let nearest = match (closest(&prey), mob.kind) {
            (p, MobKind::Zombie) => [p, closest(&townsfolk)]
                .into_iter()
                .flatten()
                .min_by(|a, b| a.0.distance(here).total_cmp(&b.0.distance(here))),
            // Until hurt, a piglin ignores anyone holding gold.
            (p, MobKind::Piglin) if mob.angry > 0.0 => p,
            (_, MobKind::Piglin) => closest(&greedy),
            (p, _) => p,
        };
        let (to_player, who) = nearest.map_or((target - here, None), |(at, who)| (at - here, Some(who)));
        let alive = who.is_some();
        let far = everyone.iter().all(|p| p.distance(here) > DESPAWN_DISTANCE);
        if far && !mob.tame && !mob.kind.stationary() {
            commands.entity(entity).despawn();
            continue;
        }
        mob.flash = (mob.flash - dt).max(0.0);
        mob.scared = (mob.scared - dt).max(0.0);
        mob.angry = (mob.angry - dt).max(0.0);
        mob.timer -= dt;
        mob.since_attack += dt;
        if !mob.alive() {
            body.wish = Vec3::ZERO;
            body.jump = false;
            body.descend = false;
            continue;
        }
        // The Warden and the shulker think for themselves (see `warden`, `shulkers`).
        if matches!(mob.kind, MobKind::Warden | MobKind::Shulker) {
            continue;
        }
        let species = mob.kind.species();
        if body.in_lava && !species.fireproof {
            mob.health -= LAVA_BURN * dt;
            mob.flash = mob.flash.max(0.05);
        }
        // Pigmen stand up for each other.
        if species.neutral && mob.angry <= 0.0 && angry.iter().any(|p| p.distance(here) < PIGMAN_ALERT) {
            mob.angry = ANGER_SECS * 0.75;
        }
        let seed = (entity.to_bits() as u32).wrapping_mul(2_654_435_761) ^ (time.elapsed_secs() * 10.0) as u32;

        let flat = to_player.with_y(0.0);
        if let Some(left) = mob.barter {
            // Looks at the gold, then hands back something.
            body.wish = Vec3::ZERO;
            body.jump = false;
            turn_towards(&mut transform, flat, dt);
            if left > dt {
                mob.barter = Some(left - dt);
            } else {
                mob.barter = None;
                let (item, count) = barter_loot(seed);
                let toss = flat.normalize_or_zero() * 2.5 + Vec3::Y * 3.0;
                let at = here + Vec3::Y * 1.1;
                drops.write(Drop { stack: Stack::new(item, count), at, velocity: toss, delay: 0.5 });
            }
            continue;
        }
        let mut wish = mob.heading;
        if mob.tame {
            wish = Vec3::ZERO;
            mob.health = (mob.health + 0.5 * dt).min(species.health);
            let prey = enemies
                .iter()
                .filter(|(_, at)| at.distance(target) < DOG_GUARD)
                .min_by(|a, b| a.1.distance(here).total_cmp(&b.1.distance(here)));
            if mob.sitting {
                // Stays put until told otherwise.
            } else if (target - here).length() > DOG_CATCH_UP && ready {
                transform.translation = target + Vec3::new(1.0, 0.3, 1.0);
                body.velocity = Vec3::ZERO;
            } else if let Some(&(prey, at)) = prey {
                let to_prey = (at - here).with_y(0.0);
                wish = to_prey.normalize_or_zero() * species.run;
                if to_prey.length() < species.radius + 1.0 {
                    wish = Vec3::ZERO;
                    if mob.timer <= 0.0 {
                        mob.timer = ATTACK_SECS;
                        mob.since_attack = 0.0;
                        bites.push((prey, species.damage, here));
                    }
                }
            } else if (target - here).with_y(0.0).length() > DOG_HEEL {
                let heel = (target - here).with_y(0.0);
                let speed = if heel.length() > 8.0 { species.run } else { species.walk * 1.5 };
                wish = heel.normalize_or_zero() * speed;
            }
        } else if !mob.hostile() {
            if mob.scared > 0.0 && !mob.kind.monster() {
                wish = -flat.normalize_or_zero() * species.run;
            } else if mob.timer <= 0.0 {
                wander(&mut mob, seed);
                wish = mob.heading;
            }
        } else if alive && to_player.length() < sight(mob.kind) {
            let toward = flat.normalize_or_zero();
            let distance = flat.length();
            let chest = here + to_player + Vec3::Y * player::HEIGHT * 0.6;
            match mob.kind {
                MobKind::Skeleton => {
                    wish = if distance > SHOOT_FAR {
                        toward * species.run
                    } else if distance < SHOOT_NEAR {
                        -toward * species.walk
                    } else {
                        Vec3::ZERO
                    };
                    let eye = here + Vec3::Y * species.height * 0.85;
                    let line = chest - eye;
                    if mob.timer <= 0.0 && terrain.raycast(eye, line, line.length()).is_none() {
                        mob.timer = 2.2;
                        mob.since_attack = 0.0;
                        // Aim a little high: the arrow drops on its way.
                        let flight = line.length() / ARROW_SPEED;
                        let velocity = line / flight + Vec3::Y * 0.5 * 20.0 * flight;
                        shots.write(Shoot {
                            from: eye,
                            velocity,
                            damage: species.damage * 0.7,
                            by_player: false,
                            fire: false,
                            small: false,
                        });
                    }
                }
                MobKind::Ghast => {
                    wish = if distance < 10.0 {
                        -toward * species.walk
                    } else if distance > 26.0 {
                        toward * species.walk
                    } else {
                        mob.heading
                    };
                    let mouth = here + Vec3::Y * species.height * 0.6 + toward * (species.radius + 0.4);
                    let line = chest - mouth;
                    if mob.timer <= 0.0 && terrain.raycast(mouth, line, line.length()).is_none() {
                        mob.timer = GHAST_SHOT_SECS;
                        mob.since_attack = 0.0;
                        let velocity = line.normalize_or_zero() * FIREBALL_SPEED;
                        shots.write(Shoot {
                            from: mouth,
                            velocity,
                            damage: species.damage,
                            by_player: false,
                            fire: true,
                            small: false,
                        });
                        sounds.write(PlaySound::at(Sfx::Fireball, mouth));
                    }
                    if mob.timer <= 0.0 {
                        wander(&mut mob, seed);
                    }
                }
                MobKind::Blaze => {
                    let circle =
                        Vec3::new(-toward.z, 0.0, toward.x) * if entity.index_u32() % 2 == 0 { 1.0 } else { -1.0 };
                    wish = if distance < 6.0 {
                        -toward * species.run
                    } else if distance > 14.0 {
                        toward * species.run
                    } else {
                        circle * species.walk
                    };
                    let mouth = here + Vec3::Y * species.height * 0.8;
                    let line = chest - mouth;
                    if mob.burst.is_none() && mob.timer <= 0.0 && terrain.raycast(mouth, line, line.length()).is_none()
                    {
                        mob.timer = BLAZE_SHOT_SECS;
                        mob.burst = Some(0.0);
                    }
                    // Three small fireballs in a row.
                    if let Some(t) = mob.burst {
                        let (before, after) = ((t / BLAZE_BURST_GAP) as u32, ((t + dt) / BLAZE_BURST_GAP) as u32);
                        if t == 0.0 || (after > before && after < BLAZE_BURST) {
                            mob.since_attack = 0.0;
                            let aim = line
                                + Vec3::new(
                                    rand01(seed ^ 0x61) - 0.5,
                                    rand01(seed ^ 0x62) - 0.5,
                                    rand01(seed ^ 0x63) - 0.5,
                                );
                            shots.write(Shoot {
                                from: mouth,
                                velocity: aim.normalize_or_zero() * BLAZE_BALL_SPEED,
                                damage: species.damage,
                                by_player: false,
                                fire: true,
                                small: true,
                            });
                            sounds.write(PlaySound::at(Sfx::Fireball, mouth));
                        }
                        mob.burst = (after < BLAZE_BURST).then_some(t + dt);
                    }
                }
                MobKind::Creeper => match mob.fuse {
                    Some(_) if to_player.length() > CREEPER_FAR => mob.fuse = None,
                    Some(lit) => {
                        wish = Vec3::ZERO;
                        mob.fuse = Some(lit + dt);
                        if lit + dt >= CREEPER_FUSE {
                            explode.write(Explode { at: here + Vec3::Y * 0.8, radius: CREEPER_BLAST });
                            commands.entity(entity).despawn();
                            continue;
                        }
                    }
                    None => {
                        wish = toward * species.run;
                        if to_player.length() < CREEPER_NEAR {
                            mob.fuse = Some(0.0);
                            sounds.write(PlaySound::at(Sfx::Fuse, here + Vec3::Y));
                        }
                    }
                },
                _ => {
                    wish = toward * species.run;
                    if distance < species.radius + 1.15 && to_player.y.abs() < 2.0 + species.height * 0.5 {
                        wish = Vec3::ZERO;
                        if mob.timer <= 0.0 {
                            mob.timer = ATTACK_SECS;
                            mob.since_attack = 0.0;
                            let push = toward * 5.0 + Vec3::Y * 3.0;
                            match who {
                                Some(Prey::Guest(client)) => {
                                    hurts.write(ToClients {
                                        targets: SendTargets::Single(client),
                                        message: Hurt { amount: species.damage, push, levitate: 0.0 },
                                    });
                                }
                                Some(Prey::Villager(villager)) => villager_bites.push((villager, species.damage)),
                                Some(Prey::Host) => {
                                    vitals.damage(species.damage);
                                    if let Some(body) = player_body {
                                        body.velocity += push;
                                        body.ground_normal = None;
                                    }
                                }
                                None => {}
                            }
                        }
                    }
                }
            }
        } else if mob.timer <= 0.0 {
            wander(&mut mob, seed);
            wish = mob.heading;
        }

        let undead = matches!(mob.kind, MobKind::Zombie | MobKind::Skeleton);
        // Only direct sunlight burns: not in caves, under trees or roofs.
        if undead
            && !time_of_day.is_night()
            && !is_nether(here)
            && terrain.raycast(here + Vec3::Y * (species.height + 0.1), Vec3::Y, 48.0).is_none()
        {
            mob.health -= SUNBURN * dt;
            mob.flash = mob.flash.max(0.05);
        }

        if species.flying {
            // Keep a good height over the ground, and follow the player up or down.
            let (low, high) = if mob.kind == MobKind::Blaze { BLAZE_ALTITUDE } else { GHAST_ALTITUDE };
            let below = terrain.raycast(here + Vec3::Y * 0.1, Vec3::NEG_Y, high + 6.0).map_or(f32::MAX, |h| h.distance);
            let roof = terrain.raycast(here + Vec3::Y * species.height, Vec3::Y, 3.0).is_some();
            let climb = alive && mob.hostile() && to_player.y > if low < 3.0 { 1.5 } else { 4.0 };
            // Over the lava sea there is no ground to measure from.
            let over_lava = is_nether(here) && here.y < LAVA_Y + 3.0;
            body.jump = !roof && (below < low || climb || over_lava);
            body.descend = !body.jump && (roof || (below > high && !over_lava));
        } else {
            // Hop when walking into something; magma cubes hop all the time.
            let blocked = wish.length() > 0.5 && body.velocity.with_y(0.0).length() < wish.length() * 0.3;
            let bounce = mob.kind == MobKind::MagmaCube && wish.length() > 0.1;
            body.jump = (blocked || bounce) && body.ground_normal.is_some();
        }
        body.wish = wish;
        // Monsters keep their eyes on the player, archers above all.
        let facing = if mob.hostile() && alive && to_player.length() < sight(mob.kind) { flat } else { wish };
        turn_towards(&mut transform, facing, dt);
    }

    for (prey, damage, from) in bites {
        if let Ok((_, mut mob, mut body, transform)) = mobs.get_mut(prey) {
            mob.hit(&mut body, damage, from, transform.translation);
        }
    }
    for (villager, damage) in villager_bites {
        if let Ok((_, _, mut v)) = villagers.get_mut(villager) {
            v.hurt(damage);
        }
    }
}

fn sight(kind: MobKind) -> f32 {
    if matches!(kind, MobKind::Piglin | MobKind::PiglinBrute) { PIGLIN_SIGHT } else { SIGHT }
}

/// Swings a creature round to face `dir` (ignored when nearly zero).
fn turn_towards(transform: &mut Transform, dir: Vec3, dt: f32) {
    if dir.length() > 0.1 {
        let target = Quat::from_rotation_y((-dir.x).atan2(-dir.z));
        transform.rotation = transform.rotation.slerp(target, 1.0 - (-8.0 * dt).exp());
    }
}

/// What a piglin hands over for gold: item, fewest, most, and how often relative to the rest.
const BARTER: [(Item, u32, u32, u32); 12] = [
    (Item::Obsidian, 1, 3, 12),
    (Item::EnderPearl, 1, 2, 10),
    (Item::Quartz, 3, 8, 15),
    (Item::SoulSand, 4, 8, 15),
    (Item::Thread, 4, 10, 15),
    (Item::Flint, 3, 6, 14),
    (Item::Gravel, 6, 12, 14),
    (Item::Blackstone, 6, 12, 14),
    (Item::Glowstone, 2, 5, 5),
    (Item::MagmaCream, 1, 2, 4),
    (Item::IronIngot, 1, 3, 3),
    (Item::Arrow, 4, 10, 4),
];

fn barter_loot(seed: u32) -> (Item, u32) {
    let total: u32 = BARTER.iter().map(|b| b.3).sum();
    let mut roll = (rand01(seed ^ 0xba17) * total as f32) as u32;
    let (item, least, most, _) = BARTER
        .iter()
        .copied()
        .find(|b| match roll.checked_sub(b.3) {
            Some(rest) => {
                roll = rest;
                false
            }
            None => true,
        })
        .unwrap_or(BARTER[0]);
    (item, (least + (rand01(seed ^ 0xc0de) * (most - least + 1) as f32) as u32).min(most))
}

/// Starts the death animation (and gives loot), then removes the body once it has played.
fn die(
    mut commands: Commands,
    time: Res<Time>,
    mut toast: ResMut<Toast>,
    mut drops: MessageWriter<Drop>,
    mut mobs: Query<(Entity, &mut Mob, &Transform)>,
) {
    for (entity, mut mob, transform) in &mut mobs {
        if let Some(left) = &mut mob.dying {
            *left -= time.delta_secs();
            if *left <= 0.0 {
                commands.entity(entity).despawn();
            }
            continue;
        }
        if mob.health > 0.0 {
            continue;
        }
        mob.dying = Some(DEATH_SECS);
        if mob.tame {
            toast.show("Ваш пёс погиб".into());
        }
        // Sunburnt monsters just crumble; only the player's kills give loot.
        if !mob.by_player {
            continue;
        }
        let seed = (entity.to_bits() as u32) ^ (time.elapsed_secs() * 1000.0) as u32;
        let at = transform.translation + Vec3::Y * 0.5;
        for (i, &(item, least, most)) in mob.kind.species().drops.iter().enumerate() {
            let count = (least + (rand01(seed ^ (i as u32 * 0x77)) * (most - least + 1) as f32) as u32).min(most);
            if count > 0 {
                drops.write(Drop::pop(item, count, at, seed ^ i as u32));
            }
        }
    }
}

/// Picks the clip that fits what each mob is doing and blends into it.
fn animate(
    time: Res<Time>,
    models: Res<MobModels>,
    mut mobs: Query<(&Mob, &Transform, &mut Animated)>,
    mut players: Query<&mut AnimationPlayer>,
) {
    let dt = time.delta_secs().max(1e-3);
    for (mob, transform, mut animated) in &mut mobs {
        let model = models.get(mob.kind);
        let step = transform.translation - animated.last;
        let moved = if mob.kind.species().flying { step } else { step.with_y(0.0) }.length() / dt;
        animated.last = transform.translation;
        animated.speed += (moved - animated.speed) * (1.0 - (-8.0 * dt).exp());
        let speed = animated.speed;
        let wanted = if !mob.alive() {
            model.death
        } else if mob.since_attack < if mob.kind == MobKind::Shulker { SHULKER_PEEK_SECS } else { 0.6 } {
            model.attack
        } else if mob.flash > 0.1 && mob.kind.monster() {
            model.hurt
        } else if speed > if mob.kind == MobKind::EnderDragon { 20.0 } else { 2.6 } {
            model.run
        } else if speed > 0.3 {
            model.walk
        } else {
            model.idle
        };
        if wanted == animated.playing {
            continue;
        }
        let Ok(mut player) = players.get_mut(animated.player) else { continue };
        player.stop_all();
        let active = player.play(wanted);
        if wanted != model.death {
            active.repeat();
        }
        animated.playing = wanted;
    }
}

/// Cheap hash to [0, 1); mob behaviour doesn't need a real random generator.
pub fn rand01(seed: u32) -> f32 {
    let mut h = seed.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    h = ((h >> ((h >> 28) + 4)) ^ h).wrapping_mul(277_803_737);
    h = (h >> 22) ^ h;
    (h >> 8) as f32 / 16_777_216.0
}
