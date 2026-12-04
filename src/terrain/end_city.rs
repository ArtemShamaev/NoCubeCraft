//! End cities: a tall purpur tower with a spiral stair and a lookout, two small towers and a
//! ship floating beside the big tower, joined to it by a bridge. Chests wait in the towers and
//! in the ship's cabin, where the elytra is.

use std::f32::consts::FRAC_PI_2;

use bevy::math::{Vec2, Vec3};

use super::{
    blocks::{Block, Material},
    end::{End, Island, paint},
};

/// Height of the big tower's lookout floor, and so of the bridge and the ship's deck.
const DECK: i32 = 24;
/// Small towers' centres in the city's own frame.
const SMALL: [(i32, i32); 2] = [(-15, -5), (-12, 13)];
const SHIP_X: i32 = 16;
/// How far from the centre anything of a city reaches.
const REACH: f32 = 40.0;

/// A chest to be put in the city, standing on the floor at `at`.
#[derive(Clone, Copy, Debug)]
pub struct ChestSpot {
    pub at: Vec3,
    pub yaw: f32,
    /// The one with the elytra.
    pub elytra: bool,
}

#[derive(Clone, Debug)]
pub struct City {
    pub id: u32,
    pub center: Vec2,
    /// Height of the island's top, where the towers stand.
    pub base: f32,
    quarter: u8,
    pub chests: Vec<ChestSpot>,
}

/// A vector turned by `q` quarter turns.
fn turn(v: Vec2, q: u8) -> Vec2 {
    match q % 4 {
        0 => v,
        1 => Vec2::new(-v.y, v.x),
        2 => -v,
        _ => Vec2::new(v.y, -v.x),
    }
}

impl City {
    pub fn new(island: Island) -> Self {
        let quarter = (island.id >> 5) as u8 % 4;
        let mut city = Self { id: island.id ^ 0xc17f, center: island.center.floor(), base: island.surface, quarter, chests: Vec::new() };
        let chest = |city: &Self, x: i32, y: i32, z: i32, elytra: bool| {
            let xz = city.center + turn(Vec2::new(x as f32 + 0.5, z as f32 + 0.5), city.quarter);
            ChestSpot { at: Vec3::new(xz.x, city.base + y as f32, xz.y), yaw: -(city.quarter as f32) * FRAC_PI_2, elytra }
        };
        let mut chests = vec![chest(&city, 0, DECK, 0, false)];
        chests.extend(SMALL.iter().map(|&(x, z)| chest(&city, x, 0, z, false)));
        chests.push(chest(&city, SHIP_X, DECK, -7, true));
        chests.push(chest(&city, SHIP_X - 1, DECK, -8, false));
        city.chests = chests;
        city
    }

    /// Where to arrive: on the ground beside the big tower.
    pub fn landing(&self) -> Vec3 {
        let xz = self.center + turn(Vec2::new(0.5, -12.5), self.quarter);
        Vec3::new(xz.x, self.base, xz.y)
    }

    /// World point to the city's own frame, in metres.
    fn local(&self, p: Vec3) -> Vec3 {
        let xz = turn(Vec2::new(p.x, p.z) - self.center, (4 - self.quarter) % 4);
        Vec3::new(xz.x, p.y - self.base, xz.y)
    }

    /// What the city puts at a world point: `None` leaves the world as it is.
    fn block(&self, p: Vec3) -> Option<Block> {
        let l = self.local(p);
        let cell = (l.x.floor() as i32, l.y.floor() as i32, l.z.floor() as i32);
        self.solid(l, cell).map(Block::solid)
    }

    fn solid(&self, l: Vec3, (x, y, z): (i32, i32, i32)) -> Option<Material> {
        if y < 0 {
            return None;
        }
        let band = if y % 4 == 3 { Material::EndStoneBricks } else { Material::Purpur };
        self.main_tower(l, x, y, z, band)
            .or_else(|| SMALL.iter().find_map(|&(tx, tz)| small_tower(x - tx, y, z - tz, band)))
            .or_else(|| bridge(x, y, z))
            .or_else(|| ship(x - SHIP_X, y, z, band))
    }

    fn main_tower(&self, l: Vec3, x: i32, y: i32, z: i32, band: Material) -> Option<Material> {
        let edge = x.abs().max(z.abs());
        if edge > 4 || y > DECK + 7 {
            return None;
        }
        // The spiral: twenty-four steps round the inside, half a metre each, twice.
        if edge == 3
            && let Some(i) = ring_index(x, z)
        {
            let top = |k: i32| (12 * k) as f32 + 0.5 * (i + 1) as f32;
            let at = l.y;
            if at < top(0) || (at >= top(1) - 0.5 && at < top(1)) {
                return Some(Material::EndStoneBricks);
            }
        }
        if y == DECK - 1 && edge <= 2 {
            return Some(Material::Purpur);
        }
        if y == DECK + 4 && edge <= 4 {
            return Some(Material::Purpur);
        }
        if edge < 4 {
            return None;
        }
        // Spires on the corners.
        if y > DECK + 4 {
            return (x.abs() == 4 && z.abs() == 4 && y < DECK + 8).then_some(Material::Purpur);
        }
        let along = if x.abs() == 4 { z } else { x };
        let door = z == -4 && x == 0 && y < 3;
        let slit = y % 8 >= 4 && y % 8 < 6 && along == 0 && y < DECK - 1;
        let lookout = (DECK + 1..DECK + 3).contains(&y) && along.abs() <= 2;
        let bridge_door = x == 4 && (0..2).contains(&z) && (DECK..DECK + 3).contains(&y);
        if door || slit || lookout || bridge_door {
            return None;
        }
        Some(band)
    }
}

/// Position of a ring cell of the stair, 0..24, starting beside the door.
fn ring_index(x: i32, z: i32) -> Option<i32> {
    let i = if z == -3 {
        x + 3
    } else if x == 3 {
        7 + z + 2
    } else if z == 3 {
        13 + 2 - x
    } else if x == -3 {
        19 + 2 - z
    } else {
        return None;
    };
    // Rotate so that step 0 is the cell just inside the door, at x = 0.
    Some((i - 3).rem_euclid(24))
}

/// A seven-metre tower with a room, a roof stepping in to a point and a door facing the big tower.
fn small_tower(x: i32, y: i32, z: i32, band: Material) -> Option<Material> {
    let edge = x.abs().max(z.abs());
    match y {
        ..6 if edge == 3 => {
            let door = x == 3 && z == 0 && y < 3;
            let slit = y == 3 && (x == 0 || z == 0);
            (!door && !slit).then_some(band)
        }
        6 if edge <= 3 => Some(Material::Purpur),
        7 if edge <= 2 => Some(Material::Purpur),
        8 if edge <= 1 => Some(Material::Purpur),
        9..=10 if edge == 0 => Some(Material::Purpur),
        _ => None,
    }
}

/// A two-metre bridge from the lookout's door to the ship, with a low rail.
fn bridge(x: i32, y: i32, z: i32) -> Option<Material> {
    if !(3..SHIP_X - 4).contains(&x) {
        return None;
    }
    match (y, z) {
        (23, 0..=1) => Some(Material::Purpur),
        (24, -1 | 2) if x > 4 => Some(Material::EndStoneBricks),
        (23, -1 | 2) if x > 4 => Some(Material::Purpur),
        _ => None,
    }
}

/// The ship: `x` across it, `z` along it from the stern at -9 to the bow at 9, `y` up from the sea level.
fn ship(v: i32, y: i32, u: i32, band: Material) -> Option<Material> {
    if !(-9..=9).contains(&u) || v.abs() > 4 {
        return None;
    }
    let w = y - DECK;
    let beam = if u <= 2 { 4 } else { ((4.0 * (10 - u) as f32 / 8.0).round() as i32).max(1) };
    let hull = match w {
        -1 | -2 => beam,
        -3 => beam - 1,
        -4 => beam - 2,
        _ => -1,
    };
    if w < 0 {
        return (v.abs() <= hull).then_some(if w == -1 { Material::Purpur } else { Material::EndStoneBricks });
    }
    // The cabin at the stern.
    let in_cabin = u <= -4 && v.abs() <= 3;
    if in_cabin && w <= 4 {
        let wall = v.abs() == 3 || u == -9 || u == -4;
        let door = u == -4 && (0..2).contains(&v) && w < 2;
        let window = w == 2 && v.abs() == 3 && (-7..=-6).contains(&u);
        return ((wall && !door && !window) || w == 4).then_some(band);
    }
    // Rails round the deck, open where the bridge arrives; a mast with a yard.
    let rail = w < 2 && (v.abs() == beam || u == -9) && !(v == -4 && (0..2).contains(&u));
    if rail {
        return Some(Material::Purpur);
    }
    if u == 3 && v == 0 && w < 10 || u == 3 && w == 8 && v.abs() <= 3 {
        return Some(Material::EndStoneBricks);
    }
    None
}

/// Builds whatever cities reach into an n³ region of cells.
pub(super) fn paint_cities(end: &End, out: &mut [Block], min: Vec3, cell: f32, n: usize) {
    let max = min + Vec3::splat(cell * n as f32);
    let (lo, hi) = (Vec2::new(min.x, min.z), Vec2::new(max.x, max.z));
    let reach = REACH + (hi - lo).length() / 2.0;
    for city in end.cities_near((lo + hi) / 2.0, reach) {
        if city.base + 40.0 < min.y || city.base - 1.0 > max.y {
            continue;
        }
        let r = Vec3::new(REACH, 0.0, REACH);
        let c = Vec3::new(city.center.x, 0.0, city.center.y);
        paint(out, min, cell, n, (c - r).with_y(city.base - 1.0), (c + r).with_y(city.base + 40.0), |p| city.block(p));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_city_has_towers_a_ship_and_chests() {
        let end = End::new(1337);
        let city = end.first_city().expect("a city");
        assert_eq!(city.chests.iter().filter(|c| c.elytra).count(), 1);
        assert_eq!(city.chests.len(), 5);
        let mut found = std::collections::HashSet::new();
        for (dx, dz, dy) in [(-1, -1, 0), (0, -1, 0), (0, 0, 0), (0, 0, 1), (1, 0, 0), (1, 0, 1), (-1, 0, 0), (0, 1, 0)] {
            let at = Vec3::new(city.center.x - 12.0 + dx as f32 * 24.0, city.base - 1.0 + dy as f32 * 24.0, city.center.y - 12.0 + dz as f32 * 24.0);
            found.extend(end.sample(at, 0.5, 48).iter().map(|b| b.material));
        }
        assert!(found.contains(&Material::Purpur) && found.contains(&Material::EndStoneBricks), "{found:?}");
        // Chests stand on a floor, with air above.
        for chest in &city.chests {
            let below = city.block(chest.at - Vec3::Y * 0.1);
            let above = city.block(chest.at + Vec3::Y * 0.6);
            assert!(below.is_some() || chest.at.y == city.base, "no floor under {chest:?}");
            assert!(above.is_none(), "no room over {chest:?}");
        }
    }

    #[test]
    fn the_stair_climbs_without_gaps() {
        // Each step is a half metre above the one before, all the way to the lookout.
        let mut cells = [(0, 0); 24];
        for x in -3..=3 {
            for z in -3..=3 {
                if let Some(i) = ring_index(x, z) {
                    cells[i as usize] = (x, z);
                }
            }
        }
        for i in 0..24 {
            let (a, b) = (cells[i], cells[(i + 1) % 24]);
            assert_eq!((a.0 - b.0).abs() + (a.1 - b.1).abs(), 1, "step {i}: {a:?} -> {b:?}");
        }
        assert_eq!(cells[0], (0, -3));
    }
}
