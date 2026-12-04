//! The deep: below about -16 m stone is deepslate, and below -40 m the caverns widen into the
//! deep dark, where sculk spreads over floors and walls and sensors and shriekers lie in wait.

use bevy::math::{IVec3, Vec3};

use super::{
    blocks::Material,
    generator::{hash3, value_noise},
};

/// Stone starts turning to deepslate here and is all deepslate by `DEEPSLATE_FULL`.
pub const DEEPSLATE_TOP: f32 = -12.0;
pub const DEEPSLATE_FULL: f32 = -20.0;
/// The deep dark: bigger caverns and sculk below this height.
pub const DEEP_DARK_Y: f32 = -40.0;
/// How much lower the cavern threshold goes in the deep dark.
pub const CAVERN_DEEPENING: f32 = 0.17;
/// Share of sculk-covered floor columns (a metre wide) holding a sensor or a shrieker.
const SENSOR_CHANCE: f32 = 0.035;
const SHRIEKER_CHANCE: f32 = 0.004;

/// Whether rock at `p` is deepslate: a patchy blend over a few metres, then all of it.
pub fn is_deepslate(p: Vec3) -> bool {
    let k = (DEEPSLATE_TOP - p.y) / (DEEPSLATE_TOP - DEEPSLATE_FULL);
    if k >= 1.0 {
        return true;
    }
    k > 0.0 && value_noise(p * 0.9, 0xdee9) < k * 0.9
}

/// How much further down the deep dark has opened up caverns at this height, 0..1.
pub fn deep_dark(y: f32) -> f32 {
    ((DEEP_DARK_Y - y) / 6.0).clamp(0.0, 1.0)
}

/// Whether sculk grows around `p`: big patches, only in the deep dark.
pub fn in_sculk_patch(p: Vec3) -> bool {
    p.y < DEEP_DARK_Y && value_noise(p * 0.22, 0x5c01) > 0.57
}

/// What a sculk-covered cell is: mostly sculk, here and there a sensor or shrieker on top of it.
pub fn sculk_at(p: Vec3, open_above: bool) -> Material {
    if !open_above {
        return Material::Sculk;
    }
    let column = hash3(IVec3::new(p.x.floor() as i32, 0, p.z.floor() as i32), 0x5e75);
    if column < SHRIEKER_CHANCE {
        Material::SculkShrieker
    } else if column < SENSOR_CHANCE {
        Material::SculkSensor
    } else {
        Material::Sculk
    }
}
