//! The End: islands of pale stone floating in a void. The main island, around the origin, has ten
//! obsidian pillars, a bedrock exit fountain, an arrival platform and a gateway plinth; farther
//! than a kilometre out lie smaller islands, some of them with End cities (see `end_city`).

use bevy::math::{IVec2, IVec3, Vec2, Vec3};
use noise::{NoiseFn, Perlin};

use super::{
    blocks::{Block, Material},
    end_city::City,
    generator::{corner_shape, hash2},
};

/// The bottom of the End's band of the world, in metres (root chunk row 11).
pub const END_BOTTOM: f32 = 2816.0;
pub const END_TOP: f32 = 3072.0;
/// Top of the main island.
pub const SURFACE: f32 = END_BOTTOM + 64.0;
pub const ISLAND_RADIUS: f32 = 46.0;
/// Outer islands lie on a grid of cells this wide, none closer than [`OUTER_MIN`] to the origin.
pub const OUTER_CELL: f32 = 256.0;
const OUTER_MIN: f32 = 1000.0;
/// Falling below this is falling into the void.
pub const VOID_Y: f32 = END_BOTTOM + 20.0;

/// Where players arrive from the overworld: on the obsidian platform.
pub const ARRIVAL: Vec3 = Vec3::new(36.5, SURFACE, 0.5);
/// The middle of the exit fountain's opening (3 m square) at the height of its sheet.
pub const EXIT_PORTAL: Vec3 = Vec3::new(0.5, SURFACE + 0.75, 0.5);
/// Where the dragon egg rests: on top of the fountain's column.
pub const EGG_AT: Vec3 = Vec3::new(0.5, SURFACE + 4.3, 0.5);
/// The sheet of the gateway plinth.
pub const GATEWAY_PORTAL: Vec3 = Vec3::new(0.5, SURFACE + 0.75, -21.5);
/// Where the dragon perches.
pub const PERCH: Vec3 = Vec3::new(0.5, SURFACE + 4.2, 0.5);

const PILLAR_HEIGHTS: [f32; 10] = [30.0, 44.0, 24.0, 38.0, 18.0, 40.0, 28.0, 34.0, 21.0, 42.0];
const PILLAR_RING: f32 = 32.0;

/// Whether a height range reaches into the End.
pub fn contains(lo: f32, hi: f32) -> bool {
    hi > END_BOTTOM && lo < END_TOP
}

/// Whether a point is in the End rather than the overworld or the Nether.
pub fn is_end(p: Vec3) -> bool {
    p.y > END_BOTTOM - 100.0
}

/// An obsidian pillar topped by a crystal.
#[derive(Clone, Copy, Debug)]
pub struct Pillar {
    pub x: f32,
    pub z: f32,
    pub radius: f32,
    /// Height of its top.
    pub top: f32,
}

impl Pillar {
    /// Where the crystal stands.
    pub fn crystal(&self) -> Vec3 {
        Vec3::new(self.x, self.top, self.z)
    }
}

pub fn pillars() -> [Pillar; 10] {
    std::array::from_fn(|i| {
        let angle = i as f32 * std::f32::consts::TAU / 10.0;
        let h = PILLAR_HEIGHTS[i];
        Pillar {
            x: (angle.cos() * PILLAR_RING).round() + 0.5,
            z: (angle.sin() * PILLAR_RING).round() + 0.5,
            radius: 1.5 + (h - 18.0) / 26.0 * 2.0,
            top: SURFACE + h,
        }
    })
}

/// A floating island.
#[derive(Clone, Copy, Debug)]
pub struct Island {
    pub center: Vec2,
    pub radius: f32,
    /// Height of its flat top, a whole number of metres.
    pub surface: f32,
    pub city: bool,
    pub id: u32,
}

const MAIN: Island = Island { center: Vec2::ZERO, radius: ISLAND_RADIUS, surface: SURFACE, city: false, id: 0 };

/// The island of an outer cell, if it has one.
fn outer_island(cell: IVec2) -> Option<Island> {
    let h = hash2(cell + IVec2::new(4_001, -977));
    if h % 100 >= 55 {
        return None;
    }
    let radius = 18.0 + ((h >> 8) % 1000) as f32 / 1000.0 * 40.0;
    let room = OUTER_CELL / 2.0 - radius - 4.0;
    let jitter = |bits: u32| ((bits % 1000) as f32 / 500.0 - 1.0) * room;
    let center = cell.as_vec2() * OUTER_CELL + OUTER_CELL / 2.0 + Vec2::new(jitter(h >> 12), jitter(h >> 20));
    if center.length() < OUTER_MIN {
        return None;
    }
    let surface = SURFACE + (((h >> 4) % 41) as f32 - 20.0);
    Some(Island { center, radius, surface, city: radius >= 34.0 && (h >> 3) % 10 < 7, id: h })
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Whether anything of the End may lie in a box; empty void needs no sampling.
pub fn occupied(lo: Vec3, hi: Vec3) -> bool {
    if hi.y < END_BOTTOM + 5.0 || lo.y > SURFACE + 80.0 {
        return false;
    }
    let (lo2, hi2) = (Vec2::new(lo.x, lo.z), Vec2::new(hi.x, hi.z));
    let near = |c: Vec2, r: f32| c.clamp(lo2, hi2).distance(c) < r;
    if near(Vec2::ZERO, ISLAND_RADIUS * 1.2 + 4.0) {
        return true;
    }
    let a = ((lo2 - 1.0) / OUTER_CELL).floor().as_ivec2();
    let b = ((hi2 + 1.0) / OUTER_CELL).floor().as_ivec2();
    (a.y..=b.y).any(|z| (a.x..=b.x).any(|x| outer_island(IVec2::new(x, z)).is_some_and(|i| near(i.center, i.radius * 1.2))))
}

pub struct End {
    shape: Perlin,
    ripple: Perlin,
}

impl End {
    pub fn new(seed: u32) -> Self {
        Self { shape: Perlin::new(seed.wrapping_add(40)), ripple: Perlin::new(seed.wrapping_add(41)) }
    }

    /// The island under a column, if any.
    fn island_at(&self, x: f32, z: f32) -> Option<Island> {
        let p = Vec2::new(x, z);
        if p.length() < ISLAND_RADIUS * 1.2 {
            return Some(MAIN);
        }
        outer_island((p / OUTER_CELL).floor().as_ivec2()).filter(|i| i.center.distance(p) < i.radius * 1.2)
    }

    /// Top and bottom of the ground in a column, if there is any.
    pub fn column(&self, x: f32, z: f32) -> Option<(f32, f32)> {
        let island = self.island_at(x, z)?;
        let n = self.shape.get([x as f64 / 22.0, z as f64 / 22.0]) as f32;
        let d = Vec2::new(x, z).distance(island.center) / (island.radius * (1.0 + 0.15 * n));
        if d >= 1.0 {
            return None;
        }
        let flat = if island.city { 0.75 } else { 0.5 };
        let ripple = self.ripple.get([x as f64 / 9.0, z as f64 / 9.0]) as f32 * 1.4 * smoothstep(flat, 1.0, d);
        let top = island.surface + ripple - 2.5 * smoothstep(0.8, 1.0, d);
        let scale = (island.radius / ISLAND_RADIUS).max(0.45);
        let thick = 32.0 * scale * (1.0 - d * d).powf(0.6) + 2.0 * (1.0 - d);
        Some((top, top - thick))
    }

    /// The first island with a city, nearest the origin, and where to arrive on it.
    pub fn first_city(&self) -> Option<City> {
        let mut best: Option<Island> = None;
        for z in -14..14 {
            for x in -14..14 {
                if let Some(i) = outer_island(IVec2::new(x, z)).filter(|i| i.city)
                    && best.is_none_or(|b| i.center.length() < b.center.length())
                {
                    best = Some(i);
                }
            }
        }
        best.map(City::new)
    }

    /// Cities within `reach` of a point.
    pub fn cities_near(&self, p: Vec2, reach: f32) -> Vec<City> {
        let a = ((p - reach) / OUTER_CELL).floor().as_ivec2();
        let b = ((p + reach) / OUTER_CELL).floor().as_ivec2();
        (a.y..=b.y)
            .flat_map(|z| (a.x..=b.x).map(move |x| IVec2::new(x, z)))
            .filter_map(outer_island)
            .filter(|i| i.city)
            .map(City::new)
            .filter(|c| c.center.distance(p) < reach)
            .collect()
    }

    /// Blocks for an n³ cube of cells starting at `min`, like `Generator::sample`.
    pub fn sample(&self, min: Vec3, cell: f32, n: usize) -> Vec<Block> {
        let mut out = vec![Block::AIR; n * n * n];
        let max = min + Vec3::splat(cell * n as f32);
        if !occupied(min, max) {
            return out;
        }
        let m = n + 1;
        let corners: Vec<Option<(f32, f32)>> = (0..m * m)
            .map(|i| self.column(min.x + (i % m) as f32 * cell, min.z + (i / m) as f32 * cell))
            .collect();
        for z in 0..n {
            for x in 0..n {
                let Some((_, bottom)) =
                    self.column(min.x + (x as f32 + 0.5) * cell, min.z + (z as f32 + 0.5) * cell)
                else {
                    continue;
                };
                let tops = [(1, 1), (0, 1), (0, 0), (1, 0)]
                    .map(|(dx, dz)| corners[(x + dx) + (z + dz) * m].map_or(f32::NEG_INFINITY, |c| c.0));
                let highest = tops.into_iter().fold(f32::NEG_INFINITY, f32::max);
                let first = (((bottom - min.y) / cell).floor().max(0.0)) as usize;
                let last = (((highest - min.y) / cell).ceil().max(0.0) as usize).min(n);
                for y in first..last {
                    let y0 = min.y + y as f32 * cell;
                    if y0 + cell * 0.5 < bottom {
                        continue;
                    }
                    let fill = tops.map(|t| (t - y0) / cell);
                    let shape = if fill.iter().all(|f| *f >= 1.0) {
                        super::blocks::Shape::CUBE
                    } else {
                        match corner_shape(fill.map(|f| f >= 0.5)) {
                            Some(shape) => shape,
                            None => continue,
                        }
                    };
                    out[x + n * (y + n * z)] = Block::new(Material::EndStone, shape);
                }
            }
        }
        self.landmarks(&mut out, min, cell, n);
        super::end_city::paint_cities(self, &mut out, min, cell, n);
        out
    }

    /// Pillars, the platform, the fountain and the gateway plinth.
    fn landmarks(&self, out: &mut [Block], min: Vec3, cell: f32, n: usize) {
        let s = SURFACE;
        for pillar in pillars() {
            let r = pillar.radius;
            paint(out, min, cell, n, Vec3::new(pillar.x - r, s - 3.0, pillar.z - r), Vec3::new(pillar.x + r, pillar.top, pillar.z + r), |p| {
                (Vec2::new(p.x - pillar.x, p.z - pillar.z).length() < r).then(|| Block::solid(Material::Obsidian))
            });
        }
        // The arrival platform: obsidian, five metres square, with clear sky over it.
        paint(out, min, cell, n, Vec3::new(34.0, s - 1.0, -2.0), Vec3::new(39.0, s + 4.0, 3.0), |p| {
            Some(if p.y < s { Block::solid(Material::Obsidian) } else { Block::AIR })
        });
        // The fountain: a bedrock bowl, three metres across inside, around a column.
        paint(out, min, cell, n, Vec3::new(-2.0, s - 1.0, -2.0), Vec3::new(3.0, s + 6.0, 3.0), |p| {
            let (ix, iz) = (p.x.floor() as i32, p.z.floor() as i32);
            let ring = ix.abs().max(iz.abs()) == 2;
            let bedrock = Block::solid(Material::Bedrock);
            let solid = p.y < s || ring && p.y < s + 1.0 || ix == 0 && iz == 0 && p.y < s + 4.0;
            Some(if solid { bedrock } else { Block::AIR })
        });
        // The gateway plinth: a smaller bowl, a metre across.
        paint(out, min, cell, n, Vec3::new(-1.0, s - 1.0, -23.0), Vec3::new(2.0, s + 3.0, -20.0), |p| {
            let (ix, iz) = (p.x.floor() as i32, p.z.floor() as i32 + 22);
            let ring = ix.abs().max(iz.abs()) == 1;
            Some(if p.y < s || ring && p.y < s + 1.0 { Block::solid(Material::Bedrock) } else { Block::AIR })
        });
    }
}

/// Calls `f` with the centre of every cell of the region inside the box, and stores what it
/// returns, if anything.
pub(super) fn paint(
    out: &mut [Block],
    min: Vec3,
    cell: f32,
    n: usize,
    lo: Vec3,
    hi: Vec3,
    mut f: impl FnMut(Vec3) -> Option<Block>,
) {
    let first = ((lo - min) / cell).floor().as_ivec3().max(IVec3::ZERO);
    let last = ((hi - min) / cell).ceil().as_ivec3().min(IVec3::splat(n as i32));
    for z in first.z..last.z {
        for y in first.y..last.y {
            for x in first.x..last.x {
                let p = min + (Vec3::new(x as f32, y as f32, z as f32) + 0.5) * cell;
                if p.cmpge(lo).all()
                    && p.cmplt(hi).all()
                    && let Some(block) = f(p)
                {
                    out[x as usize + n * (y as usize + n * z as usize)] = block;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(blocks: &[Block], material: Material) -> usize {
        blocks.iter().filter(|b| b.material == material).count()
    }

    #[test]
    fn the_main_island_has_ground_pillars_and_a_fountain() {
        let end = End::new(1337);
        let (top, bottom) = end.column(10.0, 10.0).expect("ground at the middle");
        assert!((top - SURFACE).abs() < 0.01 && top - bottom > 20.0);
        assert!(end.column(200.0, 0.0).is_none(), "void beyond the island");
        let ground = end.sample(Vec3::new(-16.0, SURFACE - 8.0, 8.0), 0.25, 64);
        assert!(count(&ground, Material::EndStone) > 20_000);
        let fountain = end.sample(Vec3::new(-4.0, SURFACE - 2.0, -4.0), 0.25, 64);
        assert!(count(&fountain, Material::Bedrock) > 1_000);
        let pillar = pillars()[1];
        let at = Vec3::new(pillar.x - 4.0, pillar.top - 8.0, pillar.z - 4.0);
        assert!(count(&end.sample(at, 0.25, 64), Material::Obsidian) > 3_000);
        let platform = end.sample(Vec3::new(32.0, SURFACE - 2.0, -4.0), 0.25, 64);
        assert!(count(&platform, Material::Obsidian) > 1_000);
        let above = ARRIVAL + Vec3::Y * 0.1;
        let cell = |p: Vec3| end.sample(p - Vec3::splat(0.125), 0.25, 1)[0];
        assert!(cell(above + Vec3::Y).is_air() && cell(above - Vec3::Y * 0.5).material == Material::Obsidian);
    }

    #[test]
    fn a_cell_alone_matches_its_region() {
        let end = End::new(5);
        let min = Vec3::new(30.0, SURFACE - 3.0, -9.0);
        let region = end.sample(min, 0.25, 16);
        for (i, expected) in region.iter().enumerate().step_by(23) {
            let cell = IVec3::new((i % 16) as i32, (i / 16 % 16) as i32, (i / 256) as i32);
            let one = end.sample(min + cell.as_vec3() * 0.25, 0.25, 1);
            assert_eq!(one[0], *expected, "cell {cell}");
        }
    }

    #[test]
    fn outer_islands_lie_beyond_a_kilometre_and_some_have_cities() {
        let end = End::new(1337);
        let city = end.first_city().expect("a city somewhere");
        assert!(city.center.length() >= OUTER_MIN);
        assert!(end.column(city.center.x, city.center.y).is_some());
        assert!(!occupied(Vec3::new(300.0, SURFACE, 300.0), Vec3::new(310.0, SURFACE + 5.0, 310.0)));
        assert!(occupied(Vec3::new(0.0, SURFACE, 0.0), Vec3::new(10.0, SURFACE + 5.0, 10.0)));
    }

    #[test]
    fn is_end_is_not_nether() {
        assert!(is_end(ARRIVAL));
        assert!(!is_end(Vec3::new(0.0, 2400.0, 0.0)));
        assert!(!is_end(Vec3::new(0.0, 30.0, 0.0)));
    }
}
