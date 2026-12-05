//! Dungeons: small rooms of cobblestone and mossy cobblestone cut into the rock, each with a
//! monster spawner in the middle and a chest or two by the walls. Caves that happen to run
//! into one break through its walls. They stand on a jittered grid like ruins, and every cell
//! of the world asks the same plan.

use bevy::math::{IVec2, IVec3, Vec2, Vec3, Vec3Swizzles};

use super::{
    blocks::{Block, Material},
    decor::paint,
    deep::DEEP_DARK_Y,
    generator::{Generator, hash2, hash3},
    water::SEA_LEVEL,
};

/// At most one dungeon per square this wide.
const REGION: f32 = 128.0;
const CHANCE: u32 = 650;
/// Rooms stay this far from the edge of their square, so that none reaches into the next.
const MARGIN: i32 = 12;
/// Metres of rock kept over a room's ceiling at least.
const COVER: f32 = 4.0;
/// Interior height, in metres.
const HEIGHT: i32 = 4;
/// The lowest a floor lies: well above the deep dark.
const LOWEST_FLOOR: i32 = DEEP_DARK_Y as i32 + 8;

/// What a spawner breeds.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Brood {
    Zombie,
    Skeleton,
    Spider,
    Blaze,
}

#[derive(Clone, Debug)]
pub struct Dungeon {
    pub id: u32,
    pub brood: Brood,
    /// The room in whole metres, `hi` exclusive; walls lie one metre further out.
    lo: IVec3,
    hi: IVec3,
    /// The middle of the spawner's cube.
    pub spawner: Vec3,
    /// Floor spots by the walls where chests stand.
    pub chests: Vec<Vec3>,
    /// A floor spot near a corner, away from the spawner.
    pub entry: Vec3,
    seed: u32,
}

impl Dungeon {
    /// Whether the room (walls included) lies over the box.
    fn overlaps(&self, lo: Vec2, hi: Vec2) -> bool {
        (self.lo.x - 1) as f32 <= hi.x
            && (self.lo.z - 1) as f32 <= hi.y
            && (self.hi.x + 1) as f32 >= lo.x
            && (self.hi.z + 1) as f32 >= lo.y
    }

    /// What the dungeon puts at a point: `None` leaves the world as it is. Walls only replace
    /// solid rock, so a cave that meets a room stays open into it.
    fn block(&self, p: Vec3, current: Block) -> Option<Block> {
        let c = p.floor().as_ivec3();
        let inside = c.cmpge(self.lo).all() && c.cmplt(self.hi).all();
        if inside {
            return Some(if c == self.spawner.floor().as_ivec3() { Block::solid(Material::Spawner) } else { Block::AIR });
        }
        if current.is_air() || c.cmplt(self.lo - 1).any() || c.cmpge(self.hi + 1).any() {
            return None;
        }
        let moss = if c.y < self.lo.y { 0.6 } else { 0.35 };
        let roll = hash3((p * 2.0).floor().as_ivec3(), self.seed);
        Some(Block::solid(if roll < moss { Material::MossyCobblestone } else { Material::Cobblestone }))
    }
}

impl Generator {
    /// The dungeon in a region, if it has one and the rock suits it.
    fn dungeon_at(&self, region: IVec2) -> Option<Dungeon> {
        let id = hash2(region + IVec2::new(4_001, -777));
        if id % 1000 >= CHANCE {
            return None;
        }
        let h = hash2(region + IVec2::new(-881, 5_003));
        let span = (REGION as i32 - 2 * MARGIN - 9) as u32;
        let at = region * REGION as i32 + IVec2::new(MARGIN + (h % span) as i32, MARGIN + ((h >> 12) % span) as i32);
        let size = IVec2::new(5 + ((id >> 10) % 5) as i32, 5 + ((id >> 14) % 5) as i32);
        let centre = at.as_vec2() + size.as_vec2() / 2.0;
        // The lowest ground over the room decides how deep it lies.
        let ground = [(0.0, 0.0), (-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)]
            .map(|(x, z)| self.height(centre.x + x * size.x as f32 / 2.0, centre.y + z * size.y as f32 / 2.0))
            .into_iter()
            .fold(f32::MAX, f32::min);
        if ground < SEA_LEVEL + 3.0 || self.in_village(centre) {
            return None;
        }
        let floor = ground.floor() as i32 - (HEIGHT + 1 + COVER as i32) - ((h >> 24) % 16) as i32;
        if floor < LOWEST_FLOOR {
            return None;
        }
        let lo = IVec3::new(at.x, floor, at.y);
        let hi = lo + IVec3::new(size.x, HEIGHT, size.y);
        let middle = IVec2::new(lo.x + size.x / 2, lo.z + size.y / 2);
        let spot = |x: f32, z: f32| Vec3::new(x, floor as f32, z);
        // Chests by opposite walls, away from the corners.
        let wall = (id >> 18) as usize % 4;
        let chest = |side: usize, k: u32| match side % 4 {
            0 => spot(lo.x as f32 + 0.5, (lo.z + 1 + (k % (size.y as u32 - 2)) as i32) as f32 + 0.5),
            1 => spot(hi.x as f32 - 0.5, (lo.z + 1 + (k % (size.y as u32 - 2)) as i32) as f32 + 0.5),
            2 => spot((lo.x + 1 + (k % (size.x as u32 - 2)) as i32) as f32 + 0.5, lo.z as f32 + 0.5),
            _ => spot((lo.x + 1 + (k % (size.x as u32 - 2)) as i32) as f32 + 0.5, hi.z as f32 - 0.5),
        };
        let mut chests = vec![chest(wall, h >> 4)];
        if !(id >> 22).is_multiple_of(3) {
            chests.push(chest(wall + 2, h >> 8));
        }
        let brood = [Brood::Zombie, Brood::Zombie, Brood::Skeleton, Brood::Spider][(id >> 26) as usize % 4];
        Some(Dungeon {
            id,
            brood,
            lo,
            hi,
            spawner: Vec3::new(middle.x as f32 + 0.5, floor as f32 + 0.5, middle.y as f32 + 0.5),
            chests,
            entry: spot(lo.x as f32 + 1.5, lo.z as f32 + 1.5),
            seed: h,
        })
    }

    /// Dungeons whose rooms may reach into the area between `lo` and `hi`.
    pub fn dungeons_near(&self, lo: Vec2, hi: Vec2) -> Vec<Dungeon> {
        let a = ((lo - 12.0) / REGION).floor().as_ivec2();
        let b = ((hi + 12.0) / REGION).floor().as_ivec2();
        (a.y..=b.y)
            .flat_map(|z| (a.x..=b.x).map(move |x| IVec2::new(x, z)))
            .filter_map(|r| self.dungeon_at(r))
            .filter(|d| d.overlaps(lo, hi))
            .collect()
    }

    /// The floor spot of the dungeon nearest to a point.
    pub fn nearest_dungeon(&self, p: Vec3) -> Option<Vec3> {
        let home = (Vec2::new(p.x, p.z) / REGION).floor().as_ivec2();
        (-4..=4)
            .flat_map(|z| (-4..=4).map(move |x| home + IVec2::new(x, z)))
            .filter_map(|r| self.dungeon_at(r))
            .map(|d| d.entry)
            .min_by(|a, b| a.xz().distance(p.xz()).total_cmp(&b.xz().distance(p.xz())))
    }

    /// Builds whatever dungeons reach into an n³ region of cells; far away nobody sees them.
    pub(super) fn build_dungeons(&self, out: &mut [Block], min: Vec3, cell: f32, n: usize, detail: bool) {
        let max = min + Vec3::splat(cell * n as f32);
        if !detail || min.y > 90.0 || max.y < LOWEST_FLOOR as f32 - 2.0 {
            return;
        }
        for d in self.dungeons_near(Vec2::new(min.x, min.z), Vec2::new(max.x, max.z)) {
            paint(out, min, cell, n, (d.lo - 1).as_vec3(), (d.hi + 1).as_vec3(), |p, current| d.block(p, current));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some(g: &Generator) -> Dungeon {
        (-8..8)
            .flat_map(|x| (-8..8).map(move |z| IVec2::new(x, z)))
            .find_map(|r| g.dungeon_at(r))
            .expect("a dungeon somewhere")
    }

    #[test]
    fn dungeons_are_deterministic_and_have_a_spawner_and_chests() {
        let (a, b) = (some(&Generator::new(1337)), some(&Generator::new(1337)));
        assert_eq!((a.id, a.lo, a.hi, a.spawner), (b.id, b.lo, b.hi, b.spawner));
        assert!(!a.chests.is_empty() && a.chests.len() <= 2);
        let size = a.hi - a.lo;
        assert!((5..=9).contains(&size.x) && (5..=9).contains(&size.z) && size.y == HEIGHT);
        for chest in &a.chests {
            let c = chest.floor().as_ivec3();
            assert!(c.cmpge(a.lo).all() && c.cmplt(a.hi).all(), "{chest} outside {a:?}");
            assert_ne!(c, a.spawner.floor().as_ivec3());
        }
    }

    #[test]
    fn seed_1337_has_a_dungeon_near_the_spawn() {
        let g = Generator::new(1337);
        let spawn = Vec3::new(5.5, 20.0, 5.5);
        let at = g.nearest_dungeon(spawn).expect("a dungeon");
        assert!(at.xz().distance(spawn.xz()) < 300.0, "{at}");
    }

    #[test]
    fn a_dungeon_sits_enclosed_in_the_rock_with_its_spawner_inside() {
        for seed in [1337, 7, 99] {
            let g = Generator::new(seed);
            let d = some(&g);
            let min = (d.lo - 2).as_vec3();
            let blocks = g.sample(min, 0.25, 64, true);
            let at = |p: Vec3| blocks[{
                let c = ((p - min) / 0.25).floor().as_ivec3();
                (c.x + 64 * (c.y + 64 * c.z)) as usize
            }];
            assert_eq!(at(d.spawner).material, Material::Spawner, "seed {seed}");
            assert!(at(d.entry + Vec3::Y * 0.5).is_air());
            let walls = blocks
                .iter()
                .filter(|b| matches!(b.material, Material::Cobblestone | Material::MossyCobblestone))
                .count();
            assert!(walls > 1500, "seed {seed}: {walls} wall cells");
            // Mostly enclosed: caves may cut in, but most of the shell round the room is solid.
            let (lo, hi) = (d.lo - 1, d.hi + 1);
            let (mut solid, mut total) = (0, 0);
            for z in lo.z * 4..hi.z * 4 {
                for y in lo.y * 4..hi.y * 4 {
                    for x in lo.x * 4..hi.x * 4 {
                        let c = IVec3::new(x, y, z);
                        if c.cmpge(d.lo * 4).all() && c.cmplt(d.hi * 4).all() {
                            continue;
                        }
                        total += 1;
                        solid += !at((c.as_vec3() + 0.5) * 0.25).is_air() as i32;
                    }
                }
            }
            assert!(solid * 10 > total * 7, "seed {seed}: {solid} of {total} shell cells are solid");
        }
    }

    #[test]
    fn dungeons_lie_underground_and_above_the_deep_dark() {
        let g = Generator::new(1337);
        for r in (-10..10).flat_map(|x| (-10..10).map(move |z| IVec2::new(x, z))) {
            let Some(d) = g.dungeon_at(r) else { continue };
            assert!(d.lo.y >= LOWEST_FLOOR, "{d:?}");
            let ground = g.height(d.spawner.x, d.spawner.z);
            assert!(ground > d.hi.y as f32 + COVER - 3.0, "{d:?} under {ground}");
            assert_ne!(d.brood, Brood::Blaze);
        }
    }
}
