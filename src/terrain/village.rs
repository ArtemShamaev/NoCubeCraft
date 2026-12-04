//! Villages as in Minecraft 1.3.2: a well in the middle, gravel roads running out from it, and
//! houses, a library, a smithy, a butcher's, a church and fields along the roads. They are part
//! of the generated world, built of metre blocks with sloping roofs, on plains, in woods and
//! in deserts.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use bevy::math::{IVec2, IVec3, Vec2, Vec3};

use super::{
    blocks::{Block, Material, Shape},
    generator::{Biome, Generator, hash2},
    water::SEA_LEVEL,
};

/// At most one village per square this wide.
pub const REGION: f32 = 320.0;
const CHANCE: u32 = 650;
/// No building reaches further than this from the well.
const REACH: i32 = 72;
const ROAD_HALF: i32 = 1;
/// Cleared space above a roof, and foundations below a floor.
const FOUNDATION: i32 = 4;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    Well,
    SmallHouse,
    Hut,
    LargeHouse,
    Library,
    Smithy,
    Butcher,
    Church,
    Farm,
    BigFarm,
    Lamp,
}

impl Kind {
    /// Width along the road and depth away from it, in metres.
    fn size(self) -> IVec2 {
        match self {
            Kind::Well => IVec2::new(6, 6),
            Kind::SmallHouse => IVec2::new(5, 5),
            Kind::Hut => IVec2::new(4, 4),
            Kind::LargeHouse => IVec2::new(9, 7),
            Kind::Library => IVec2::new(9, 6),
            Kind::Smithy => IVec2::new(10, 7),
            Kind::Butcher => IVec2::new(9, 7),
            Kind::Church => IVec2::new(5, 9),
            Kind::Farm => IVec2::new(7, 9),
            Kind::BigFarm => IVec2::new(13, 9),
            Kind::Lamp => IVec2::new(1, 1),
        }
    }

    /// Height of the walls, in metres.
    fn walls(self) -> i32 {
        match self {
            Kind::SmallHouse | Kind::Hut => 3,
            Kind::Church => 6,
            Kind::Well => 3,
            Kind::Farm | Kind::BigFarm | Kind::Lamp => 0,
            _ => 4,
        }
    }

    /// Highest point above the floor, in metres.
    fn top(self) -> i32 {
        match self {
            Kind::Church => 13,
            Kind::Farm | Kind::BigFarm => 2,
            Kind::Lamp => 2,
            Kind::Well => 4,
            Kind::Hut | Kind::Smithy => self.walls() + 1,
            _ => self.walls() + (self.size().y * 4 + 7) / 8 + 1,
        }
    }

    /// A walled building people live or work in.
    pub fn is_house(self) -> bool {
        !matches!(self, Kind::Well | Kind::Farm | Kind::BigFarm | Kind::Lamp)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Building {
    pub kind: Kind,
    /// Footprint in whole metres, `max` exclusive.
    pub min: IVec2,
    pub max: IVec2,
    /// Height of the floor's top, in metres.
    pub floor: i32,
    /// Out of the door, towards the road.
    pub front: IVec2,
}

impl Building {
    fn local_x(&self) -> IVec2 {
        IVec2::new(-self.front.y, self.front.x)
    }

    fn local_z(&self) -> IVec2 {
        -self.front
    }

    /// Width and depth in the building's own frame.
    fn extent(&self) -> IVec2 {
        let size = self.max - self.min;
        if self.front.x == 0 { size } else { IVec2::new(size.y, size.x) }
    }

    /// The footprint corner where local x and z start.
    fn origin(&self) -> Vec2 {
        let (ax, az) = (self.local_x(), self.local_z());
        let pick = |i: usize| if ax[i] > 0 || az[i] > 0 { self.min[i] } else { self.max[i] } as f32;
        Vec2::new(pick(0), pick(1))
    }

    /// World point to local (x, z), in metres from the front-left corner.
    pub fn to_local(self, p: Vec2) -> Vec2 {
        let d = p - self.origin();
        Vec2::new(d.dot(self.local_x().as_vec2()), d.dot(self.local_z().as_vec2()))
    }

    /// Local (x, z) to a world point.
    pub fn to_world(self, local: Vec2) -> Vec2 {
        self.origin() + self.local_x().as_vec2() * local.x + self.local_z().as_vec2() * local.y
    }

    /// The middle of the floor indoors, standing height.
    pub fn inside(&self) -> Vec3 {
        let e = self.extent().as_vec2();
        let at = self.to_world(Vec2::new(e.x / 2.0, (e.y / 2.0).min(e.y - 1.5)));
        Vec3::new(at.x, self.floor as f32, at.y)
    }

    /// Just outside the door.
    pub fn door(&self) -> Vec3 {
        let e = self.extent().as_vec2();
        let at = self.to_world(Vec2::new(e.x / 2.0, -1.0));
        Vec3::new(at.x, self.floor as f32, at.y)
    }

    /// A point on the floor, given in local metres.
    pub fn at(&self, local: Vec2, up: f32) -> Vec3 {
        let at = self.to_world(local);
        Vec3::new(at.x, self.floor as f32 + up, at.y)
    }

    pub fn width(&self) -> i32 {
        self.extent().x
    }

    pub fn depth(&self) -> i32 {
        self.extent().y
    }

    /// The direction code (as for slopes) of a local direction.
    fn dir(&self, local: IVec2) -> u8 {
        let w = self.local_x() * local.x + self.local_z() * local.y;
        match (w.x, w.y) {
            (1, _) => 0,
            (_, 1) => 1,
            (-1, _) => 2,
            _ => 3,
        }
    }

    /// What the building puts at a world point; `None` leaves the world as it is.
    fn block(&self, desert: bool, p: Vec3) -> Option<Block> {
        let l = self.to_local(Vec2::new(p.x, p.z));
        let up = p.y - self.floor as f32;
        let e = self.extent();
        let (mx, my, mz) = (l.x.floor() as i32, up.floor() as i32, l.y.floor() as i32);
        if mx < 0 || mz < 0 || mx >= e.x || mz >= e.y || my < -FOUNDATION || my > self.kind.top() {
            return None;
        }
        let m = |material: Material| Some(Block::solid(if desert { desert_of(material) } else { material }));
        let air = Some(Block::AIR);
        let edge = mx == 0 || mx == e.x - 1 || mz == 0 || mz == e.y - 1;
        let corner = (mx == 0 || mx == e.x - 1) && (mz == 0 || mz == e.y - 1);
        let post = |l: Vec2| {
            let f = l - l.floor();
            f.x > 0.3 && f.x < 0.7 && f.y > 0.3 && f.y < 0.7
        };
        match self.kind {
            Kind::Lamp => match my {
                -1 => m(Material::Cobblestone),
                0 | 1 if post(l) => m(Material::Wood),
                _ => None,
            },
            Kind::Farm | Kind::BigFarm => match my {
                ..-1 => Some(Block::solid(Material::Dirt)),
                -1 if mx % 6 == 0 || mz == 0 || mz == e.y - 1 => Some(Block::solid(Material::Wood)),
                // A ditch down the middle of each pair of rows.
                -1 if mx % 6 == 3 => {
                    (up - my as f32 >= 0.5).then_some(Block::AIR).or(Some(Block::solid(Material::Dirt)))
                }
                -1 => Some(Block::solid(Material::Dirt)),
                _ => air,
            },
            Kind::Well => {
                let ring = mx == 0 || mz == 0 || mx == 5 || mz == 5;
                let shaft = (2..=3).contains(&mx) && (2..=3).contains(&mz);
                let rim = !ring && !shaft;
                match my {
                    _ if ring => (my == -1).then(|| Block::solid(road(desert))).or(if my >= 0 { air } else { None }),
                    -4..=0 if shaft => air,
                    ..-4 if shaft => Some(Block::solid(Material::Ice)),
                    ..=0 if rim => m(Material::Cobblestone),
                    1 | 2 if rim && (mx == 1 || mx == 4) && (mz == 1 || mz == 4) && post(l) => m(Material::Wood),
                    3 if up - 3.0 < 0.5 => m(Material::Cobblestone),
                    _ if my >= 0 => air,
                    _ => None,
                }
            }
            _ if my < -1 => m(Material::Cobblestone),
            _ if my == -1 => m(if self.kind == Kind::Church { Material::Cobblestone } else { Material::Planks }),
            Kind::Smithy => {
                // A forge room on the right, an open porch with posts on the left.
                let room = mx >= 5;
                let wall = room && (mx == 5 || mx == e.x - 1 || mz == 0 || mz == e.y - 1);
                let door = room && mz == 0 && mx == 7 && my < 2;
                let porch_post = !room && (mx == 0 || mx == 4) && (mz == 0 || mz == e.y - 1);
                match my {
                    _ if my < 4 && (door || (wall && my == 1 && mz == e.y - 1 && mx == 7)) => air,
                    _ if my < 4 && wall => m(Material::Cobblestone),
                    _ if my < 4 && porch_post => m(Material::Wood),
                    4 if up - 4.0 < 0.5 => m(Material::Cobblestone),
                    _ => air,
                }
            }
            Kind::Church => {
                let tower = mz >= 5;
                let height = if tower { 12 } else { 6 };
                let window = !corner
                    && ((my == 2 || my == 3) && ((mx == 0 || mx == e.x - 1) && (mz == 2 || mz == 6))
                        || (my == 9 || my == 10) && tower && (mx == 2 || mz == 7));
                let door = mz == 0 && mx == 2 && my < 2;
                match my {
                    _ if my < height && edge && (door || window) => air,
                    _ if my < height && edge => m(Material::Cobblestone),
                    _ if my == height && up - (my as f32) < 0.5 => m(Material::Cobblestone),
                    _ if my < height => air,
                    // The hall's roof is the tower's floor... and its walls go on up.
                    _ if tower => air,
                    _ => None,
                }
            }
            _ => {
                let walls = self.kind.walls();
                if my < walls {
                    let door = mz == 0 && mx == e.x / 2 && my < 2;
                    let window = !corner
                        && my >= 1
                        && my <= walls - 2
                        && ((mx == 0 || mx == e.x - 1) && mz == e.y / 2
                            || mz == e.y - 1 && mx == e.x / 2
                            || walls >= 4 && mz == 0 && (mx == 1 || mx == e.x - 2));
                    return match () {
                        _ if !edge || door || window => air,
                        _ if corner => m(Material::Wood),
                        _ if my == 0 => m(Material::Cobblestone),
                        _ => m(Material::Planks),
                    };
                }
                if desert || self.kind == Kind::Hut {
                    // Flat roofs: of sandstone in the desert, of logs on the huts.
                    return if my == walls { m(Material::Wood) } else { air };
                }
                self.roof(l, up - walls as f32, e)
            }
        }
    }

    /// A gable roof of planks: a ridge along the width, slopes down to the front and back.
    fn roof(&self, l: Vec2, above: f32, e: IVec2) -> Option<Block> {
        let depth = e.y * 4;
        let z = (l.y * 4.0).floor() as i32;
        let y = (above * 4.0).floor() as i32;
        let from_eave = z.min(depth - 1 - z);
        let gable = l.x < 1.0 || l.x >= (e.x - 1) as f32;
        if y == from_eave {
            let rising = if z < depth / 2 { IVec2::Y } else { IVec2::NEG_Y };
            return Some(Block::new(Material::Planks, Shape::slope(self.dir(rising))));
        }
        if y < from_eave && (y == from_eave - 1 || gable) {
            return Some(Block::solid(Material::Planks));
        }
        Some(Block::AIR)
    }
}

/// Desert villages are built of sandstone.
fn desert_of(material: Material) -> Material {
    match material {
        Material::Cobblestone | Material::Planks | Material::Wood => Material::Sandstone,
        m => m,
    }
}

fn road(desert: bool) -> Material {
    if desert { Material::Sandstone } else { Material::Gravel }
}

pub struct Village {
    pub id: u32,
    /// The middle of the well, on its floor.
    pub center: Vec3,
    pub desert: bool,
    pub buildings: Vec<Building>,
    /// Road rectangles in whole metres, `max` exclusive.
    pub roads: Vec<(IVec2, IVec2)>,
    /// Everything the village covers, with a margin.
    pub bounds: (IVec2, IVec2),
}

impl Village {
    pub fn covers(&self, p: Vec2) -> bool {
        let (lo, hi) = self.bounds;
        p.x >= lo.x as f32 && p.y >= lo.y as f32 && p.x < hi.x as f32 && p.y < hi.y as f32
    }
}

/// Cached village plans by region; planning takes a few dozen height samples.
#[derive(Default)]
pub struct Villages(Mutex<HashMap<IVec2, Option<Arc<Village>>>>);

/// Small deterministic random numbers for laying a village out.
pub(super) struct Rng(pub(super) u32);

impl Rng {
    pub(super) fn next(&mut self) -> u32 {
        self.0 = hash2(IVec2::new(self.0 as i32, 0x5bd1_e995u32 as i32));
        self.0
    }

    pub(super) fn below(&mut self, n: u32) -> u32 {
        self.next() % n.max(1)
    }

    pub(super) fn chance(&mut self, per_mille: u32) -> bool {
        self.below(1000) < per_mille
    }
}

pub(super) fn overlaps(a: (IVec2, IVec2), b: (IVec2, IVec2)) -> bool {
    a.0.x < b.1.x && b.0.x < a.1.x && a.0.y < b.1.y && b.0.y < a.1.y
}

fn rect(a: IVec2, b: IVec2) -> (IVec2, IVec2) {
    (a.min(b), a.max(b) + 1)
}

impl Generator {
    /// The village in a region, if it has one.
    pub fn village(&self, region: IVec2) -> Option<Arc<Village>> {
        if let Some(cached) = self.villages.0.lock().expect("village cache").get(&region) {
            return cached.clone();
        }
        let plan = self.plan_village(region).map(Arc::new);
        self.villages.0.lock().expect("village cache").insert(region, plan.clone());
        plan
    }

    /// Villages that may reach into the area between `lo` and `hi`.
    pub fn villages_near(&self, lo: Vec2, hi: Vec2) -> Vec<Arc<Village>> {
        let reach = REACH as f32 + 8.0;
        let a = ((lo - reach) / REGION).floor().as_ivec2();
        let b = ((hi + reach) / REGION).floor().as_ivec2();
        (a.y..=b.y)
            .flat_map(|z| (a.x..=b.x).map(move |x| IVec2::new(x, z)))
            .filter_map(|r| self.village(r))
            .filter(|v| {
                let (vlo, vhi) = v.bounds;
                vlo.x as f32 <= hi.x && vlo.y as f32 <= hi.y && vhi.x as f32 >= lo.x && vhi.y as f32 >= lo.y
            })
            .collect()
    }

    pub fn in_village(&self, p: Vec2) -> bool {
        self.villages_near(p, p).iter().any(|v| v.covers(p))
    }

    fn plan_village(&self, region: IVec2) -> Option<Village> {
        let id = hash2(region + IVec2::new(77, -313));
        let mut rng = Rng(id);
        if rng.below(1000) >= CHANCE {
            return None;
        }
        let margin = REACH as f32 + 8.0;
        let jitter = |r: &mut Rng| margin + r.below((REGION - 2.0 * margin) as u32) as f32;
        let center = (region.as_vec2() * REGION + Vec2::new(jitter(&mut rng), jitter(&mut rng))).floor();
        let ground = self.height(center.x, center.y);
        let desert = match self.biome(center.x, center.y, ground) {
            Biome::Desert => true,
            Biome::Plains | Biome::Savanna | Biome::Forest => false,
            _ => return None,
        };
        if ground < SEA_LEVEL + 1.5 {
            return None;
        }
        let c = center.as_ivec2();
        let mut taken: Vec<(IVec2, IVec2)> = Vec::new();
        let mut buildings = Vec::new();
        let mut roads = Vec::new();
        let well = self.site(Kind::Well, c - 3, c + 3, IVec2::NEG_Y)?;
        taken.push((well.min - 1, well.max + 1));
        buildings.push(well);

        let mut counts: HashMap<Kind, u32> = HashMap::new();
        for dir in [IVec2::X, IVec2::Y, IVec2::NEG_X, IVec2::NEG_Y] {
            if !rng.chance(880) {
                continue;
            }
            let start = c + dir * 4;
            let length = 16 + rng.below(20) as i32;
            self.road(start, dir, length, &mut rng, &mut taken, &mut roads, &mut buildings, &mut counts, true);
        }
        // A couple of lamps by a well is no village.
        if buildings.iter().filter(|b| b.kind.is_house()).count() < 2 {
            return None;
        }
        let (mut lo, mut hi) = (c - 4, c + 4);
        for (a, b) in roads.iter().copied().chain(buildings.iter().map(|b| (b.min, b.max))) {
            lo = lo.min(a);
            hi = hi.max(b);
        }
        Some(Village {
            id,
            center: Vec3::new(center.x, well.floor as f32, center.y),
            desert,
            buildings,
            roads,
            bounds: (lo - 3, hi + 3),
        })
    }

    /// Lays a road from `start` along `dir` with buildings on both sides, maybe branching once.
    #[allow(clippy::too_many_arguments)]
    fn road(
        &self,
        start: IVec2,
        dir: IVec2,
        length: i32,
        rng: &mut Rng,
        taken: &mut Vec<(IVec2, IVec2)>,
        roads: &mut Vec<(IVec2, IVec2)>,
        buildings: &mut Vec<Building>,
        counts: &mut HashMap<Kind, u32>,
        branch: bool,
    ) {
        let side = dir.perp();
        let end = start + dir * (length - 1);
        let r = rect(start - side * ROAD_HALF, end + side * ROAD_HALF);
        if taken.iter().any(|t| overlaps(*t, r)) {
            return;
        }
        let (lo, hi) = r;
        let dry = [lo, hi - 1, (lo + hi) / 2].iter().all(|p| self.height(p.x as f32, p.y as f32) > SEA_LEVEL + 0.5);
        if !dry {
            return;
        }
        roads.push(r);
        taken.push(r);
        let mut branched = !branch;
        for sign in [1, -1] {
            let mut t = 1;
            while t < length - 2 {
                if !branched && t > length / 3 && rng.chance(450) {
                    branched = true;
                    let from = start + dir * t + side * sign * (ROAD_HALF + 1);
                    let n = 10 + rng.below(12) as i32;
                    self.road(from, side * sign, n, rng, taken, roads, buildings, counts, false);
                    t += ROAD_HALF * 2 + 2;
                    continue;
                }
                let kind = pick(rng, counts);
                let size = kind.size();
                // A metre of verge between the road and the door.
                let near = start + dir * t + side * sign * (ROAD_HALF + 2);
                let far = near + dir * (size.x - 1) + side * sign * (size.y - 1);
                let (min, max) = rect(near, far);
                if t + size.x > length || taken.iter().any(|x| overlaps(*x, (min - 1, max + 1))) {
                    t += 1;
                    continue;
                }
                match self.site(kind, min, max, -side * sign) {
                    Some(b) => {
                        *counts.entry(kind).or_default() += 1;
                        taken.push((min - 1, max + 1));
                        buildings.push(b);
                        t += size.x + 1 + rng.below(2) as i32;
                    }
                    None => t += 2,
                }
            }
        }
        // A lamp at the far end.
        let lamp = end + dir * 2;
        if !taken.iter().any(|x| overlaps(*x, (lamp, lamp + 1)))
            && let Some(b) = self.site(Kind::Lamp, lamp, lamp + 1, dir)
        {
            taken.push((lamp - 1, lamp + 2));
            buildings.push(b);
        }
    }

    /// A building on its footprint, if the ground there is fit for it.
    fn site(&self, kind: Kind, min: IVec2, max: IVec2, front: IVec2) -> Option<Building> {
        let (a, b) = (min.as_vec2(), max.as_vec2());
        let heights = [a, Vec2::new(b.x, a.y), Vec2::new(a.x, b.y), b, (a + b) / 2.0].map(|p| self.height(p.x, p.y));
        let (lo, hi) = heights.iter().fold((f32::MAX, f32::MIN), |(l, h), v| (l.min(*v), h.max(*v)));
        if hi - lo > 3.0 || lo < SEA_LEVEL + 0.5 {
            return None;
        }
        let floor = (heights.iter().sum::<f32>() / heights.len() as f32).round() as i32;
        Some(Building { kind, min, max, floor, front })
    }

    /// Builds whatever villages reach into an n³ region of cells: roads first, then buildings.
    pub(super) fn build_villages(&self, out: &mut [Block], min: Vec3, cell: f32, n: usize) {
        let max = min + Vec3::splat(cell * n as f32);
        for village in self.villages_near(Vec2::new(min.x, min.z), Vec2::new(max.x, max.z)) {
            let paving = road(village.desert);
            for &(lo, hi) in &village.roads {
                self.each_cell(min, cell, n, (lo.as_vec2(), hi.as_vec2()), (f32::MIN, f32::MAX), |p, i| {
                    if !out[i].is_air() && p.y + cell * 0.5 > self.height(p.x, p.z) - 0.5 {
                        out[i].material = paving;
                    }
                });
            }
            for b in &village.buildings {
                let floor = b.floor as f32;
                let heights = (floor - FOUNDATION as f32, floor + b.kind.top() as f32 + 1.0);
                self.each_cell(min, cell, n, (b.min.as_vec2(), b.max.as_vec2()), heights, |p, i| {
                    if let Some(block) = b.block(village.desert, p) {
                        out[i] = block;
                    }
                });
            }
        }
    }

    /// Calls `f` with the centre and index of every cell of the region within the bounds.
    fn each_cell(
        &self,
        min: Vec3,
        cell: f32,
        n: usize,
        (lo, hi): (Vec2, Vec2),
        (bottom, top): (f32, f32),
        mut f: impl FnMut(Vec3, usize),
    ) {
        let first = ((Vec3::new(lo.x, bottom.max(min.y - 1.0), lo.y) - min) / cell).floor().as_ivec3().max(IVec3::ZERO);
        let last = ((Vec3::new(hi.x, top.min(min.y + cell * n as f32 + 1.0), hi.y) - min) / cell)
            .ceil()
            .as_ivec3()
            .min(IVec3::splat(n as i32));
        for z in first.z..last.z {
            for y in first.y..last.y {
                for x in first.x..last.x {
                    let p = min + (Vec3::new(x as f32, y as f32, z as f32) + 0.5) * cell;
                    if p.x >= lo.x && p.x < hi.x && p.z >= lo.y && p.z < hi.y && p.y >= bottom && p.y < top {
                        f(p, x as usize + n * (y as usize + n * z as usize));
                    }
                }
            }
        }
    }
}

/// The next building along a road, by weight, each kind up to its limit.
fn pick(rng: &mut Rng, counts: &HashMap<Kind, u32>) -> Kind {
    const TABLE: [(Kind, u32, u32); 9] = [
        (Kind::SmallHouse, 4, 4),
        (Kind::Hut, 3, 5),
        (Kind::LargeHouse, 2, 2),
        (Kind::Library, 2, 1),
        (Kind::Smithy, 2, 1),
        (Kind::Butcher, 2, 1),
        (Kind::Church, 2, 1),
        (Kind::Farm, 3, 4),
        (Kind::BigFarm, 2, 2),
    ];
    let open: Vec<_> = TABLE.iter().filter(|(k, _, most)| counts.get(k).copied().unwrap_or(0) < *most).collect();
    if open.is_empty() {
        return Kind::Hut;
    }
    let total: u32 = open.iter().map(|(_, w, _)| w).sum();
    let mut roll = rng.below(total);
    for (kind, weight, _) in &open {
        if roll < *weight {
            return *kind;
        }
        roll -= weight;
    }
    Kind::Hut
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some_village(g: &Generator) -> Arc<Village> {
        (-12..12)
            .flat_map(|x| (-12..12).map(move |z| IVec2::new(x, z)))
            .find_map(|r| g.village(r))
            .expect("a village somewhere")
    }

    #[test]
    fn villages_have_a_well_roads_and_houses() {
        let g = Generator::new(1337);
        let v = some_village(&g);
        assert_eq!(v.buildings[0].kind, Kind::Well);
        assert!(!v.roads.is_empty());
        assert!(v.buildings.iter().any(|b| b.kind.is_house()));
        for (i, a) in v.buildings.iter().enumerate() {
            for b in &v.buildings[i + 1..] {
                assert!(!overlaps((a.min, a.max), (b.min, b.max)), "{a:?} overlaps {b:?}");
            }
        }
    }

    #[test]
    fn local_and_world_agree_for_every_facing() {
        for front in [IVec2::X, IVec2::Y, IVec2::NEG_X, IVec2::NEG_Y] {
            let b =
                Building { kind: Kind::LargeHouse, min: IVec2::new(10, 20), max: IVec2::new(17, 29), floor: 5, front };
            let p = Vec2::new(12.3, 27.6);
            assert!((b.to_world(b.to_local(p)) - p).length() < 1e-4);
            let l = b.to_local(Vec2::new(b.min.x as f32 + 0.5, b.min.y as f32 + 0.5));
            assert!(l.x > 0.0 && l.y > 0.0 && l.x < b.width() as f32 && l.y < b.depth() as f32);
            // The door side faces the road: just outside it is in front.
            let door = b.door();
            assert!(b.to_local(Vec2::new(door.x, door.z)).y < 0.0);
        }
    }

    #[test]
    fn houses_are_generated_with_doors() {
        let g = Generator::new(1337);
        let v = some_village(&g);
        let house = v.buildings.iter().find(|b| b.kind == Kind::SmallHouse || b.kind == Kind::LargeHouse);
        let Some(house) = house else { return };
        let wall = house.at(Vec2::new(0.5, 0.5), 1.5);
        assert!(!house.block(v.desert, wall).unwrap().is_air(), "corner is solid");
        let door = house.at(Vec2::new(house.width() as f32 / 2.0, 0.5), 0.5);
        assert!(house.block(v.desert, door).unwrap().is_air(), "doorway is open");
        let blocks = g.sample(house.at(Vec2::ZERO, -1.0).floor(), 0.25, 32, false);
        assert!(blocks.iter().any(|b| b.material == Material::Planks || b.material == Material::Sandstone));
    }

    #[test]
    fn seed_1337_has_villages_by_the_spawn_and_they_are_built() {
        let g = Generator::new(1337);
        let near = g.villages_near(Vec2::splat(-250.0), Vec2::splat(250.0));
        assert!(!near.is_empty(), "no village near the origin");
        let built = near.iter().any(|v| {
            v.buildings.iter().filter(|b| b.kind.is_house()).any(|house| {
                let blocks = g.sample(house.at(Vec2::ZERO, -1.0).floor(), 0.25, 32, false);
                blocks.iter().any(|b| matches!(b.material, Material::Planks | Material::Sandstone))
            })
        });
        assert!(built, "no house has planks in the sampled terrain");
    }
}
#[cfg(test)]
mod print_villages {
    use super::*;
    #[test]
    fn print() {
        let g = Generator::new(1337);
        for x in -3..3 {
            for z in -3..3 {
                if let Some(v) = g.village(IVec2::new(x, z)) {
                    let kinds: Vec<_> = v.buildings.iter().map(|b| b.kind).collect();
                    println!("VILLAGE {} desert={} {:?}", v.center, v.desert, kinds);
                }
            }
        }
    }
}
