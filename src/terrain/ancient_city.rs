//! Ancient cities: rare, deep under land at about -52 m. A great dome-shaped cavern holds a
//! huge portal frame of reinforced deepslate, deepslate brick halls, walls, checkered paths,
//! sculk carpets, sensors and shriekers. Plans are cached per region, like villages.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
};

use bevy::math::{IVec2, IVec3, Vec2, Vec3, Vec3Swizzles};

use super::{
    blocks::{Block, Material},
    generator::{Generator, hash2, value_noise},
    village::{Rng, overlaps},
    water::SEA_LEVEL,
};

/// At most one city per square this wide.
pub const REGION: f32 = 800.0;
const CHANCE: u32 = 420;
/// Top of the city's floor.
pub const FLOOR_Y: f32 = -52.0;
/// Footprint of the buildings, in metres, and half-axes of the cavern around it.
const SIZE: IVec2 = IVec2::new(100, 70);
const CAVERN: Vec2 = Vec2::new(62.0, 46.0);
/// Solid floor below the city, down to the bedrock.
const FILL: f32 = 11.0;
/// Highest the cavern's roof goes above the floor.
const DOME: f32 = 30.0;

type Rect = (IVec2, IVec2);

#[derive(Clone, Copy, Debug)]
struct Hall {
    lo: IVec2,
    hi: IVec2,
    height: i32,
    /// The door is in the wall on the +z side (else the -z side).
    door_south: bool,
}

pub struct City {
    pub id: u32,
    /// The middle of the floor.
    pub center: Vec3,
    origin: Vec2,
    seed: u32,
    halls: Vec<Hall>,
    walls: Vec<(Rect, i32)>,
    paths: Vec<Rect>,
    /// Lamp posts: local position and the height of the ground they stand on.
    lamps: Vec<(IVec2, f32)>,
    sensors: HashSet<IVec2>,
    shriekers: HashSet<IVec2>,
    /// Where chests stand, with their yaw.
    pub chests: Vec<(Vec3, f32)>,
    /// Glowing orbs on lamp posts and roofs.
    pub lanterns: Vec<Vec3>,
}

#[derive(Default)]
pub struct Cities(Mutex<HashMap<IVec2, Option<Arc<City>>>>);

const PLATFORM: Rect = (IVec2::new(32, 8), IVec2::new(68, 26));
const PLAZA: Rect = (IVec2::new(30, 24), IVec2::new(70, 36));
const AVENUE: Rect = (IVec2::new(0, 36), IVec2::new(100, 41));
const CROSS: Rect = (IVec2::new(47, 41), IVec2::new(53, 70));
/// The portal frame: footprint on the platform.
const FRAME: Rect = (IVec2::new(41, 13), IVec2::new(59, 16));
const FRAME_BASE: f32 = 1.5;
const FRAME_HEIGHT: f32 = 24.0;

fn within(l: Vec2, (lo, hi): Rect) -> bool {
    l.x >= lo.x as f32 && l.y >= lo.y as f32 && l.x < hi.x as f32 && l.y < hi.y as f32
}

fn grown((lo, hi): Rect, by: i32) -> Rect {
    (lo - by, hi + by)
}

impl Generator {
    pub fn ancient_city(&self, region: IVec2) -> Option<Arc<City>> {
        if let Some(cached) = self.cities.0.lock().expect("city cache").get(&region) {
            return cached.clone();
        }
        let plan = self.plan_city(region).map(Arc::new);
        self.cities.0.lock().expect("city cache").insert(region, plan.clone());
        plan
    }

    /// Cities whose cavern may reach into the area between `lo` and `hi`.
    pub fn cities_near(&self, lo: Vec2, hi: Vec2) -> Vec<Arc<City>> {
        let reach = CAVERN.max_element() + 4.0;
        let a = ((lo - reach) / REGION).floor().as_ivec2();
        let b = ((hi + reach) / REGION).floor().as_ivec2();
        (a.y..=b.y)
            .flat_map(|z| (a.x..=b.x).map(move |x| IVec2::new(x, z)))
            .filter_map(|r| self.ancient_city(r))
            .filter(|c| {
                let m = c.center.xz();
                m.x + CAVERN.x + 4.0 >= lo.x
                    && m.x - CAVERN.x - 4.0 <= hi.x
                    && m.y + CAVERN.y + 4.0 >= lo.y
                    && m.y - CAVERN.y - 4.0 <= hi.y
            })
            .collect()
    }

    /// The nearest city within a few regions of `p`: the middle of its floor.
    pub fn nearest_city(&self, p: Vec3) -> Option<Vec3> {
        let home = (p.xz() / REGION).floor().as_ivec2();
        (-3..=3)
            .flat_map(|z| (-3..=3).map(move |x| home + IVec2::new(x, z)))
            .filter_map(|r| self.ancient_city(r))
            .map(|c| c.center)
            .min_by(|a, b| a.distance(p).total_cmp(&b.distance(p)))
    }

    fn plan_city(&self, region: IVec2) -> Option<City> {
        let id = hash2(region + IVec2::new(-4_391, 9_173));
        let mut rng = Rng(id);
        if rng.below(1000) >= CHANCE {
            return None;
        }
        let margin = 70.0;
        let span = (REGION - 2.0 * margin) as u32;
        let jitter = Vec2::new(margin + rng.below(span) as f32, margin + rng.below(span) as f32);
        let center = (region.as_vec2() * REGION + jitter).floor();
        let origin = center - Vec2::new(50.0, 35.0);
        // Only under land.
        for i in 0..9 {
            let p = origin + Vec2::new((i % 3) as f32 * 50.0, (i / 3) as f32 * 35.0);
            if self.height(p.x, p.y) < SEA_LEVEL + 2.0 {
                return None;
            }
        }

        let mut paths = vec![AVENUE, CROSS, PLAZA];
        let keep_out = [grown(PLATFORM, 3), grown(PLAZA, 2), grown(AVENUE, 2), grown(CROSS, 2)];
        let mut halls: Vec<Hall> = Vec::new();
        for attempt in 0..140 {
            if halls.len() >= 10 {
                break;
            }
            let tower = attempt % 5 == 4;
            let (w, d, h) = if tower {
                (4, 4, 12 + rng.below(3) as i32)
            } else {
                (8 + rng.below(8) as i32, 6 + rng.below(5) as i32, 6 + rng.below(4) as i32)
            };
            let x = 4 + rng.below((SIZE.x - w - 8) as u32) as i32;
            let z = 4 + rng.below((SIZE.y - d - 8) as u32) as i32;
            let rect = (IVec2::new(x, z), IVec2::new(x + w, z + d));
            if keep_out.iter().any(|k| overlaps(*k, rect)) || halls.iter().any(|o| overlaps(grown((o.lo, o.hi), 2), rect))
            {
                continue;
            }
            halls.push(Hall { lo: rect.0, hi: rect.1, height: h, door_south: (rect.0.y + rect.1.y) / 2 < 38 });
        }
        // A path from each door to the avenue.
        for h in &halls {
            let mid = (h.lo.x + h.hi.x) / 2;
            paths.push(if h.door_south {
                (IVec2::new(mid - 1, h.hi.y), IVec2::new(mid + 1, AVENUE.0.y))
            } else {
                (IVec2::new(mid - 1, AVENUE.1.y), IVec2::new(mid + 1, h.lo.y))
            });
        }
        paths.retain(|(lo, hi)| hi.x > lo.x && hi.y > lo.y);

        // Walls around the edge, with gaps for the avenues and one at random on each side.
        let mut walls = Vec::new();
        let mut side = |fixed: i32, along: (i32, i32), horizontal: bool, gap: (i32, i32), rng: &mut Rng| {
            let g = along.0 + 6 + rng.below((along.1 - along.0 - 22) as u32) as i32;
            let mut gaps = vec![gap, (g, g + 6 + rng.below(5) as i32)];
            gaps.sort();
            let mut at = along.0;
            for (a, b) in gaps.into_iter().chain([(along.1, along.1)]) {
                if a > at {
                    let (lo, hi) = if horizontal {
                        (IVec2::new(at, fixed), IVec2::new(a, fixed + 1))
                    } else {
                        (IVec2::new(fixed, at), IVec2::new(fixed + 1, a))
                    };
                    walls.push(((lo, hi), 4 + rng.below(2) as i32));
                }
                at = at.max(b);
            }
        };
        side(2, (2, 98), true, (0, 0), &mut rng);
        side(67, (2, 98), true, (47, 53), &mut rng);
        side(2, (2, 68), false, (36, 41), &mut rng);
        side(97, (2, 68), false, (36, 41), &mut rng);

        let mut lamps: Vec<(IVec2, f32)> = Vec::new();
        for u in (5..96).step_by(10) {
            lamps.push((IVec2::new(u, 35), 0.0));
            lamps.push((IVec2::new(u, 41), 0.0));
        }
        for v in (46..68).step_by(10) {
            lamps.push((IVec2::new(46, v), 0.0));
            lamps.push((IVec2::new(53, v), 0.0));
        }
        for p in [IVec2::new(33, 9), IVec2::new(66, 9)] {
            lamps.push((p, 0.5));
        }
        for p in [IVec2::new(38, 20), IVec2::new(61, 20)] {
            lamps.push((p, FRAME_BASE));
        }
        lamps.retain(|(p, _)| {
            let r = (*p, *p + 1);
            !halls.iter().any(|h| overlaps(grown((h.lo, h.hi), 1), r))
        });

        // Sensors and shriekers on the open ground, and one sensor in each hall.
        let mut sensors = HashSet::new();
        let mut shriekers = HashSet::new();
        for u in (8..96).step_by(11) {
            sensors.insert(IVec2::new(u, 38));
        }
        for v in (45..66).step_by(7) {
            sensors.insert(IVec2::new(50, v));
        }
        for p in [IVec2::new(36, 30), IVec2::new(63, 30), IVec2::new(50, 28), IVec2::new(20, 38), IVec2::new(80, 38)] {
            shriekers.insert(p);
        }
        for h in &halls {
            sensors.insert((h.lo + h.hi) / 2);
        }

        let world = |l: Vec2, up: f32| Vec3::new(origin.x + l.x, FLOOR_Y + up, origin.y + l.y);
        let mut chests = Vec::new();
        for h in halls.iter().filter(|h| h.hi.x - h.lo.x >= 6) {
            let back = if h.door_south { h.lo.y as f32 + 1.5 } else { h.hi.y as f32 - 1.5 };
            let at = world(Vec2::new(h.lo.x as f32 + 1.5, back), 0.0);
            chests.push((at, if h.door_south { std::f32::consts::PI } else { 0.0 }));
        }
        for x in [36.5, 63.5] {
            chests.push((world(Vec2::new(x, 20.5), FRAME_BASE), std::f32::consts::PI));
        }

        let mut lanterns: Vec<Vec3> = lamps.iter().map(|(p, up)| world(p.as_vec2() + 0.5, up + 3.9)).collect();
        // Orbs hanging in front of the portal's pillars.
        for (x, up) in [(42.5, 5.0), (57.5, 5.0), (42.5, 13.0), (57.5, 13.0), (42.5, 21.0), (57.5, 21.0)] {
            lanterns.push(world(Vec2::new(x, 17.0), FRAME_BASE + up));
        }
        for h in &halls {
            let top = h.height as f32 + 1.7;
            lanterns.push(world(h.lo.as_vec2() + 0.5, top));
            lanterns.push(world(Vec2::new(h.hi.x as f32 - 0.5, h.lo.y as f32 + 0.5), top));
            let z = if h.door_south { h.hi.y as f32 + 0.5 } else { h.lo.y as f32 - 0.5 };
            lanterns.push(world(Vec2::new(h.lo.x as f32 + 1.5, z), 2.6));
        }

        Some(City {
            id,
            center: Vec3::new(center.x, FLOOR_Y, center.y),
            origin,
            seed: id,
            halls,
            walls,
            paths,
            lamps,
            sensors,
            shriekers,
            chests,
            lanterns,
        })
    }

    /// Builds whatever cities reach into an n³ region of cells.
    pub(super) fn build_ancient_cities(&self, out: &mut [Block], min: Vec3, cell: f32, n: usize) {
        let max = min + Vec3::splat(cell * n as f32);
        if max.y < FLOOR_Y - FILL || min.y > FLOOR_Y + DOME {
            return;
        }
        for city in self.cities_near(Vec2::new(min.x, min.z), Vec2::new(max.x, max.z)) {
            let c = city.center;
            let lo = ((Vec3::new(c.x - CAVERN.x - 2.0, FLOOR_Y - FILL, c.z - CAVERN.y - 2.0) - min) / cell)
                .floor()
                .as_ivec3()
                .max(IVec3::ZERO);
            let hi = ((Vec3::new(c.x + CAVERN.x + 2.0, FLOOR_Y + DOME, c.z + CAVERN.y + 2.0) - min) / cell)
                .ceil()
                .as_ivec3()
                .min(IVec3::splat(n as i32));
            for z in lo.z..hi.z {
                for y in lo.y..hi.y {
                    for x in lo.x..hi.x {
                        let p = min + (Vec3::new(x as f32, y as f32, z as f32) + 0.5) * cell;
                        if let Some(block) = city.block(p) {
                            out[x as usize + n * (y as usize + n * z as usize)] = block;
                        }
                    }
                }
            }
        }
    }
}

impl City {
    /// Local position (metres from the footprint's corner) of a world point.
    fn local(&self, p: Vec3) -> Vec2 {
        Vec2::new(p.x, p.z) - self.origin
    }

    /// Height of the cavern's roof above the floor at a local position, if inside the cavern.
    fn roof(&self, l: Vec2, p: Vec3) -> Option<f32> {
        let d = (l - Vec2::new(50.0, 35.0)) / CAVERN;
        let r = d.x.powi(4) + d.y.powi(4) + (value_noise(p * 0.12, self.seed) - 0.5) * 0.35;
        (r < 1.0).then(|| 8.0 + (DOME - 8.0) * (1.0 - r).sqrt())
    }

    /// What the city puts at a cell centre; `None` leaves the world as it is.
    pub fn block(&self, p: Vec3) -> Option<Block> {
        let up = p.y - FLOOR_Y;
        if !(-FILL..=DOME).contains(&up) {
            return None;
        }
        let l = self.local(p);
        let roof = self.roof(l, p)?;
        if up < 0.0 {
            return (p.y > super::BEDROCK_Y + 2.0).then(|| Block::solid(self.ground(l, p, up)));
        }
        if up >= roof {
            return None;
        }
        Some(self.standing(l, up, p).unwrap_or(Block::AIR))
    }

    /// The floor material at a point: paths are checkered, halls and patches carpeted in sculk.
    fn ground(&self, l: Vec2, p: Vec3, up: f32) -> Material {
        if up < -0.25 {
            return Material::Deepslate;
        }
        let (mx, mz) = (l.x.floor() as i32, l.y.floor() as i32);
        if self.halls.iter().any(|h| within(l, (h.lo + 1, h.hi - 1))) {
            return Material::Sculk;
        }
        if within(l, PLATFORM) {
            return Material::DeepslateTiles;
        }
        if self.paths.iter().any(|r| within(l, *r)) {
            return if (mx + mz) & 1 == 0 { Material::DeepslateTiles } else { Material::DeepslateBricks };
        }
        if value_noise(p * 0.25, self.seed ^ 0x77) > 0.6 { Material::Sculk } else { Material::Deepslate }
    }

    fn standing(&self, l: Vec2, up: f32, p: Vec3) -> Option<Block> {
        let m = |material: Material| Some(Block::solid(material));
        let (mx, mz) = (l.x.floor() as i32, l.y.floor() as i32);
        if up > FRAME_BASE + FRAME_HEIGHT {
            return None;
        }
        // The portal: stepped platform and a huge frame.
        if within(l, PLATFORM) {
            let front = 18.0 - (l.y - 8.0);
            let step = if front < 2.0 { 0.5 } else if front < 4.0 { 1.0 } else { FRAME_BASE };
            let edge = (l.x - 32.0).min(68.0 - l.x);
            let step = step.min(0.5 + (edge / 2.0).floor() * 0.5);
            if up < step {
                return m(Material::DeepslateBricks);
            }
        }
        if within(l, FRAME) && up >= FRAME_BASE {
            let a = up - FRAME_BASE;
            let pillar = !(44.0..56.0).contains(&l.x);
            let lintel = a >= FRAME_HEIGHT - 3.0;
            if pillar || lintel {
                return m(if pillar && a < 2.0 {
                    Material::DeepslateTiles
                } else if lintel && a >= FRAME_HEIGHT - 0.75 {
                    Material::DeepslateBricks
                } else {
                    Material::ReinforcedDeepslate
                });
            }
        }
        for h in &self.halls {
            if let Some(b) = h.block(l, up, (mx, mz), p, self.seed) {
                return Some(b);
            }
        }
        for &((lo, hi), height) in &self.walls {
            if within(l, (lo, hi)) && up < height as f32 + 0.5 {
                // Time has bitten into the walls.
                if up > 2.0 && value_noise(p * 0.8, self.seed ^ 0x3a) > 0.76 {
                    return None;
                }
                return m(if up >= height as f32 { Material::DeepslateTiles } else { Material::DeepslateBricks });
            }
        }
        for &(lamp, base) in &self.lamps {
            if within(l, (lamp, lamp + 1)) && up >= base && up < base + 3.5 {
                return m(if up - base >= 3.0 { Material::DeepslateTiles } else { Material::DeepslateBricks });
            }
        }
        let cell = IVec2::new(mx, mz);
        if up < 0.5 && !within(l, PLATFORM) {
            if self.shriekers.contains(&cell) {
                return m(Material::SculkShrieker);
            }
            if self.sensors.contains(&cell) {
                return m(Material::SculkSensor);
            }
        }
        None
    }
}

impl Hall {
    fn block(&self, l: Vec2, up: f32, (mx, mz): (i32, i32), p: Vec3, seed: u32) -> Option<Block> {
        if !within(l, (self.lo, self.hi)) || up >= self.height as f32 + 1.3 {
            return None;
        }
        let (w, d) = (self.hi.x - self.lo.x, self.hi.y - self.lo.y);
        let (x, z) = (mx - self.lo.x, mz - self.lo.y);
        let m = |material: Material| Some(Block::solid(material));
        let edge = x == 0 || x == w - 1 || z == 0 || z == d - 1;
        let corner = (x == 0 || x == w - 1) && (z == 0 || z == d - 1);
        let h = self.height as f32;
        if up >= h + 0.5 {
            // A battlement along the roof.
            return if edge && (x + z) % 2 == 0 { m(Material::DeepslateBricks) } else { Some(Block::AIR) };
        }
        if up >= h {
            return m(Material::DeepslateTiles);
        }
        if !edge {
            return Some(Block::AIR);
        }
        let door_z = if self.door_south { d - 1 } else { 0 };
        if z == door_z && (w / 2 - 1..w / 2 + 1).contains(&x) && up < 3.0 {
            return Some(Block::AIR);
        }
        let window = !corner
            && (2.0..3.5).contains(&up)
            && ((x % 4 == 2 && (z == 0 || z == d - 1)) || (z % 3 == 1 && (x == 0 || x == w - 1)));
        if window || (up > 2.0 && value_noise(p * 0.9, seed ^ 0x51) > 0.8) {
            return Some(Block::AIR);
        }
        m(if corner || up < 1.0 || up >= h - 1.0 { Material::DeepslateTiles } else { Material::DeepslateBricks })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some_city(g: &Generator) -> Arc<City> {
        (-6..6)
            .flat_map(|x| (-6..6).map(move |z| IVec2::new(x, z)))
            .find_map(|r| g.ancient_city(r))
            .expect("a city somewhere")
    }

    #[test]
    fn plans_are_deterministic_and_deep() {
        let (a, b) = (Generator::new(1337), Generator::new(1337));
        let (ca, cb) = (some_city(&a), some_city(&b));
        assert_eq!(ca.id, cb.id);
        assert_eq!(ca.center, cb.center);
        assert_eq!(ca.halls.len(), cb.halls.len());
        assert_eq!(ca.center.y, FLOOR_Y);
        assert!(ca.halls.len() >= 4, "{} halls", ca.halls.len());
        assert!(ca.chests.len() >= 4);
        assert!(!ca.lanterns.is_empty());
    }

    #[test]
    fn the_portal_frame_stands_in_a_cleared_cavern() {
        let g = Generator::new(1337);
        let c = some_city(&g);
        let at = |u: f32, v: f32, up: f32| c.block(Vec3::new(c.origin.x + u, FLOOR_Y + up, c.origin.y + v)).unwrap();
        assert_eq!(at(42.5, 14.5, 10.0).material, Material::ReinforcedDeepslate);
        assert_eq!(at(57.5, 14.5, 10.0).material, Material::ReinforcedDeepslate);
        assert_eq!(at(50.0, 14.5, 12.0).material, Material::Air);
        assert_eq!(at(50.0, 14.5, 23.0).material, Material::ReinforcedDeepslate);
        assert!(at(50.0, 38.0, 5.0).is_air());
        assert!(!at(50.0, 38.0, -1.0).is_air());
        // The generated world agrees.
        let min = Vec3::new(c.origin.x + 40.0, FLOOR_Y, c.origin.y + 10.0);
        let blocks = g.sample(min, 0.5, 32, true);
        assert!(blocks.iter().any(|b| b.material == Material::ReinforcedDeepslate));
    }

    #[test]
    fn chests_stand_on_the_floor() {
        let g = Generator::new(1337);
        let c = some_city(&g);
        assert!(c.chests.len() >= 2);
        for (at, _) in &c.chests {
            assert!(c.block(*at + Vec3::Y * 0.3).unwrap().is_air(), "chest at {at} is buried");
            assert!(!c.block(*at - Vec3::Y * 0.1).unwrap().is_air(), "chest at {at} floats");
        }
    }
}
