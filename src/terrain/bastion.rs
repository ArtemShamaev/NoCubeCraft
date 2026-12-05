//! Bastion remnants: ruined castles of blackstone with gilded veins, a great keep with a vault of
//! gold, halls and watch posts joined by bridges over the lava. Like fortresses they are planned
//! once per region, cached, and drawn into the blocks of whatever area is asked for.

use std::sync::Arc;

use bevy::math::{IVec2, Vec2, Vec3};

use super::{
    blocks::{Block, Material},
    decor::paint,
    fortress::{Rng, overlaps},
    generator::{hash2, hash3, value_noise},
    nether::{NETHER_BOTTOM, Nether},
};

/// At most one bastion per square this wide.
pub const REGION: f32 = 600.0;
const CHANCE: u32 = 40;
/// No piece reaches further than this from the keep.
const REACH: i32 = 100;
/// Pillars end this far above the bottom of the Nether, inside the lava.
const PILLAR_BASE: f32 = NETHER_BOTTOM + 22.0;
/// Height of one storey, floor slab included.
const STOREY: i32 = 6;
/// Pieces need this many metres of margin around them.
const GAP: i32 = 3;
/// A flight of stairs climbs one storey over this many metres.
const STAIR_RUN: f32 = 12.0;
const SIDES: [IVec2; 4] = [IVec2::X, IVec2::Y, IVec2::NEG_X, IVec2::NEG_Y];

/// A walled building of one or more storeys: the keep, or a hall.
#[derive(Clone, Copy, Debug)]
pub struct Wing {
    /// Footprint in whole metres, `max` exclusive; always an odd width so doors centre.
    pub min: IVec2,
    pub max: IVec2,
    /// Height of the ground floor's top.
    pub y: i32,
    pub storeys: i32,
    /// Openings in the ground storey, indexed like `SIDES`.
    doors: [bool; 4],
    /// Whether stairs climb through the storeys.
    stairs: bool,
    /// Whether a vault of gold fills the back of the ground floor.
    vault: bool,
    seed: u32,
    /// How broken the walls are, 0 to 1.
    ruin: f32,
}

/// A walkway three metres wide, with low walls.
#[derive(Clone, Copy, Debug)]
pub struct Span {
    pub min: IVec2,
    pub max: IVec2,
    pub y: i32,
    /// Which way it runs, from the piece it starts at.
    pub dir: IVec2,
    seed: u32,
    ruin: f32,
}

#[derive(Clone, Copy, Debug)]
pub enum Piece {
    Wing(Wing),
    Span(Span),
}

impl Piece {
    pub fn rect(&self) -> (IVec2, IVec2) {
        match self {
            Piece::Wing(w) => (w.min, w.max),
            Piece::Span(s) => (s.min, s.max),
        }
    }

    fn bounds(&self) -> (Vec3, Vec3) {
        let (min, max) = self.rect();
        let top = match self {
            Piece::Wing(w) => w.y + STOREY * w.storeys + 3,
            Piece::Span(s) => s.y + 5,
        };
        (Vec3::new(min.x as f32, PILLAR_BASE, min.y as f32), Vec3::new(max.x as f32, top as f32, max.y as f32))
    }

    fn block(&self, p: Vec3) -> Option<Block> {
        match self {
            Piece::Wing(w) => w.block(p),
            Piece::Span(s) => s.block(p),
        }
    }
}

fn put(material: Material) -> Option<Block> {
    Some(Block::solid(material))
}

/// Blackstone as the masons laid it: bricks, weathered to plain stone in patches several metres
/// across, with the odd gilded block among them.
fn masonry(p: Vec3, seed: u32, gilded: f32) -> Material {
    if hash3(p.floor().as_ivec3(), seed) < gilded {
        Material::GildedBlackstone
    } else if value_noise(p / 4.0, seed ^ 0x3a7) > 0.9 {
        Material::Blackstone
    } else {
        Material::BlackstoneBricks
    }
}

/// Where the rubble is: slow noise makes whole chunks of wall vanish, and a per-cell chew
/// ragged their edges. Higher up there is less left.
fn crumbled(p: Vec3, seed: u32, ruin: f32, height: f32) -> bool {
    let big = value_noise(p / Vec3::new(3.0, 2.5, 3.0), seed);
    let chew = hash3((p * 4.0).floor().as_ivec3(), seed ^ 0x77) * 0.25;
    big + chew > 1.15 - ruin * (0.45 + height)
}

impl Wing {
    fn size(&self) -> (f32, f32) {
        ((self.max.x - self.min.x) as f32, (self.max.y - self.min.y) as f32)
    }

    fn height(&self) -> f32 {
        (STOREY * self.storeys) as f32
    }

    /// Where a flight of stairs from this storey to the next lies: the distance up the run, if
    /// the point is on it. They zigzag: east along the south wall, west along the north, and so on.
    fn stair(&self, level: i32, rel: Vec2) -> Option<f32> {
        let (w, d) = self.size();
        let (along, across) = if level % 2 == 0 { (rel.x - 1.0, rel.y) } else { (w - 1.0 - rel.x, d - rel.y) };
        (self.stairs && (0.0..STAIR_RUN).contains(&along) && (1.0..4.0).contains(&across)).then_some(along)
    }

    /// The vault's parts at a metre of the ground floor: its wall, its door, or its inside.
    fn vault_at(&self, ix: i32, iz: i32) -> Option<Vault> {
        let (w, d) = self.size();
        let (cx, d) = (w as i32 / 2, d as i32);
        if !self.vault || iz < d - 8 || (ix - cx).abs() > 5 {
            return None;
        }
        Some(if iz == d - 8 {
            if (ix - cx).abs() <= 1 { Vault::Door } else { Vault::Wall }
        } else if (ix - cx).abs() == 5 {
            Vault::Wall
        } else {
            Vault::Inside
        })
    }

    fn block(&self, p: Vec3) -> Option<Block> {
        let rel = Vec2::new(p.x - self.min.x as f32, p.z - self.min.y as f32);
        let (w, d) = self.size();
        let dy = p.y - self.y as f32;
        let top = self.height();
        if rel.x < 0.0 || rel.y < 0.0 || rel.x >= w || rel.y >= d || p.y < PILLAR_BASE || dy >= top + 3.0 {
            return None;
        }
        let air = Some(Block::AIR);
        let (ix, iz) = (rel.x.floor() as i32, rel.y.floor() as i32);
        let ring = ix == 0 || iz == 0 || ix == w as i32 - 1 || iz == d as i32 - 1;
        // Under the floor: a slab on stilts.
        if dy < -2.0 {
            let post = |i: i32, n: f32| i % 6 < 2 || i >= n as i32 - 2;
            return (post(ix, w) && post(iz, d)).then(|| Block::solid(Material::Blackstone));
        }
        if dy < 0.0 {
            return put(Material::BlackstoneBricks);
        }
        let level = (dy / STOREY as f32).floor() as i32;
        let local = dy - (level * STOREY) as f32;
        // The battlements, and open sky above them.
        if level >= self.storeys {
            let along = if ix == 0 || ix == w as i32 - 1 { iz } else { ix };
            let merlon = ring && local < 1.0 && level == self.storeys && along % 2 == 0;
            return if merlon && !crumbled(p, self.seed, self.ruin, 1.0) {
                put(masonry(p, self.seed, 0.03))
            } else {
                air
            };
        }
        // The vault, its walls and the ceiling over it stay whole.
        let vault = if level == 0 { self.vault_at(ix, iz) } else { None };
        let ruined =
            |weight: f32| vault.is_none() && crumbled(p, self.seed, self.ruin * weight, (dy / top).clamp(0.0, 1.0));
        if let Some(along) = self.stair(level, rel) {
            if local < 0.25 * ((along * 2.0).floor() + 1.0) {
                return put(Material::Blackstone);
            }
            // The ceiling over the upper half of a flight is open.
            if local >= 5.0 && along >= 5.0 {
                return air;
            }
        }
        let slab = local >= 5.0;
        if ring {
            if slab {
                return if ruined(0.8) { air } else { put(masonry(p, self.seed, 0.03)) };
            }
            let side_along = if ix == 0 || ix == w as i32 - 1 { rel.y } else { rel.x };
            let len = if ix == 0 || ix == w as i32 - 1 { d } else { w };
            // Doors at the bridge ends, narrow windows between.
            let door = |i: usize, a: f32| self.doors[i] && level == 0 && (a - len / 2.0).abs() < 1.5 && local < 4.0;
            let opening = (ix == w as i32 - 1 && door(0, rel.y))
                || (iz == d as i32 - 1 && door(1, rel.x))
                || (ix == 0 && door(2, rel.y))
                || (iz == 0 && door(3, rel.x));
            let slit = (1.5..3.5).contains(&local)
                && (2.0..len - 2.0).contains(&side_along)
                && (2.0..3.0).contains(&(side_along % 4.0));
            if opening || slit || ruined(1.0) {
                return air;
            }
            // The ground course is plain stone; a few gilded blocks crown each storey.
            if level == 0 && local < 1.0 {
                return put(Material::Blackstone);
            }
            let gilded = if (4.0..5.0).contains(&local) { 0.12 } else { 0.03 };
            return put(masonry(p, self.seed, gilded));
        }
        if slab {
            if self.lamp(ix, iz) {
                return put(Material::Shroomlight);
            }
            return if ruined(0.9) { air } else { put(masonry(p, self.seed, 0.03)) };
        }
        match vault {
            Some(Vault::Wall) if local < 5.0 => return put(masonry(p, self.seed, 0.03)),
            Some(Vault::Door) if local >= 4.0 => return put(masonry(p, self.seed, 0.03)),
            Some(Vault::Inside) => return self.hoard(ix, iz, local),
            _ => {}
        }
        if self.column(ix, iz) {
            return if ruined(0.5) { air } else { put(Material::BlackstoneBricks) };
        }
        air
    }

    /// Pillars holding up the ceilings of broad rooms.
    fn column(&self, ix: i32, iz: i32) -> bool {
        let (w, d) = self.size();
        let (cx, cz) = (w as i32 / 2, d as i32 / 2 - 1);
        w >= 11.0 && iz == cz && (ix - cx).abs() == 3 && self.vault_at(ix, iz).is_none()
    }

    /// A lamp of shroomlight set into the ceiling over each pillar and over the hoard.
    fn lamp(&self, ix: i32, iz: i32) -> bool {
        let (w, d) = self.size();
        let (cx, d) = (w as i32 / 2, d as i32);
        self.column(ix, iz) || (self.vault && iz == d - 5 && (ix - cx).abs() == 3)
    }

    /// The vault's treasures: a dais with a heap of gold blocks, and gold standing along the back.
    fn hoard(&self, ix: i32, iz: i32, local: f32) -> Option<Block> {
        let (w, d) = self.size();
        let (dx, dz) = (ix - w as i32 / 2, iz - (d as i32 - 5));
        let gold = Block::solid(Material::GoldBlock);
        if dx.abs() <= 1 && dz.abs() <= 1 {
            if local < 0.5 {
                return put(Material::BlackstoneBricks);
            }
            let height = if dx == 0 && dz == 0 {
                1.5
            } else if dx.abs() + dz.abs() == 1 {
                1.0
            } else {
                0.5
            };
            return Some(if local < height { gold } else { Block::AIR });
        }
        if iz == d as i32 - 2 && dx % 2 != 0 && dx.abs() <= 3 {
            return Some(if local < 1.0 { gold } else { Block::AIR });
        }
        Some(Block::AIR)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Vault {
    Wall,
    Door,
    Inside,
}

impl Span {
    fn block(&self, p: Vec3) -> Option<Block> {
        let (w, d) = ((self.max.x - self.min.x) as f32, (self.max.y - self.min.y) as f32);
        let rel = Vec2::new(p.x - self.min.x as f32, p.z - self.min.y as f32);
        let dy = p.y - self.y as f32;
        if rel.x < 0.0 || rel.y < 0.0 || rel.x >= w || rel.y >= d || p.y < PILLAR_BASE || dy >= 5.0 {
            return None;
        }
        let along_x = self.dir.x != 0;
        let (a, v, len) = if along_x { (rel.x, rel.y, w) } else { (rel.y, rel.x, d) };
        let forward = if along_x { self.dir.x > 0 } else { self.dir.y > 0 };
        let u = if forward { a } else { len - a };
        let edge = v < 0.5 || v >= 2.5;
        if dy < -1.0 {
            let pillar = (0.75..2.25).contains(&v) && (u % 10.0 - 5.0).abs() < 1.0;
            let beam = dy >= -2.0 && edge;
            return (pillar || beam).then(|| Block::solid(Material::Blackstone));
        }
        if dy < 0.0 {
            // The deck's edges are bitten away here and there; its middle holds.
            let bitten = edge && crumbled(p, self.seed, self.ruin, 0.5);
            return if bitten { Some(Block::AIR) } else { put(masonry(p, self.seed, 0.03)) };
        }
        let rail = edge && dy < 1.0;
        let post = edge && u % 4.0 < 1.0 && dy < 2.0;
        let whole = (rail || post) && !crumbled(p, self.seed, self.ruin, 0.9);
        if whole { put(masonry(p, self.seed, 0.03)) } else { Some(Block::AIR) }
    }
}

pub struct Bastion {
    pub id: u32,
    /// The middle of the keep, on its floor.
    pub center: Vec3,
    pub pieces: Vec<Piece>,
    /// Everything the bastion covers, with a margin.
    pub bounds: (IVec2, IVec2),
    /// Where chests stand, on the floor; the first few are in the vault.
    pub chests: Vec<Vec3>,
    /// Where gold is heaped, for the brutes that guard it.
    pub vault: Vec<Vec3>,
    /// Posts for piglins on the floors and bridges.
    pub guards: Vec<Vec3>,
}

impl Bastion {
    /// Whether a point is within `margin` metres of one of the pieces.
    pub fn near(&self, p: Vec2, margin: f32) -> bool {
        self.pieces.iter().any(|q| {
            let (lo, hi) = q.rect();
            p.x >= lo.x as f32 - margin
                && p.y >= lo.y as f32 - margin
                && p.x < hi.x as f32 + margin
                && p.y < hi.y as f32 + margin
        })
    }
}

struct Plan {
    pieces: Vec<Piece>,
    rng: Rng,
    y: i32,
    center: IVec2,
    seed: u32,
    ruin: f32,
    /// Fortresses' ground, to be kept clear of.
    avoid: Vec<(IVec2, IVec2)>,
}

impl Plan {
    fn free(&self, min: IVec2, max: IVec2, parent: usize) -> bool {
        let wanted = (min - GAP, max + GAP);
        let inside = (min - self.center).abs().max_element() < REACH && (max - self.center).abs().max_element() < REACH;
        inside
            && self.avoid.iter().all(|f| !overlaps(*f, wanted))
            && self.pieces.iter().enumerate().all(|(i, p)| i == parent || !overlaps(p.rect(), wanted))
    }

    /// A bridge from side `dir` of the wing `from`, ending in a new hall; then on from there.
    fn extend(&mut self, from: usize, dir: IVec2, depth: u32) {
        let Piece::Wing(room) = self.pieces[from] else { return };
        let side = SIDES.iter().position(|s| *s == dir).expect("a side");
        let mid = (room.min + room.max) / 2;
        let length = 10 + self.rng.below(13) as i32;
        let edge = if dir.x != 0 {
            if dir.x > 0 { room.max.x } else { room.min.x }
        } else if dir.y > 0 {
            room.max.y
        } else {
            room.min.y
        };
        let forward = dir.x + dir.y > 0;
        let span = |start: i32, len: i32| if forward { (start, start + len) } else { (start - len, start) };
        let rect = |along: (i32, i32), across: (i32, i32)| {
            if dir.x != 0 {
                (IVec2::new(along.0, across.0), IVec2::new(along.1, across.1))
            } else {
                (IVec2::new(across.0, along.0), IVec2::new(across.1, along.1))
            }
        };
        let centre = if dir.x != 0 { mid.y } else { mid.x };
        let (a, b) = span(edge, length);
        let (bmin, bmax) = rect((a, b), (centre - 1, centre + 2));
        // The hall at the far end: odd sides, so the door meets the bridge squarely.
        let (mut len_here, mut wid_here) = (9 + 2 * self.rng.below(3) as i32, 9 + 2 * self.rng.below(3) as i32);
        // A big hall has two storeys; the stairs run east to west, so that side must be long,
        // and they climb from the south wall, so the door may not be there.
        let entry = (side + 2) % 4;
        let tall = entry != 3 && self.rng.chance(25);
        if tall {
            *(if dir.x != 0 { &mut len_here } else { &mut wid_here }) = 15;
        }
        let end_edge = if forward { b } else { a };
        let (c, d) = span(end_edge, len_here);
        let (rmin, rmax) = rect((c, d), (centre - wid_here / 2, centre - wid_here / 2 + wid_here));
        if !self.free(bmin, bmax, from) || !self.free(rmin, rmax, from) {
            return;
        }
        if let Piece::Wing(w) = &mut self.pieces[from] {
            w.doors[side] = true;
        }
        let seed = self.seed ^ (self.pieces.len() as u32 * 0x9e37);
        self.pieces.push(Piece::Span(Span { min: bmin, max: bmax, y: self.y, dir, seed, ruin: self.ruin }));
        let mut doors = [false; 4];
        doors[entry] = true;
        let storeys = if tall { 2 } else { 1 };
        self.pieces.push(Piece::Wing(Wing {
            min: rmin,
            max: rmax,
            y: self.y,
            storeys,
            doors,
            stairs: storeys > 1,
            vault: false,
            seed: seed ^ 0x5151,
            ruin: self.ruin,
        }));
        let index = self.pieces.len() - 1;
        if depth >= 2 {
            return;
        }
        for (i, next) in SIDES.iter().enumerate() {
            if i != entry && !(tall && i == 3) && self.rng.chance(35) {
                self.extend(index, *next, depth + 1);
            }
        }
    }
}

impl Nether {
    /// The bastion in a region, if it has one.
    pub fn bastion(&self, region: IVec2) -> Option<Arc<Bastion>> {
        if let Some(cached) = self.bastions.lock().expect("bastion cache").get(&region) {
            return cached.clone();
        }
        let plan = plan(self, region).map(Arc::new);
        self.bastions.lock().expect("bastion cache").insert(region, plan.clone());
        plan
    }

    /// Bastions that may reach into the area between `lo` and `hi`.
    pub fn bastions_near(&self, lo: Vec2, hi: Vec2) -> Vec<Arc<Bastion>> {
        let reach = REACH as f32 + 16.0;
        let a = ((lo - reach) / REGION).floor().as_ivec2();
        let b = ((hi + reach) / REGION).floor().as_ivec2();
        (a.y..=b.y)
            .flat_map(|z| (a.x..=b.x).map(move |x| IVec2::new(x, z)))
            .filter_map(|r| self.bastion(r))
            .filter(|f| {
                let (flo, fhi) = f.bounds;
                flo.x as f32 <= hi.x && flo.y as f32 <= hi.y && fhi.x as f32 >= lo.x && fhi.y as f32 >= lo.y
            })
            .collect()
    }

    /// Whether a column is in or right beside a bastion.
    pub fn in_bastion(&self, p: Vec2) -> bool {
        self.bastions_near(p, p).iter().any(|b| b.near(p, 6.0))
    }

    /// Draws the bastions that reach into an n³ region of cells.
    pub(super) fn build_bastions(&self, out: &mut [Block], min: Vec3, cell: f32, n: usize) {
        let max = min + Vec3::splat(cell * n as f32);
        for bastion in self.bastions_near(Vec2::new(min.x, min.z), Vec2::new(max.x, max.z)) {
            for piece in &bastion.pieces {
                let (lo, hi) = piece.bounds();
                paint(out, min, cell, n, lo, hi, |p, _| piece.block(p));
            }
        }
    }
}

fn plan(nether: &Nether, region: IVec2) -> Option<Bastion> {
    let id = hash2(region + IVec2::new(577, -613));
    let mut rng = Rng(id);
    if !rng.chance(CHANCE) {
        return None;
    }
    let margin = REACH + 10;
    let span = (REGION as i32 - 2 * margin).max(1) as u32;
    let c = region * REGION as i32 + IVec2::new(margin + rng.below(span) as i32, margin + rng.below(span) as i32);
    let y = NETHER_BOTTOM as i32 + 36 + rng.below(5) as i32;
    let ruin = 0.3 + rng.below(30) as f32 / 100.0;
    let (kw, kd) = (15 + 2 * rng.below(3) as i32, 17 + 2 * rng.below(3) as i32);
    let storeys = 2 + rng.below(2) as i32;
    let min = c - IVec2::new(kw / 2, kd / 2);
    let keep = Wing {
        min,
        max: min + IVec2::new(kw, kd),
        y,
        storeys,
        doors: [false; 4],
        stairs: true,
        vault: true,
        seed: id,
        ruin,
    };
    // Fortresses keep their ground: a bastion that would touch one is not built.
    let reach = Vec2::splat(REACH as f32 + 16.0);
    let avoid = nether
        .fortresses_near(c.as_vec2() - reach, c.as_vec2() + reach)
        .iter()
        .map(|f| (f.bounds.0 - 12, f.bounds.1 + 12))
        .collect();
    let mut plan = Plan { pieces: vec![Piece::Wing(keep)], rng, y, center: c, seed: id, ruin, avoid };
    if plan.avoid.iter().any(|f| overlaps(*f, (keep.min - GAP, keep.max + GAP))) {
        return None;
    }
    // Nothing is built against the keep's north (+Z) wall, where the vault lies, or its south
    // wall, where the stairs climb.
    let first = plan.rng.below(4) as usize;
    for k in 0..4 {
        let i = (first + k) % 4;
        if i == 1 || i == 3 {
            continue;
        }
        if plan.pieces.len() == 1 || plan.rng.chance(60) {
            plan.extend(0, SIDES[i], 1);
        }
    }
    let (mut lo, mut hi) = (c, c);
    for p in &plan.pieces {
        let (a, b) = p.rect();
        lo = lo.min(a);
        hi = hi.max(b);
    }
    let (mut chests, mut vault, mut guards) = (Vec::new(), Vec::new(), Vec::new());
    let floor = y as f32;
    let at = |w: &Wing, x: f32, z: f32| Vec3::new(w.min.x as f32 + x, floor, w.min.y as f32 + z);
    for (i, p) in plan.pieces.iter().enumerate() {
        match p {
            Piece::Wing(w) if i == 0 => {
                let (cx, d) = (kw as f32 / 2.0, kd as f32);
                for dx in [-4.0, 4.0] {
                    chests.push(at(w, cx + dx, d - 2.5));
                    chests.push(at(w, cx + dx, d - 6.5));
                }
                vault.push(at(w, cx - 2.5, d - 3.5));
                vault.push(at(w, cx + 2.5, d - 3.5));
                guards.push(at(w, cx - 3.0, 4.5));
                guards.push(at(w, cx + 3.0, 4.5));
            }
            Piece::Wing(w) => {
                let (s, d) = w.size();
                if plan.rng.chance(70) {
                    chests.push(at(w, s / 2.0, d - 1.5));
                }
                guards.push(at(w, s / 2.0, d / 2.0));
            }
            Piece::Span(s) if plan.rng.chance(50) => {
                let m = (s.min + s.max).as_vec2() / 2.0;
                guards.push(Vec3::new(m.x, floor, m.y));
            }
            Piece::Span(_) => {}
        }
    }
    Some(Bastion {
        id,
        center: Vec3::new(c.x as f32 + 0.5, floor, c.y as f32 + 0.5),
        pieces: plan.pieces,
        bounds: (lo - 3, hi + 3),
        chests,
        vault,
        guards,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn regions(range: i32) -> impl Iterator<Item = IVec2> {
        (-range..range).flat_map(move |x| (-range..range).map(move |z| IVec2::new(x, z)))
    }

    fn some_bastion(n: &Nether) -> Arc<Bastion> {
        regions(6).find_map(|r| n.bastion(r)).expect("a bastion somewhere")
    }

    #[test]
    fn bastions_are_deterministic_whole_and_clear_of_fortresses() {
        let n = Nether::new(1337);
        let b = some_bastion(&n);
        assert!(b.pieces.iter().any(|p| matches!(p, Piece::Span(_))));
        assert!(b.pieces.iter().filter(|p| matches!(p, Piece::Wing(_))).count() >= 2);
        assert!(b.chests.len() >= 4 && !b.vault.is_empty() && !b.guards.is_empty());
        let again = some_bastion(&Nether::new(1337));
        assert_eq!((b.id, b.pieces.len(), b.center), (again.id, again.pieces.len(), again.center));
        for (i, a) in b.pieces.iter().enumerate() {
            for c in &b.pieces[i + 1..] {
                // Bridges touch their rooms; rooms may not meet.
                if matches!((a, c), (Piece::Wing(_), Piece::Wing(_))) {
                    assert!(!overlaps(a.rect(), c.rect()), "{a:?} overlaps {c:?}");
                }
            }
        }
        for region in regions(6) {
            let Some(b) = n.bastion(region) else { continue };
            let (lo, hi) = (b.bounds.0.as_vec2(), b.bounds.1.as_vec2());
            for f in n.fortresses_near(lo, hi) {
                assert!(!overlaps(f.bounds, b.bounds), "bastion at {} meets a fortress", b.center);
            }
        }
    }

    #[test]
    fn bastions_are_rarer_than_fortresses() {
        let n = Nether::new(1337);
        let bastions = regions(12).filter(|r| n.bastion(*r).is_some()).count();
        let fortresses = regions(12).filter(|r| n.fortress(*r).is_some()).count();
        assert!(bastions > 0);
        // Per square metre: each count over the area its regions cover.
        let per_area = |count: usize, region: f32| count as f32 / (region * region);
        assert!(
            per_area(bastions, REGION) < per_area(fortresses, super::super::fortress::REGION),
            "{bastions} bastions, {fortresses} fortresses"
        );
    }

    #[test]
    fn a_bastion_is_blackstone_with_gold_and_the_region_agrees_with_one_cell() {
        let n = Nether::new(1337);
        let b = some_bastion(&n);
        let Piece::Wing(keep) = b.pieces[0] else { panic!("the keep comes first") };
        let min = Vec3::new(keep.min.x as f32, keep.y as f32 - 2.0, keep.min.y as f32);
        let mut seen = std::collections::HashSet::new();
        // The keep is wide: look at it in 16 m cubes.
        for (dx, dz) in [(0.0, 0.0), (16.0, 0.0), (0.0, 16.0), (16.0, 16.0)] {
            for dy in [0.0, 16.0] {
                let origin = min + Vec3::new(dx, dy, dz);
                let blocks = n.sample(origin, 0.25, 64);
                seen.extend(blocks.iter().map(|b| b.material));
                for (i, expected) in blocks.iter().enumerate().step_by(4099) {
                    let cell = bevy::math::IVec3::new((i % 64) as i32, (i / 64 % 64) as i32, (i / 4096) as i32);
                    assert_eq!(n.sample(origin + cell.as_vec3() * 0.25, 0.25, 1)[0], *expected, "cell {cell}");
                }
            }
        }
        for m in [Material::BlackstoneBricks, Material::GildedBlackstone, Material::GoldBlock, Material::Shroomlight] {
            assert!(seen.contains(&m), "no {m:?} in the keep");
        }
    }

    #[test]
    fn every_door_opens_onto_clear_floor() {
        let n = Nether::new(1337);
        let mut doors = 0;
        for region in regions(8) {
            let Some(b) = n.bastion(region) else { continue };
            for piece in &b.pieces {
                let Piece::Wing(w) = piece else { continue };
                let (sx, sz) = w.size();
                assert!(!w.stairs || !w.doors[3], "a door under the stairs at {:?}", w.min);
                for side in (0..4).filter(|i| w.doors[*i]) {
                    doors += 1;
                    let (mid_x, mid_z) = (sx / 2.0, sz / 2.0);
                    // On the wall, and one, two and three metres inside it.
                    for inside in [0.5, 1.5, 2.5, 3.5] {
                        let (x, z) = match side {
                            0 => (sx - inside, mid_z),
                            1 => (mid_x, sz - inside),
                            2 => (inside, mid_z),
                            _ => (mid_x, inside),
                        };
                        for up in [0.125, 1.0, 3.0] {
                            let p = Vec3::new(w.min.x as f32 + x, w.y as f32 + up, w.min.y as f32 + z);
                            let block = w.block(p).expect("inside the wing");
                            assert!(block.is_air(), "{block:?} blocks the door {side} at {p}");
                        }
                    }
                }
            }
        }
        assert!(doors > 0);
    }

    #[test]
    fn the_vault_has_a_door_and_gold_behind_it() {
        let n = Nether::new(1337);
        let b = some_bastion(&n);
        let Piece::Wing(keep) = b.pieces[0] else { panic!("the keep comes first") };
        let (sx, sz) = keep.size();
        // Through the partition, and into the vault.
        for z in [sz - 9.5, sz - 8.5, sz - 7.5, sz - 6.5] {
            for up in [0.125, 1.0, 3.0] {
                let p = Vec3::new(keep.min.x as f32 + sx / 2.0, keep.y as f32 + up, keep.min.y as f32 + z);
                let block = keep.block(p).expect("inside the keep");
                assert!(block.is_air(), "{block:?} in the way of the vault at {p}");
            }
        }
        let heap = Vec3::new(keep.min.x as f32 + sx / 2.0, keep.y as f32 + 1.0, keep.min.y as f32 + sz - 4.5);
        assert_eq!(keep.block(heap).map(|b| b.material), Some(Material::GoldBlock));
    }
}
