//! Health, hunger, falling, lava and dying.

use bevy::prelude::*;
use bevy_replicon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{
    Creative, Mode,
    body::{Body, MoveBodies},
    player::Player,
    rules::Rules,
    terrain::{CELL, Material, Terrain},
};

pub const MAX_HEALTH: f32 = 20.0;
pub const MAX_HUNGER: f32 = 20.0;
/// Seconds per point of hunger.
const HUNGER_SECS: f32 = 35.0;
/// While starving, a point of damage this often.
const STARVE_SECS: f32 = 5.0;
/// While well fed, a point of health this often.
const REGEN_SECS: f32 = 4.0;
const WELL_FED: f32 = 16.0;
/// Falls shorter than this are free.
const SAFE_FALL: f32 = 3.5;
/// Health per second lost in lava.
const LAVA_BURN: f32 = 6.0;
/// Seconds between points of damage from standing on magma.
const MAGMA_SECS: f32 = 0.5;
/// Sprinting and jumping make hungry this much faster.
const EXERTION: f32 = 2.5;
/// Too hungry to sprint at or below this.
pub const SPRINT_HUNGER: f32 = 6.0;

pub struct SurvivalPlugin;

impl Plugin for SurvivalPlugin {
    fn build(&self, app: &mut App) {
        // Hurt and hungry in every mode but death: in bed, at the market, or in the pause menu
        // while others keep playing.
        app.add_server_message::<Hurt>(Channel::Ordered).add_systems(Update, take_hurt).add_systems(
            Update,
            (fall_damage.after(MoveBodies), burn, scorch, metabolism, die)
                .chain()
                .run_if(|mode: Option<Res<State<Mode>>>| mode.is_some_and(|m| **m != Mode::Dead)),
        );
    }
}

/// A guest hurt by something in the host's world, and pushed away from it.
#[derive(Message, Serialize, Deserialize)]
pub struct Hurt {
    pub amount: f32,
    pub push: Vec3,
    /// Seconds of levitation.
    pub levitate: f32,
}

fn take_hurt(
    mut hurts: MessageReader<Hurt>,
    creative: Option<Res<Creative>>,
    vitals: Option<ResMut<Vitals>>,
    mut body: Query<&mut Body, With<Player>>,
) {
    let (Some(creative), Some(mut vitals)) = (creative, vitals) else {
        hurts.clear();
        return;
    };
    for hurt in hurts.read() {
        if !creative.0 {
            vitals.damage(hurt.amount);
        }
        if let Ok(mut body) = body.single_mut() {
            body.velocity += hurt.push;
            body.ground_normal = None;
            body.levitate = body.levitate.max(hurt.levitate);
        }
    }
}

#[derive(Resource, Clone, Serialize, Deserialize)]
pub struct Vitals {
    pub health: f32,
    pub hunger: f32,
    /// Seconds left of the red flash after taking damage.
    #[serde(skip)]
    pub hurt: f32,
    #[serde(skip)]
    clock: f32,
    /// The `god` cheat: no damage and no hunger, for this session.
    #[serde(skip)]
    pub god: bool,
}

impl Default for Vitals {
    fn default() -> Self {
        Self { health: MAX_HEALTH, hunger: MAX_HUNGER, hurt: 0.0, clock: 0.0, god: false }
    }
}

impl Vitals {
    pub fn damage(&mut self, amount: f32) {
        if self.god {
            return;
        }
        self.health = (self.health - amount).max(0.0);
        self.hurt = 0.4;
    }

    /// Food isn't wasted on someone neither hungry nor hurt.
    pub fn can_eat(&self) -> bool {
        self.hunger < MAX_HUNGER || self.health < MAX_HEALTH
    }

    pub fn eat(&mut self, hunger: f32, health: f32) {
        self.hunger = (self.hunger + hunger).min(MAX_HUNGER);
        self.health = (self.health + health).min(MAX_HEALTH);
    }
}

/// `_alive` keeps hunger from ticking while the player waits to (re)spawn.
fn metabolism(
    time: Res<Time>,
    creative: Res<Creative>,
    rules: Res<Rules>,
    mut vitals: ResMut<Vitals>,
    body: Single<&Body, With<Player>>,
) {
    let dt = time.delta_secs();
    vitals.hurt = (vitals.hurt - dt).max(0.0);
    if vitals.god {
        vitals.hunger = MAX_HUNGER;
    }
    if vitals.health <= 0.0 || creative.0 || vitals.god {
        return;
    }
    let exertion = if body.sprint || body.ground_normal.is_none() { EXERTION } else { 1.0 };
    vitals.hunger = (vitals.hunger - dt * exertion / HUNGER_SECS).max(0.0);
    let starving = vitals.hunger <= 0.0;
    let healing = (vitals.hunger >= WELL_FED || rules.peaceful) && vitals.health < MAX_HEALTH;
    // The clock only runs towards the next point while there is one to come.
    vitals.clock = if starving || healing { vitals.clock + dt } else { 0.0 };
    if starving && vitals.clock >= STARVE_SECS {
        vitals.clock = 0.0;
        vitals.damage(1.0);
    } else if healing && vitals.clock >= REGEN_SECS {
        vitals.clock = 0.0;
        vitals.health = (vitals.health + 1.0).min(MAX_HEALTH);
    }
}

fn burn(time: Res<Time>, creative: Res<Creative>, mut vitals: ResMut<Vitals>, body: Single<&Body, With<Player>>) {
    if body.in_lava && !creative.0 {
        let hurt = vitals.hurt;
        vitals.damage(LAVA_BURN * time.delta_secs());
        // A steady burn, not a flash every frame.
        vitals.hurt = hurt.max(0.15);
    }
}

/// Standing on magma hurts, unless sneaking.
fn scorch(
    time: Res<Time>,
    creative: Res<Creative>,
    terrain: Option<Res<Terrain>>,
    mut vitals: ResMut<Vitals>,
    player: Single<(&Body, &Transform), With<Player>>,
    mut since: Local<f32>,
) {
    let (body, transform) = *player;
    let Some(terrain) = terrain else { return };
    let under = terrain.block(((transform.translation - Vec3::Y * 0.1) / CELL).floor().as_ivec3());
    if under.material != Material::Magma || body.sneak || body.ground_normal.is_none() || creative.0 {
        *since = 0.0;
        return;
    }
    *since += time.delta_secs();
    if *since >= MAGMA_SECS {
        *since = 0.0;
        vitals.damage(1.0);
    }
}

fn fall_damage(creative: Res<Creative>, mut vitals: ResMut<Vitals>, player: Single<&Body, With<Player>>) {
    if creative.0 {
        return;
    }
    let height = player.impact * player.impact / (2.0 * crate::body::GRAVITY);
    if height > SAFE_FALL {
        vitals.damage((height - SAFE_FALL).ceil());
    }
}

fn die(vitals: Res<Vitals>, mut mode: ResMut<NextState<Mode>>) {
    if vitals.health <= 0.0 {
        mode.set(Mode::Dead);
    }
}
