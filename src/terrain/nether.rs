//! The Nether: a sealed cavern world of netherrack over a sea of lava, reached through obsidian
//! portals. It lies high above the overworld, and every metre there is eight metres here.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use bevy::math::{IVec2, IVec3, Vec2, Vec3, Vec3Swizzles};
use noise::{Fbm, MultiFractal, NoiseFn, Perlin};

use super::{
    bastion::Bastion,
    blocks::{Block, Material, SIDES},
    decor::Feature,
    fortress::Fortress,
    generator::{corner_shape, hash2, hash3},
};

/// The bedrock floor of the Nether, in metres.
pub const NETHER_BOTTOM: f32 = 2304.0;
pub const NETHER_HEIGHT: f32 = 128.0;
pub const NETHER_TOP: f32 = NETHER_BOTTOM + NETHER_HEIGHT;
/// Every open space below this is lava.
pub const LAVA_Y: f32 = NETHER_BOTTOM + 31.0;
/// A metre walked in the Nether is this many in the overworld.
pub const NETHER_SCALE: f32 = 8.0;

/// Whether a height range reaches into the Nether.
pub fn contains(lo: f32, hi: f32) -> bool {
    hi > NETHER_BOTTOM && lo < NETHER_TOP
}

/// Whether a point is in the Nether rather than the overworld.
pub fn is_nether(p: Vec3) -> bool {
    p.y > NETHER_BOTTOM - 100.0 && !super::end::is_end(p)
}

/// The Nether's regions, each with its own floor, growths, haze and creatures.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum NetherBiome {
    Wastes,
    SoulSandValley,
    CrimsonForest,
    WarpedForest,
    BasaltDeltas,
}

/// Where each biome sits in the plane of the two climate noises, and how far it reaches.
const BIOME_CENTERS: [(NetherBiome, [f64; 2], f64); 5] = [
    (NetherBiome::Wastes, [0.0, 0.0], 1.35),
    (NetherBiome::CrimsonForest, [0.55, 0.5], 1.0),
    (NetherBiome::WarpedForest, [0.55, -0.5], 1.0),
    (NetherBiome::SoulSandValley, [-0.55, 0.5], 1.0),
    (NetherBiome::BasaltDeltas, [-0.55, -0.5], 1.0),
];
/// Metres per wavelength of the climate noises: biomes are a couple of hundred metres across.
const BIOME_SCALE: f64 = 150.0;
/// Gold of the Nether fills this share of the rock's cubic metres.
const GOLD_CHANCE: f32 = 0.012;
/// Ancient debris: half-metre cubes in the bottom quarter, fully buried.
const DEBRIS_CHANCE: f32 = 0.006;
const DEBRIS_MAX_UP: f32 = NETHER_HEIGHT / 4.0;
/// Growths and fortresses are left out of regions made of cells coarser than this: they lie
/// beyond the haze.
const DECOR_MAX_CELL: f32 = 1.0;

pub struct Nether {
    caves: Fbm<Perlin>,
    patches: Perlin,
    blotches: Perlin,
    quartz: Perlin,
    climate: [Perlin; 2],
    edge: Perlin,
    pub(super) fortresses: Mutex<HashMap<IVec2, Option<Arc<Fortress>>>>,
    pub(super) bastions: Mutex<HashMap<IVec2, Option<Arc<Bastion>>>>,
    pub(super) decor: Mutex<HashMap<IVec2, Arc<Vec<Feature>>>>,
}

impl Nether {
    pub fn new(seed: u32) -> Self {
        Self {
            caves: Fbm::new(seed.wrapping_add(30)).set_octaves(4),
            patches: Perlin::new(seed.wrapping_add(31)),
            blotches: Perlin::new(seed.wrapping_add(32)),
            quartz: Perlin::new(seed.wrapping_add(33)),
            climate: [Perlin::new(seed.wrapping_add(34)), Perlin::new(seed.wrapping_add(35))],
            edge: Perlin::new(seed.wrapping_add(36)),
            fortresses: Mutex::default(),
            bastions: Mutex::default(),
            decor: Mutex::default(),
        }
    }

    /// The biome of a column: the closest of five points in the plane of two slow noises, with
    /// ragged borders.
    pub fn biome(&self, x: f32, z: f32) -> NetherBiome {
        let (x, z) = (x as f64, z as f64);
        let at = [x / BIOME_SCALE, z / BIOME_SCALE];
        let ragged = [x / 11.0, z / 11.0];
        let u = self.climate[0].get(at) * 1.7 + self.edge.get(ragged) * 0.1;
        let v = self.climate[1].get(at) * 1.7 + self.edge.get([ragged[1] + 40.0, ragged[0]]) * 0.1;
        let far = |c: &(NetherBiome, [f64; 2], f64)| ((u - c.1[0]).powi(2) + (v - c.1[1]).powi(2)).sqrt() / c.2;
        BIOME_CENTERS.iter().min_by(|a, b| far(a).total_cmp(&far(b))).map_or(NetherBiome::Wastes, |c| c.0)
    }

    /// Positive inside rock: open caverns in the middle, solid towards the floor and the roof.
    pub fn density(&self, p: Vec3) -> f32 {
        let up = p.y - NETHER_BOTTOM;
        let n = self.caves.get([p.x as f64 / 56.0, up as f64 / 30.0, p.z as f64 / 56.0]) as f32;
        let floor = ((26.0 - up) / 14.0).max(0.0);
        let roof = ((up - 96.0) / 22.0).max(0.0);
        n + 1.5 * (floor * floor + roof * roof) - 0.12
    }

    /// Whether lava shows at this column: open space just under the lava's surface.
    pub fn lava_at(&self, x: f32, z: f32) -> bool {
        self.density(Vec3::new(x, LAVA_Y - 0.3, z)) <= 0.0
    }

    /// Somewhere near `near` to stand, on solid ground with headroom, above the lava.
    pub fn landing(&self, near: Vec2) -> Option<Vec3> {
        let mut p = IVec2::ZERO;
        let mut step = IVec2::X;
        for i in 0..1200 {
            let xz = near + p.as_vec2() * 2.0;
            let mut y = LAVA_Y + 1.0;
            while y < NETHER_TOP - 12.0 {
                let at = Vec3::new(xz.x, y, xz.y);
                let ground = self.density(at - Vec3::Y * 0.5) > 0.0;
                if ground && (0..8).all(|k| self.density(at + Vec3::Y * (0.25 + k as f32 * 0.5)) <= 0.0) {
                    return Some(at);
                }
                y += 0.5;
            }
            p += step;
            if i % 2 == 1 {
                step = step.perp();
            }
        }
        None
    }

    /// What a cell of the rock is made of, by biome and by how it faces the open.
    fn rock(&self, biome: NetherBiome, c: Vec3, up: f32, lattice: &Lattice, soul: f32, blotch: f32) -> Material {
        let floor = lattice.at(c + Vec3::Y * 0.6) <= 0.0;
        let roof = lattice.at(c - Vec3::Y * 0.6) <= 0.0;
        let shallow = floor || lattice.at(c + Vec3::Y * 1.1) <= 0.0;
        let rock = Material::Netherrack;
        let material = match biome {
            NetherBiome::Wastes if floor && soul > 0.3 && up < 60.0 => Material::SoulSand,
            NetherBiome::Wastes if floor && (28.0..36.0).contains(&up) && soul < -0.45 => Material::Gravel,
            NetherBiome::SoulSandValley if shallow && blotch > 0.45 => Material::Blackstone,
            NetherBiome::SoulSandValley if floor && soul < -0.4 => Material::Gravel,
            NetherBiome::SoulSandValley if shallow => Material::SoulSand,
            NetherBiome::CrimsonForest if floor => Material::CrimsonNylium,
            NetherBiome::WarpedForest if floor => Material::WarpedNylium,
            NetherBiome::BasaltDeltas if floor && blotch < -0.5 => Material::Magma,
            NetherBiome::BasaltDeltas if shallow && blotch > 0.15 => Material::Basalt,
            NetherBiome::BasaltDeltas if shallow || (roof && blotch > 0.3) => Material::Blackstone,
            _ => rock,
        };
        // Quartz shows in veins where the rock meets the open.
        if material == rock && lattice.at(c) < 0.35 && self.quartz.get((c / 1.7).as_dvec3().to_array()) > 0.62 {
            return Material::QuartzOre;
        }
        if material == rock && hash3(c.floor().as_ivec3(), 0x9013) < GOLD_CHANCE {
            return Material::NetherGoldOre;
        }
        if up < DEBRIS_MAX_UP && hash3((c * 2.0).floor().as_ivec3(), 0xde61) < DEBRIS_CHANCE && buried(lattice, c) {
            return Material::AncientDebris;
        }
        material
    }

    /// Blocks for an n³ cube of cells starting at `min`, like `Generator::sample`.
    pub fn sample(&self, min: Vec3, cell: f32, n: usize) -> Vec<Block> {
        let lattice = Lattice::new(self, min, cell, n);
        let mut out = vec![Block::AIR; n * n * n];
        for z in 0..n {
            for x in 0..n {
                let column = Vec2::new(min.x + (x as f32 + 0.5) * cell, min.z + (z as f32 + 0.5) * cell);
                // Ragged bedrock, a metre or two thick.
                let rough = (hash2((column * 4.0).floor().as_ivec2()) % 1000) as f32 / 1000.0;
                let soul = self.patches.get([column.x as f64 / 18.0, column.y as f64 / 18.0]) as f32;
                let blotch = self.blotches.get([column.x as f64 / 9.0, column.y as f64 / 9.0]) as f32;
                let biome = self.biome(column.x, column.y);
                for y in 0..n {
                    let y0 = min.y + y as f32 * cell;
                    let c = Vec3::new(column.x, y0 + cell * 0.5, column.y);
                    let up = c.y - NETHER_BOTTOM;
                    let i = x + n * (y + n * z);
                    if !(0.0..NETHER_HEIGHT).contains(&up) {
                        continue;
                    }
                    if up < 1.0 + rough || up > NETHER_HEIGHT - 1.0 - rough {
                        out[i] = Block::solid(Material::Bedrock);
                        continue;
                    }
                    if lattice.at(c) <= 0.0 {
                        continue;
                    }
                    let open_above = lattice.at(c + Vec3::Y * cell) <= 0.0;
                    let material = self.rock(biome, c, up, &lattice, soul, blotch);
                    let shape = if open_above {
                        // Floors follow the rock's surface with ramps and corners, as on the overworld.
                        let corners = [(1.0, 1.0), (0.0, 1.0), (0.0, 0.0), (1.0, 0.0)].map(|(dx, dz)| {
                            let p = Vec3::new(min.x + (x as f32 + dx) * cell, c.y, min.z + (z as f32 + dz) * cell);
                            lattice.at(p) > 0.0
                        });
                        match corner_shape(corners) {
                            Some(shape) => shape,
                            None => continue,
                        }
                    } else {
                        super::blocks::Shape::CUBE
                    };
                    out[i] = Block::new(material, shape);
                }
            }
        }
        if cell <= DECOR_MAX_CELL {
            self.grow(&mut out, min, cell, n);
            self.build_fortresses(&mut out, min, cell, n);
            self.build_bastions(&mut out, min, cell, n);
        }
        out
    }
}

/// Density on a grid four cells apart, aligned to the world, interpolated in between: one
/// noise evaluation per 64 cells, and the same values whatever region is asked for.
struct Lattice {
    origin: IVec3,
    size: IVec3,
    step: f32,
    values: Vec<f32>,
}

impl Lattice {
    fn new(nether: &Nether, min: Vec3, cell: f32, n: usize) -> Self {
        let step = cell * 4.0;
        let extent = cell * n as f32;
        let origin = ((min - step) / step).floor().as_ivec3();
        let last = ((min + extent + step) / step).floor().as_ivec3() + 1;
        let size = last - origin + 1;
        let mut values = Vec::with_capacity(size.element_product() as usize);
        for z in 0..size.z {
            for y in 0..size.y {
                for x in 0..size.x {
                    values.push(nether.density((origin + IVec3::new(x, y, z)).as_vec3() * step));
                }
            }
        }
        Self { origin, size, step, values }
    }

    fn at(&self, p: Vec3) -> f32 {
        let g = p / self.step - self.origin.as_vec3();
        let base = g.floor().as_ivec3().clamp(IVec3::ZERO, self.size - 2);
        let t = (g - base.as_vec3()).clamp(Vec3::ZERO, Vec3::ONE);
        let get = |o: IVec3| {
            let q = base + o;
            self.values[(q.x + self.size.x * (q.y + self.size.y * q.z)) as usize]
        };
        let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
        let x00 = lerp(get(IVec3::new(0, 0, 0)), get(IVec3::new(1, 0, 0)), t.x);
        let x10 = lerp(get(IVec3::new(0, 1, 0)), get(IVec3::new(1, 1, 0)), t.x);
        let x01 = lerp(get(IVec3::new(0, 0, 1)), get(IVec3::new(1, 0, 1)), t.x);
        let x11 = lerp(get(IVec3::new(0, 1, 1)), get(IVec3::new(1, 1, 1)), t.x);
        lerp(lerp(x00, x10, t.y), lerp(x01, x11, t.y), t.z)
    }
}

/// Whether solid rock lies a metre around `c` on every side.
fn buried(lattice: &Lattice, c: Vec3) -> bool {
    SIDES.iter().all(|s| lattice.at(c + s.as_vec3()) > 0.0)
}

/// Where a portal at `p` leads: the Nether shrinks distances, the overworld stretches them.
pub fn linked(p: Vec3) -> Vec2 {
    if is_nether(p) { p.xz() * NETHER_SCALE } else { p.xz() / NETHER_SCALE }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nether_has_caverns_bedrock_and_glowstone() {
        let nether = Nether::new(7);
        let min = Vec3::new(-8.0, NETHER_BOTTOM, -8.0);
        let blocks = nether.sample(min, 0.25, 64);
        assert!(blocks.iter().any(|b| b.material == Material::Bedrock));
        assert!(blocks.iter().any(|b| b.material == Material::Netherrack));
        let open = (0..2000).filter(|i| {
            let p = Vec3::new(*i as f32 * 3.7, NETHER_BOTTOM + 64.0, *i as f32 * -2.3);
            nether.density(p) <= 0.0
        });
        assert!(open.count() > 400, "the middle of the Nether should be mostly open");
        let glow = (-6..6)
            .flat_map(|x| (-6..6).map(move |z| Vec3::new(x as f32 * 64.0, NETHER_BOTTOM + 64.0, z as f32 * 64.0)))
            .any(|m| nether.sample(m, 1.0, 64).iter().any(|b| b.material == Material::Glowstone));
        assert!(glow, "no glowstone anywhere");
    }

    #[test]
    fn gold_and_buried_debris_lie_in_the_rock() {
        let nether = Nether::new(1337);
        let (mut gold, mut debris) = (0, 0);
        let n = 64;
        for x in 0..4 {
            for z in 0..4 {
                let min = Vec3::new(x as f32 * 16.0, NETHER_BOTTOM + 2.0, z as f32 * 16.0);
                let blocks = nether.sample(min, 0.25, n);
                gold += blocks.iter().filter(|b| b.material == Material::NetherGoldOre).count();
                for (i, _) in blocks.iter().enumerate().filter(|(_, b)| b.material == Material::AncientDebris) {
                    debris += 1;
                    let (cx, cy, cz) = ((i % n) as i32, (i / n % n) as i32, (i / (n * n)) as i32);
                    assert!(min.y + cy as f32 * 0.25 < NETHER_BOTTOM + NETHER_HEIGHT / 4.0);
                    // Never beside the air.
                    for (dx, dy, dz) in [(1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1)] {
                        let at = IVec3::new(cx + dx, cy + dy, cz + dz);
                        if at.cmpge(IVec3::ZERO).all() && at.cmplt(IVec3::splat(n as i32)).all() {
                            let j = (at.x + n as i32 * (at.y + n as i32 * at.z)) as usize;
                            assert!(!blocks[j].is_air(), "exposed debris at {min} cell {cx} {cy} {cz}");
                        }
                    }
                }
            }
        }
        assert!(gold > 0, "no Nether gold");
        assert!(debris > 0, "no ancient debris");
    }

    #[test]
    fn every_biome_appears_and_the_choice_is_stable() {
        let nether = Nether::new(1337);
        let mut counts: HashMap<NetherBiome, u32> = HashMap::new();
        for x in -60..60 {
            for z in -60..60 {
                let (x, z) = (x as f32 * 25.0, z as f32 * 25.0);
                let biome = nether.biome(x, z);
                assert_eq!(biome, Nether::new(1337).biome(x, z));
                *counts.entry(biome).or_default() += 1;
            }
        }
        for (biome, ..) in BIOME_CENTERS {
            assert!(counts.get(&biome).copied().unwrap_or(0) > 400, "{biome:?} is too rare: {counts:?}");
        }
    }

    #[test]
    fn a_cell_alone_matches_its_region() {
        let nether = Nether::new(3);
        let min = Vec3::new(5.0, NETHER_BOTTOM + 40.0, -3.0);
        let region = nether.sample(min, 0.25, 16);
        for (i, expected) in region.iter().enumerate().step_by(29) {
            let cell = IVec3::new((i % 16) as i32, (i / 16 % 16) as i32, (i / 256) as i32);
            let one = nether.sample(min + cell.as_vec3() * 0.25, 0.25, 1);
            assert_eq!(one[0], *expected, "cell {cell}");
        }
    }

    #[test]
    fn there_is_somewhere_to_land() {
        for seed in [1, 2, 3] {
            let nether = Nether::new(seed);
            let at = nether.landing(Vec2::new(100.0, -40.0)).expect("a landing");
            assert!(at.y > LAVA_Y && nether.density(at - Vec3::Y * 0.5) > 0.0);
        }
    }
}
