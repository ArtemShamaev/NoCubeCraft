//! Growths of the Nether: huge fungi, basalt pillars, outcrops, and clusters of glowstone and
//! strands of wart hanging from the roof. They stand on a jittered grid like trees, and every
//! cell of the world asks the same plan, so the pieces match between levels of detail.

use std::{f32::consts::TAU, sync::Arc};

use bevy::math::{IVec2, Vec2, Vec3};

use super::{
    blocks::{Block, Material},
    generator::{hash2, hash3},
    nether::{LAVA_Y, NETHER_BOTTOM, NETHER_TOP, Nether, NetherBiome},
};

/// Metres between the growth grid's lines.
const GRID: f32 = 6.0;
/// How far a growth can reach sideways from its grid cell.
const MAX_REACH: f32 = 9.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// A stem topped by a cap of wart blocks, with shroomlight under it.
    Fungus { stem: Material, cap: Material, weeping: bool },
    /// A column of rock rising from the floor; `joined` ones reach the roof.
    Pillar { joined: bool },
    /// A cone rising from the floor.
    Spike(Material),
    /// A cluster of cones hanging from the roof.
    Hanging(Material),
    /// A thin strand hanging from the roof.
    Strand(Material),
}

#[derive(Clone, Copy, Debug)]
pub struct Feature {
    pub kind: Kind,
    /// Where it meets the rock: the floor under a growth, the roof over a hanging one.
    pub at: Vec3,
    /// Height of the stem or pillar, length of what hangs.
    pub length: f32,
    /// Cap radius, or radius at the foot.
    pub radius: f32,
    seed: u32,
}

struct Rng(u32);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 = hash2(IVec2::new(self.0 as i32, 0x2c1b_3c6du32 as i32));
        (self.0 & 0xffff) as f32 / 65536.0
    }

    fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.next()
    }
}

/// Whether `d` (horizontal offset) is inside a cone of radius `r` at depth `y` along its axis.
fn cone(d: Vec2, y: f32, r: f32, length: f32, power: f32) -> bool {
    y >= -0.6 && y <= length && d.length_squared() < (r * (1.0 - (y.max(0.0) / length)).powf(power)).powi(2)
}

impl Feature {
    /// The box the feature lies in.
    pub fn bounds(&self) -> (Vec3, Vec3) {
        let (reach, below, above) = match self.kind {
            Kind::Fungus { .. } => (self.radius * 1.2 + 0.6, 0.9, self.length + self.radius * 0.6 + 0.3),
            Kind::Pillar { .. } => (self.radius * 3.0 + 0.3, 0.9, self.length + 0.1),
            Kind::Spike(_) => (self.radius + 0.3, 0.9, self.length),
            Kind::Hanging(_) => (self.radius * 2.0 + 0.3, self.length + 0.1, 0.7),
            Kind::Strand(_) => (0.7, self.length + 0.1, 0.7),
        };
        (self.at - Vec3::new(reach, below, reach), self.at + Vec3::new(reach, above, reach))
    }

    /// What the growth puts at a point; `None` leaves the world as it is.
    pub fn block(&self, p: Vec3) -> Option<Block> {
        let d = p - self.at;
        let flat = Vec2::new(d.x, d.z);
        let phase = (self.seed & 0xff) as f32 / 40.0;
        let material = match self.kind {
            Kind::Fungus { stem, cap, weeping } => {
                let top = self.length;
                let r = self.radius * (1.0 + 0.12 * (flat.to_angle() * 3.0 + phase).sin());
                let up = d.y - top;
                let vertical = if up >= 0.0 { r * 0.5 } else { r * 0.3 };
                let e = flat.length_squared() / (r * r) + (up / vertical).powi(2);
                if e <= 1.0 {
                    if up < -0.1 * r && e > 0.5 && hash3(p.floor().as_ivec3(), self.seed) < 0.3 {
                        Material::Shroomlight
                    } else if d.x.abs() < 0.5 && d.z.abs() < 0.5 {
                        stem
                    } else {
                        cap
                    }
                } else if d.y >= -0.8 && d.y < top && d.x.abs() < 0.5 && d.z.abs() < 0.5 {
                    stem
                } else if weeping && up < -0.2 * r && up > -0.3 * r - 4.0 {
                    let strand = (0..4).any(|k| {
                        let a = phase + k as f32 * TAU / 4.0;
                        let hang = 1.5 + 2.5 * ((self.seed >> (k * 4)) & 0xf) as f32 / 15.0;
                        let o = Vec2::new(a.cos(), a.sin()) * r * 0.72;
                        (flat - o).abs().max_element() < 0.4 && up > -0.3 * r - hang
                    });
                    if !strand {
                        return None;
                    }
                    cap
                } else {
                    return None;
                }
            }
            Kind::Pillar { joined } => {
                let (y, h) = (d.y, self.length);
                if y < -0.8 || y > h {
                    return None;
                }
                let taper = if joined { 1.0 } else { 1.0 - 0.55 * (y / h).powi(2) };
                let r = self.radius
                    * (1.0 + 0.22 * (y * 1.1 + phase).sin())
                    * (1.0 + 1.3 * (-y.max(0.0)).exp())
                    * (1.0 + 0.1 * (flat.to_angle() * 3.0 + phase).sin())
                    * taper;
                if flat.length_squared() >= r * r {
                    return None;
                }
                if y < 1.0 && hash3(p.floor().as_ivec3(), self.seed) < 0.4 {
                    Material::Blackstone
                } else {
                    Material::Basalt
                }
            }
            Kind::Spike(material) => {
                if !cone(flat, d.y, self.radius, self.length, 1.0) {
                    return None;
                }
                material
            }
            Kind::Hanging(material) => {
                // Three cones, the middle one longest.
                let inside = (0..3).any(|k| {
                    let a = phase + k as f32 * TAU / 3.0;
                    let (o, scale) = if k == 0 {
                        (Vec2::ZERO, 1.0_f32)
                    } else {
                        (Vec2::new(a.cos(), a.sin()) * self.radius * 0.9, 0.55)
                    };
                    cone(flat - o, -d.y, self.radius * scale.max(0.6), self.length * scale, 0.8)
                });
                if !inside {
                    return None;
                }
                material
            }
            Kind::Strand(material) => {
                if flat.abs().max_element() >= 0.5 || -d.y > self.length || d.y > 0.5 {
                    return None;
                }
                material
            }
        };
        Some(Block::solid(material))
    }
}

impl Nether {
    /// Heights of the floors and the roofs along a column, from the bottom up.
    fn surfaces(&self, x: f32, z: f32) -> (Vec<f32>, Vec<f32>) {
        let (mut floors, mut roofs) = (Vec::new(), Vec::new());
        let solid = |y: f32| self.density(Vec3::new(x, y, z)) > 0.0;
        let mut y = NETHER_BOTTOM + 3.0;
        let mut was = solid(y);
        while y < NETHER_TOP - 3.0 {
            let next = y + 1.0;
            let now = solid(next);
            if now != was {
                // Find the edge between the two samples.
                let (mut lo, mut hi) = (y, next);
                for _ in 0..6 {
                    let mid = (lo + hi) * 0.5;
                    if solid(mid) == was { lo = mid } else { hi = mid }
                }
                if was { floors.push(lo) } else { roofs.push(lo) }
            }
            was = now;
            y = next;
        }
        (floors, roofs)
    }

    fn features_in(&self, id: IVec2) -> Vec<Feature> {
        let mut rng = Rng(hash2(id + IVec2::new(901, -477)));
        let (x, z) = ((id.x as f32 + rng.next()) * GRID, (id.y as f32 + rng.next()) * GRID);
        if self.in_fortress(Vec2::new(x, z)) || self.in_bastion(Vec2::new(x, z)) {
            return Vec::new();
        }
        let biome = self.biome(x, z);
        let (floors, roofs) = self.surfaces(x, z);
        let top = NETHER_TOP - 2.0;
        let mut out = Vec::new();
        let mut make = |kind, y: f32, length: f32, radius: f32| {
            out.push(Feature {
                kind,
                at: Vec3::new(x, y, z),
                length,
                radius,
                seed: hash2(id + IVec2::new(out.len() as i32, 7)),
            });
        };
        for &y in floors.iter().filter(|y| **y > LAVA_Y + 0.8) {
            let room = roofs.iter().copied().find(|r| *r > y).unwrap_or(top) - y;
            let roll = rng.next();
            match biome {
                NetherBiome::CrimsonForest | NetherBiome::WarpedForest if roll < 0.42 && room > 9.0 => {
                    let crimson = biome == NetherBiome::CrimsonForest;
                    let radius = rng.range(2.2, 3.6);
                    let length = rng.range(4.5, 10.0).min(room - radius * 0.6 - 2.0);
                    if length >= 3.5 {
                        let (stem, cap) = if crimson {
                            (Material::CrimsonStem, Material::WartBlock)
                        } else {
                            (Material::WarpedStem, Material::WarpedWartBlock)
                        };
                        make(Kind::Fungus { stem, cap, weeping: crimson }, y, length, radius);
                    }
                }
                NetherBiome::BasaltDeltas if roll < 0.45 => {
                    let joined = room < 40.0 && rng.next() < 0.45;
                    let length = if joined { room + 0.5 } else { rng.range(4.0, 16.0).min(room - 1.0) };
                    let radius = rng.range(0.7, 1.4);
                    make(Kind::Pillar { joined }, y, length, radius);
                }
                NetherBiome::BasaltDeltas if roll < 0.6 => {
                    let length = rng.range(2.0, 5.0);
                    make(Kind::Spike(Material::Basalt), y, length, rng.range(0.8, 1.4));
                }
                NetherBiome::SoulSandValley if roll < 0.16 => {
                    let length = rng.range(2.5, 6.0).min(room - 1.0);
                    make(Kind::Spike(Material::Blackstone), y, length, rng.range(0.9, 1.6));
                }
                NetherBiome::Wastes if roll < 0.14 => {
                    let length = rng.range(2.0, 4.5);
                    make(Kind::Spike(Material::Netherrack), y, length, rng.range(0.8, 1.5));
                }
                _ => {}
            }
        }
        for &y in roofs.iter().filter(|y| **y < top && **y > LAVA_Y + 6.0) {
            let below = floors.iter().copied().rev().find(|f| *f < y).map_or(y - NETHER_BOTTOM, |f| y - f);
            let roll = rng.next();
            let reach = (below - 1.0).max(0.0);
            let crimson = biome == NetherBiome::CrimsonForest;
            let (glow, shroom) = match biome {
                NetherBiome::CrimsonForest | NetherBiome::WarpedForest => (0.05, 0.15),
                NetherBiome::BasaltDeltas => (0.1, 0.0),
                _ => (0.26, 0.0),
            };
            if roll < glow && reach > 2.0 {
                make(Kind::Hanging(Material::Glowstone), y, rng.range(2.5, 6.5).min(reach), rng.range(0.9, 1.7));
            } else if roll < glow + shroom && reach > 2.0 {
                make(Kind::Hanging(Material::Shroomlight), y, rng.range(1.5, 3.0).min(reach), rng.range(0.7, 1.2));
            } else if matches!(biome, NetherBiome::CrimsonForest | NetherBiome::WarpedForest) && roll < 0.65 {
                let material = if crimson { Material::WartBlock } else { Material::WarpedWartBlock };
                make(Kind::Strand(material), y, rng.range(2.0, 9.0).min(reach), 0.5);
            } else if matches!(biome, NetherBiome::BasaltDeltas) && roll < 0.4 && reach > 3.0 {
                make(Kind::Hanging(Material::Basalt), y, rng.range(3.0, 8.0).min(reach), rng.range(0.7, 1.3));
            } else if roll < 0.4 && reach > 2.0 && biome != NetherBiome::BasaltDeltas {
                make(Kind::Hanging(Material::Netherrack), y, rng.range(2.0, 5.0).min(reach), rng.range(0.8, 1.5));
            }
        }
        out
    }

    /// Growths whose boxes touch the rectangle between `lo` and `hi`.
    pub fn features_near(&self, lo: Vec2, hi: Vec2) -> Vec<Feature> {
        let a = ((lo - MAX_REACH) / GRID).floor().as_ivec2();
        let b = ((hi + MAX_REACH) / GRID).floor().as_ivec2();
        let mut out = Vec::new();
        for z in a.y..=b.y {
            for x in a.x..=b.x {
                let id = IVec2::new(x, z);
                let cached = self.decor.lock().expect("decor cache").get(&id).cloned();
                let features = cached.unwrap_or_else(|| {
                    let made = Arc::new(self.features_in(id));
                    self.decor.lock().expect("decor cache").insert(id, made.clone());
                    made
                });
                out.extend(features.iter().copied());
            }
        }
        out
    }

    /// Plants the growths that reach into an n³ region of cells.
    pub(super) fn grow(&self, out: &mut [Block], min: Vec3, cell: f32, n: usize) {
        let max = min + Vec3::splat(cell * n as f32);
        if min.y > NETHER_TOP || max.y < NETHER_BOTTOM {
            return;
        }
        for feature in self.features_near(Vec2::new(min.x, min.z), Vec2::new(max.x, max.z)) {
            let (lo, hi) = feature.bounds();
            paint(out, min, cell, n, lo, hi, |p, block| {
                if block.material != Material::Bedrock
                    && let Some(grown) = feature.block(p)
                {
                    return Some(grown);
                }
                None
            });
        }
    }
}

/// Calls `f` with the centre and current block of every cell of the region inside a box, and
/// stores what it returns.
pub(super) fn paint(
    out: &mut [Block],
    min: Vec3,
    cell: f32,
    n: usize,
    lo: Vec3,
    hi: Vec3,
    mut f: impl FnMut(Vec3, Block) -> Option<Block>,
) {
    let first = ((lo - min) / cell).floor().as_ivec3().max(bevy::math::IVec3::ZERO);
    let last = ((hi - min) / cell).ceil().as_ivec3().min(bevy::math::IVec3::splat(n as i32));
    for z in first.z..last.z {
        for y in first.y..last.y {
            for x in first.x..last.x {
                let p = min + (Vec3::new(x as f32, y as f32, z as f32) + 0.5) * cell;
                let i = x as usize + n * (y as usize + n * z as usize);
                if let Some(block) = f(p, out[i]) {
                    out[i] = block;
                }
            }
        }
    }
}
