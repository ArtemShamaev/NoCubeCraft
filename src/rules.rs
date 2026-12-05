//! World rules set from the console: saved with the world, except the personal switches.

use serde::{Deserialize, Serialize};

use bevy::prelude::Resource;

#[derive(Resource, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Rules {
    /// Dying leaves the inventory alone.
    pub keep_inventory: bool,
    /// Creatures come to life by themselves.
    pub mob_spawning: bool,
    /// No monsters, and health comes back by itself.
    pub peaceful: bool,
    /// The sun stands still.
    pub daylight_frozen: bool,
    /// The `fly` cheat: flying in survival too, for this session.
    #[serde(skip)]
    pub fly: bool,
}

impl Default for Rules {
    fn default() -> Self {
        Self { keep_inventory: false, mob_spawning: true, peaceful: false, daylight_frozen: false, fly: false }
    }
}
