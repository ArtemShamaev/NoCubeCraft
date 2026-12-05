//! Nether fortresses: halls, platforms, covered corridors and open bridges of nether brick,
//! hung over the lava on pillars. Like villages they are planned once per region, cached, and
//! drawn into the blocks of whatever area is asked for.

use std::sync::Arc;

use bevy::math::{IVec2, Vec2, Vec3};

use super::{
    blocks::{Block, Material},
    decor::paint,
    generator::hash2,
    nether::{NETHER_BOTTOM, Nether},
};

/// At most one fortress per square this wide.
pub const REGION: f32 = 400.0;
const CHANCE: u32 = 700;
/// No piece reaches further than this from the first hall.
const REACH: i32 = 140;
/// Pillars end this far above the bottom of the Nether, inside the lava.
const PILLAR_BASE: f32 = NETHER_BOTTOM + 22.0;
/// Clear air above the floor of every piece.
const CLEARANCE: f32 = 8.0;
/// Pieces need this many metres of margin around them.
const GAP: i32 = 2;
const SIDES: [IVec2; 4] = [IVec2::X, IVec2::Y, IVec2::NEG_X, IVec2::NEG_Y];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PieceKind {
    /// Open walkway, three metres wide, with railings.
    Bridge,
    /// Covered walkway with windows.
    Corridor,
    /// Walled room.
    Hall,
    /// Open platform with a blaze spawner on a pedestal.
    Platform,
}

#[derive(Clone, Copy, Debug)]
pub struct Piece {
    pub kind: PieceKind,
    /// Footprint in whole metres, `max` exclusive.
    pub min: IVec2,
    pub max: IVec2,
    /// Height of the floor's top.
    pub y: i32,
    /// Along a bridge or corridor, from where it starts.
    pub dir: IVec2,
    /// Openings on the sides of halls and platforms, indexed like `SIDES`.
    pub doors: [bool; 4],
}

impl Piece {
    fn size(&self) -> i32 {
        self.max.x - self.min.x
    }

    fn bounds(&self) -> (Vec3, Vec3) {
        let y = self.y as f32;
        (
            Vec3::new(self.min.x as f32, PILLAR_BASE, self.min.y as f32),
            Vec3::new(self.max.x as f32, y + CLEARANCE, self.max.y as f32),
        )
    }

    /// What the piece puts at a world point; `None` leaves the world as it is.
    pub fn block(&self, p: Vec3) -> Option<Block> {
        let brick = Some(Block::solid(Material::NetherBrick));
        let air = Some(Block::AIR);
        let dy = p.y - self.y as f32;
        let rel = Vec2::new(p.x - self.min.x as f32, p.z - self.min.y as f32);
        let (w, d) = ((self.max.x - self.min.x) as f32, (self.max.y - self.min.y) as f32);
        if rel.x < 0.0 || rel.y < 0.0 || rel.x >= w || rel.y >= d || p.y < PILLAR_BASE || dy >= CLEARANCE {
            return None;
        }
        match self.kind {
            PieceKind::Bridge | PieceKind::Corridor => {
                let along_x = self.dir.x != 0;
                let (u, v, wid) = {
                    let (a, b, wid, len) = if along_x { (rel.x, rel.y, d, w) } else { (rel.y, rel.x, w, d) };
                    let forward = if along_x { self.dir.x > 0 } else { self.dir.y > 0 };
                    (if forward { a } else { len - a }, b, wid)
                };
                let edge = v < 1.0 || v >= wid - 1.0;
                let pillar = if self.kind == PieceKind::Bridge {
                    (v - wid / 2.0).abs() < 0.75 && (u % 12.0 - 6.0).abs() < 0.75
                } else {
                    (v - wid / 2.0).abs() < 1.0 && (u % 12.0 - 6.0).abs() < 1.0
                };
                if self.kind == PieceKind::Bridge {
                    if dy < 0.0 {
                        let beam = dy >= -1.25 && (v < 0.5 || v >= wid - 0.5);
                        return (dy >= -0.5 || beam || pillar).then_some(Block::solid(Material::NetherBrick));
                    }
                    let rail = (v < 0.25 || v >= wid - 0.25) && dy < 0.75;
                    let post = (v < 0.5 || v >= wid - 0.5) && u % 4.0 < 0.5 && dy < 1.25;
                    return if rail || post { brick } else { air };
                }
                if dy < 0.0 {
                    let beam = dy >= -2.0 && edge;
                    return (dy >= -1.0 || beam || pillar).then_some(Block::solid(Material::NetherBrick));
                }
                match () {
                    _ if dy >= 4.0 => air,
                    _ if dy >= 3.0 => brick,
                    _ if edge && (1.0..2.5).contains(&dy) && (2.0..4.0).contains(&(u % 6.0)) => air,
                    _ if edge => brick,
                    _ => air,
                }
            }
            PieceKind::Hall | PieceKind::Platform => {
                let s = w;
                let centre = s / 2.0;
                let hall = self.kind == PieceKind::Hall;
                let big = self.size() >= 11;
                // Stepped dais with a soul sand plot in the big hall.
                let ring = (rel.x - centre).abs().max((rel.y - centre).abs());
                let top = if big && hall {
                    match ring {
                        r if r < 1.5 => 1.0,
                        r if r < 3.0 => 0.5,
                        _ => 0.0,
                    }
                } else if !hall && ring < 0.5 {
                    1.0
                } else if !hall && ring < 1.5 {
                    0.5
                } else {
                    0.0
                };
                let corner_post = (rel.x < 3.0 || rel.x >= s - 3.0) && (rel.y < 3.0 || rel.y >= s - 3.0);
                if dy < 0.0 {
                    return (dy >= -1.0 || corner_post).then_some(Block::solid(Material::NetherBrick));
                }
                // The side a point on the rim belongs to, and its distance along that side.
                let door = |i: usize, along: f32| self.doors[i] && (along - centre).abs() < 1.5;
                let (on_x1, on_x0) = (rel.x >= s - 1.0, rel.x < 1.0);
                let (on_z1, on_z0) = (rel.y >= s - 1.0, rel.y < 1.0);
                let open_side = (on_x1 && door(0, rel.y))
                    || (on_z1 && door(1, rel.x))
                    || (on_x0 && door(2, rel.y))
                    || (on_z0 && door(3, rel.x));
                if !hall {
                    // The blaze spawner sits on its pedestal, fenced in by four posts.
                    let (dx, dz) = ((rel.x - centre).abs(), (rel.y - centre).abs());
                    let fence = (1.0..1.5).contains(&dx) && (1.0..1.5).contains(&dz) && (0.5..1.75).contains(&dy);
                    if ring < 0.5 && (1.0..2.0).contains(&dy) {
                        return Some(Block::solid(Material::Spawner));
                    }
                    if fence {
                        return brick;
                    }
                    let rail = rel.x < 0.25 || rel.x >= s - 0.25 || rel.y < 0.25 || rel.y >= s - 0.25;
                    let post = (rel.x < 0.5 || rel.x >= s - 0.5) && (rel.y < 0.5 || rel.y >= s - 0.5);
                    let gap = (rel.x < 0.25 && door(2, rel.y))
                        || (rel.x >= s - 0.25 && door(0, rel.y))
                        || (rel.y < 0.25 && door(3, rel.x))
                        || (rel.y >= s - 0.25 && door(1, rel.x));
                    return if dy < top || (post && dy < 1.5) || (rail && !gap && dy < 0.75) { brick } else { air };
                }
                let edge = on_x0 || on_x1 || on_z0 || on_z1;
                let corner = (on_x0 || on_x1) && (on_z0 || on_z1);
                if dy < top {
                    let soul = ring < 1.5 && dy >= top - 0.5 && big;
                    return Some(Block::solid(if soul { Material::SoulSand } else { Material::NetherBrick }));
                }
                match () {
                    _ if dy >= 7.0 => air,
                    _ if dy >= 6.0 => brick,
                    _ if !edge => air,
                    _ if open_side && dy < 3.0 => air,
                    _ if !corner && (2.0..4.0).contains(&dy) && {
                        let along = if on_x0 || on_x1 { rel.y } else { rel.x };
                        along % 3.0 >= 1.0 && along % 3.0 < 2.0
                    } =>
                    {
                        air
                    }
                    _ => brick,
                }
            }
        }
    }
}

pub struct Fortress {
    pub id: u32,
    /// The middle of the first hall, on its floor.
    pub center: Vec3,
    pub pieces: Vec<Piece>,
    /// Everything the fortress covers, with a margin.
    pub bounds: (IVec2, IVec2),
    /// Where chests stand, on the floor.
    pub chests: Vec<Vec3>,
    /// Where nether wart is planted, on soul sand.
    pub warts: Vec<Vec3>,
    /// The middles of the blaze spawners on the platforms' pedestals.
    pub spawners: Vec<Vec3>,
    /// Places for wither skeletons to stand guard.
    pub guards: Vec<Vec3>,
}

impl Fortress {
    /// Whether a point is within `margin` metres of one of the pieces.
    pub fn near(&self, p: Vec2, margin: f32) -> bool {
        self.pieces.iter().any(|q| {
            p.x >= q.min.x as f32 - margin
                && p.y >= q.min.y as f32 - margin
                && p.x < q.max.x as f32 + margin
                && p.y < q.max.y as f32 + margin
        })
    }
}

/// Small deterministic random numbers for laying a fortress out.
pub(super) struct Rng(pub(super) u32);

impl Rng {
    pub(super) fn below(&mut self, n: u32) -> u32 {
        self.0 = hash2(IVec2::new(self.0 as i32, 0x5bd1_e995u32 as i32));
        self.0 % n.max(1)
    }

    pub(super) fn chance(&mut self, percent: u32) -> bool {
        self.below(100) < percent
    }
}

pub(super) fn overlaps(a: (IVec2, IVec2), b: (IVec2, IVec2)) -> bool {
    a.0.x < b.1.x && b.0.x < a.1.x && a.0.y < b.1.y && b.0.y < a.1.y
}

struct Plan {
    pieces: Vec<Piece>,
    rng: Rng,
    y: i32,
}

impl Plan {
    fn free(&self, min: IVec2, max: IVec2, parent: usize) -> bool {
        let wanted = (min - GAP, max + GAP);
        self.pieces.iter().enumerate().all(|(i, p)| i == parent || !overlaps((p.min, p.max), wanted))
    }

    /// A walkway from the side `dir` of room `from`, ending in a new room; then on from there.
    fn extend(&mut self, from: usize, dir: IVec2, depth: u32, bridge: bool) {
        let room = self.pieces[from];
        let side = SIDES.iter().position(|s| *s == dir).expect("a side");
        let mid = (room.min + room.max) / 2;
        let length = 14 + self.rng.below(17) as i32;
        let wid = if bridge { 3 } else { 5 };
        let (kind, x0) =
            (if bridge { PieceKind::Bridge } else { PieceKind::Corridor }, if dir.x + dir.y > 0 { 0 } else { 1 });
        let edge = if dir.x != 0 {
            if dir.x > 0 { room.max.x } else { room.min.x }
        } else if dir.y > 0 {
            room.max.y
        } else {
            room.min.y
        };
        let span = |start: i32, len: i32| if x0 == 0 { (start, start + len) } else { (start - len, start) };
        let lateral = |centre: i32, wid: i32| (centre - wid / 2, centre - wid / 2 + wid);
        let (a, b) = span(edge, length);
        let rect = |along: (i32, i32), across: (i32, i32)| {
            if dir.x != 0 {
                (IVec2::new(along.0, across.0), IVec2::new(along.1, across.1))
            } else {
                (IVec2::new(across.0, along.0), IVec2::new(across.1, along.1))
            }
        };
        let centre = if dir.x != 0 { mid.y } else { mid.x };
        let (min, max) = rect((a, b), lateral(centre, wid));
        // The end room: a platform or a hall.
        let platform = self.rng.chance(if depth >= 2 { 55 } else { 25 });
        let size = if platform { 9 } else { 7 };
        let end_edge = if x0 == 0 { b } else { a };
        let (c, d) = span(end_edge, size);
        let (rmin, rmax) = rect((c, d), lateral(centre, size));
        if !self.free(min, max, from) || !self.free(rmin, rmax, from) {
            return;
        }
        self.pieces[from].doors[side] = true;
        self.pieces.push(Piece { kind, min, max, y: self.y, dir, doors: [false; 4] });
        let mut doors = [false; 4];
        doors[(side + 2) % 4] = true;
        let kind = if platform { PieceKind::Platform } else { PieceKind::Hall };
        self.pieces.push(Piece { kind, min: rmin, max: rmax, y: self.y, dir, doors });
        let index = self.pieces.len() - 1;
        if depth >= 3 {
            return;
        }
        for (i, next) in SIDES.iter().enumerate() {
            if i != (side + 2) % 4 && self.rng.chance(if platform { 25 } else { 60 }) {
                let bridge = self.rng.chance(50);
                self.extend(index, *next, depth + 1, bridge);
            }
        }
    }
}

impl Nether {
    /// The fortress in a region, if it has one.
    pub fn fortress(&self, region: IVec2) -> Option<Arc<Fortress>> {
        if let Some(cached) = self.fortresses.lock().expect("fortress cache").get(&region) {
            return cached.clone();
        }
        let plan = plan(region).map(Arc::new);
        self.fortresses.lock().expect("fortress cache").insert(region, plan.clone());
        plan
    }

    /// Fortresses that may reach into the area between `lo` and `hi`.
    pub fn fortresses_near(&self, lo: Vec2, hi: Vec2) -> Vec<Arc<Fortress>> {
        let reach = REACH as f32 + 8.0;
        let a = ((lo - reach) / REGION).floor().as_ivec2();
        let b = ((hi + reach) / REGION).floor().as_ivec2();
        (a.y..=b.y)
            .flat_map(|z| (a.x..=b.x).map(move |x| IVec2::new(x, z)))
            .filter_map(|r| self.fortress(r))
            .filter(|f| {
                let (flo, fhi) = f.bounds;
                flo.x as f32 <= hi.x && flo.y as f32 <= hi.y && fhi.x as f32 >= lo.x && fhi.y as f32 >= lo.y
            })
            .collect()
    }

    /// Whether a column is in or right beside a fortress.
    pub fn in_fortress(&self, p: Vec2) -> bool {
        self.fortresses_near(p, p).iter().any(|f| f.near(p, 6.0))
    }

    /// Draws the fortresses that reach into an n³ region of cells.
    pub(super) fn build_fortresses(&self, out: &mut [Block], min: Vec3, cell: f32, n: usize) {
        let max = min + Vec3::splat(cell * n as f32);
        for fortress in self.fortresses_near(Vec2::new(min.x, min.z), Vec2::new(max.x, max.z)) {
            for piece in &fortress.pieces {
                let (lo, hi) = piece.bounds();
                paint(out, min, cell, n, lo, hi, |p, _| piece.block(p));
            }
        }
    }
}

fn plan(region: IVec2) -> Option<Fortress> {
    let id = hash2(region + IVec2::new(311, -97));
    let mut rng = Rng(id);
    if !rng.chance(CHANCE / 10) {
        return None;
    }
    let margin = REACH + 10;
    let span = (REGION as i32 - 2 * margin).max(1) as u32;
    let c = region * REGION as i32 + IVec2::new(margin + rng.below(span) as i32, margin + rng.below(span) as i32);
    let y = NETHER_BOTTOM as i32 + 40 + rng.below(7) as i32;
    let half = 5;
    let start = Piece { kind: PieceKind::Hall, min: c - half, max: c + half + 1, y, dir: IVec2::X, doors: [false; 4] };
    let mut plan = Plan { pieces: vec![start], rng, y };
    for (i, dir) in SIDES.iter().enumerate() {
        if i == 0 || plan.rng.chance(75) {
            // The first way out is always a bridge.
            let bridge = i == 0 || plan.rng.chance(50);
            plan.extend(0, *dir, 1, bridge);
        }
    }
    let (mut lo, mut hi) = (c, c);
    for p in &plan.pieces {
        lo = lo.min(p.min);
        hi = hi.max(p.max);
    }
    let (mut chests, mut warts, mut spawners, mut guards) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let floor = y as f32;
    for p in &plan.pieces {
        let s = p.size() as f32;
        let at = |x: f32, z: f32, up: f32| Vec3::new(p.min.x as f32 + x, floor + up, p.min.y as f32 + z);
        match p.kind {
            PieceKind::Hall if p.size() >= 11 => {
                chests.push(at(1.5, s - 1.5, 0.0));
                chests.push(at(s - 1.5, 1.5, 0.0));
                for dx in [-1.0, 0.0, 1.0] {
                    for dz in [-1.0, 0.0, 1.0] {
                        warts.push(at(s / 2.0 + dx, s / 2.0 + dz, 1.0));
                    }
                }
                guards.push(at(2.5, 2.5, 0.1));
                guards.push(at(s - 2.5, s - 2.5, 0.1));
            }
            PieceKind::Hall => {
                if plan.rng.chance(60) {
                    chests.push(at(s / 2.0, s - 1.5, 0.0));
                }
                guards.push(at(s / 2.0, s / 2.0, 0.1));
            }
            PieceKind::Platform => spawners.push(at(s / 2.0, s / 2.0, 1.5)),
            PieceKind::Corridor => {
                let m = (p.min + p.max).as_vec2() / 2.0;
                guards.push(Vec3::new(m.x, floor + 0.1, m.y));
            }
            PieceKind::Bridge => {}
        }
    }
    Some(Fortress {
        id,
        center: Vec3::new(c.x as f32 + 0.5, floor, c.y as f32 + 0.5),
        pieces: plan.pieces,
        bounds: (lo - 3, hi + 3),
        chests,
        warts,
        spawners,
        guards,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some_fortress(n: &Nether) -> Arc<Fortress> {
        (-6..6)
            .flat_map(|x| (-6..6).map(move |z| IVec2::new(x, z)))
            .find_map(|r| n.fortress(r))
            .expect("a fortress somewhere")
    }

    #[test]
    fn fortresses_have_bridges_and_chests_and_are_deterministic() {
        let n = Nether::new(1337);
        let f = some_fortress(&n);
        assert!(f.pieces.iter().any(|p| p.kind == PieceKind::Bridge));
        assert!(f.pieces.iter().any(|p| p.kind == PieceKind::Hall));
        assert!(!f.chests.is_empty());
        let again = Nether::new(1337);
        let g = some_fortress(&again);
        assert_eq!(f.id, g.id);
        assert_eq!(f.pieces.len(), g.pieces.len());
        for (i, a) in f.pieces.iter().enumerate() {
            for b in &f.pieces[i + 1..] {
                assert!(!overlaps((a.min, a.max), (b.min, b.max)), "{a:?} overlaps {b:?}");
            }
        }
    }

    #[test]
    fn a_fortress_is_built_of_nether_brick_and_the_region_agrees_with_one_cell() {
        let n = Nether::new(1337);
        let f = some_fortress(&n);
        let hall = f.pieces[0];
        let min = Vec3::new(hall.min.x as f32, hall.y as f32 - 2.0, hall.min.y as f32);
        let blocks = n.sample(min, 0.25, 32);
        assert!(blocks.iter().any(|b| b.material == Material::NetherBrick));
        for (i, expected) in blocks.iter().enumerate().step_by(97) {
            let cell = bevy::math::IVec3::new((i % 32) as i32, (i / 32 % 32) as i32, (i / 1024) as i32);
            let one = n.sample(min + cell.as_vec3() * 0.25, 0.25, 1);
            assert_eq!(one[0], *expected, "cell {cell}");
        }
    }

    #[test]
    fn every_platform_has_a_blaze_spawner_on_its_pedestal() {
        let n = Nether::new(1337);
        let mut platforms = 0;
        for f in (-6..6).flat_map(|x| (-6..6).map(move |z| IVec2::new(x, z))).filter_map(|r| n.fortress(r)) {
            let count = f.pieces.iter().filter(|p| p.kind == PieceKind::Platform).count();
            assert_eq!(count, f.spawners.len());
            platforms += count;
            for s in &f.spawners {
                let cell = n.sample(*s - Vec3::splat(0.125), 0.25, 1)[0];
                assert_eq!(cell.material, Material::Spawner, "{s}");
                let below = n.sample(*s - Vec3::new(0.125, 0.875, 0.125), 0.25, 1)[0];
                assert_eq!(below.material, Material::NetherBrick);
            }
        }
        assert!(platforms > 0, "some fortress has a platform");
    }
}
