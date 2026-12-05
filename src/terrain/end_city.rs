//! End cities, grown from the island's id: a tall tower in the middle, bridges leaving its floors
//! for more towers (some of them fat), and in about half the cities a ship moored at the end of a
//! high bridge. A tower is a stack of pieces: a base, floors round a spiral stair, a lookout and a
//! roof with horns. Chests wait on the floors and in the ship's cabin, where the elytra is;
//! shulkers sit on floors, in lookouts and on the deck.

use bevy::math::{IVec2, IVec3, Vec2, Vec3};

use super::{
    blocks::{Block, Material},
    end::{End, Island, paint},
};

/// How far from the centre anything of a city reaches, and how high above the island's top.
const REACH: f32 = 40.0;
const HEIGHT: i32 = 52;
/// Towers stand where the island is flat: this fraction of its radius, less a margin.
const FLAT: f32 = 0.64;
/// Bridges and towers hanging from towers hanging from towers: no deeper than this.
const DEPTH: u32 = 3;
/// Metres from one floor to the next.
const STOREY: i32 = 4;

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
    pub chests: Vec<ChestSpot>,
    /// Where shulkers sit, on the floor.
    pub shulkers: Vec<Vec3>,
    pieces: Vec<Piece>,
    landing: Vec3,
}

/// A box of whole metres in the city's frame: x and z from the centre, y from the island's top.
#[derive(Clone, Copy, Debug)]
struct Aabb {
    lo: IVec3,
    hi: IVec3,
}

impl Aabb {
    fn overlaps(&self, o: &Aabb) -> bool {
        self.lo.cmplt(o.hi).all() && o.lo.cmplt(self.hi).all()
    }

    fn contains(&self, c: IVec3) -> bool {
        c.cmpge(self.lo).all() && c.cmplt(self.hi).all()
    }

    /// Whether every corner is within reach of the centre, and not too high.
    fn in_reach(&self) -> bool {
        let far = |x: i32, z: i32| Vec2::new(x as f32, z as f32).length() <= REACH;
        self.hi.y <= HEIGHT
            && [self.lo.x, self.hi.x].iter().all(|&x| [self.lo.z, self.hi.z].iter().all(|&z| far(x, z)))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    Base,
    Floor,
    Lookout,
    Roof,
}

/// A slice of a tower: `top` is the lookout's floor number, `side` the side whose door the
/// spiral stair starts at, `doors` the sides with a doorway on this floor.
#[derive(Clone, Copy, Debug)]
struct Slice {
    part: Part,
    c: IVec2,
    h: i32,
    top: i32,
    doors: u8,
    side: u8,
}

#[derive(Clone, Copy, Debug)]
enum Kind {
    Tower(Slice),
    /// `len` cells from `origin` (whose `y` is the deck before the first cell) rising `rise`
    /// half metres per cell.
    Bridge { origin: IVec3, dir: u8, len: i32, rise: i32 },
    /// Centred at `at`, whose `y` is the deck; the bridge comes in from the side facing `-dir`.
    Ship { at: IVec3, dir: u8, flip: bool },
}

#[derive(Clone, Copy, Debug)]
struct Piece {
    bounds: Aabb,
    kind: Kind,
}

/// A unit step along one of the four axes: 0 is +x, 1 is +z, 2 is -x, 3 is -z.
fn step(dir: u8) -> IVec2 {
    [IVec2::X, IVec2::Y, IVec2::NEG_X, IVec2::NEG_Y][dir as usize % 4]
}

fn xz(v: IVec3) -> IVec2 {
    IVec2::new(v.x, v.z)
}

/// Offset in the frame of something facing `dir`: along it, and to the side.
fn frame(offset: IVec2, dir: u8) -> (i32, i32) {
    (offset.dot(step(dir)), offset.dot(step(dir + 1)))
}

fn unframe(along: i32, aside: i32, dir: u8) -> IVec2 {
    step(dir) * along + step(dir + 1) * aside
}

fn band(j: i32) -> Material {
    if j == 3 { Material::EndStoneBricks } else { Material::Purpur }
}

/// The eight cells round the stair's core pillar, in the order the spiral climbs them.
const RING: [(i32, i32); 8] = [(1, -1), (1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1), (0, -1)];

/// Step number of a stair cell: 0 is the one in front of the door on `side`.
fn ring_index(x: i32, z: i32, side: u8) -> Option<i32> {
    let at = RING.iter().position(|&c| c == (x, z))? as i32;
    Some((at - (2 * side as i32 + 1)).rem_euclid(8))
}

/// Height of the top of step `i` of the stair that starts on floor `s`, in metres from the
/// bottom of the floor slabs: eight half-metre steps make one storey.
fn step_top(s: i32, i: i32) -> f32 {
    (STOREY * s) as f32 + 1.0 + 0.5 * (i + 1) as f32
}

fn tower(s: &Slice, l: Vec3, cell: IVec3) -> Option<Material> {
    let Slice { part, c, h, top, doors, side } = *s;
    let (x, z) = (cell.x - c.x, cell.z - c.y);
    let edge = x.abs().max(z.abs());
    // Layers count from the bottom of the ground floor's slab, which is level with the island.
    let t = cell.y + 1;
    if part == Part::Roof {
        return roof(x, z, edge, t - STOREY * (top + 1), h);
    }
    if t < 0 {
        return Some(Material::Purpur);
    }
    let (k, j) = (t.div_euclid(STOREY), t.rem_euclid(STOREY));
    if edge <= 1 {
        return stairwell(x, z, side, top, k, j, l.y + 1.0);
    }
    if edge < h {
        // Floor slabs, and a lamp in the ceiling opposite the other.
        let lamp = j == 3 && x == 0 && z.abs() == h - 1 && part != Part::Lookout;
        return if lamp { Some(Material::Glowstone) } else { (j == 0).then_some(Material::Purpur) };
    }
    wall(part, x, z, h, k, j, doors)
}

/// The core pillar and the steps spiralling round it. Steps of the floor's own stair and of
/// the one below reach into it; each hangs a metre thick from its top, the lowest one stands
/// on the ground.
fn stairwell(x: i32, z: i32, side: u8, top: i32, k: i32, j: i32, ft: f32) -> Option<Material> {
    let Some(i) = ring_index(x, z, side) else { return Some(band(j)) };
    [k - 1, k].into_iter().filter(|s| (0..top).contains(s)).find_map(|s| {
        let step = step_top(s, i);
        ((s == 0 || ft >= step - 1.0) && ft < step).then_some(Material::EndStoneBricks)
    })
}

fn wall(part: Part, x: i32, z: i32, h: i32, k: i32, j: i32, doors: u8) -> Option<Material> {
    let (side, along) = if x == h {
        (0, z)
    } else if z == h {
        (1, x)
    } else if x == -h {
        (2, z)
    } else {
        (3, x)
    };
    let corner = along.abs() == h;
    if !corner && doors & (1 << side) != 0 && along.abs() <= 1 && (1..=2).contains(&j) {
        return None;
    }
    let post = corner || (along.rem_euclid(3) == 0 && along.abs() < h);
    match part {
        // A parapet between posts, a lamp on top of each corner.
        Part::Lookout => match j {
            0 | 1 => Some(Material::Purpur),
            3 if corner => Some(Material::Glowstone),
            _ => post.then_some(Material::Purpur),
        },
        _ if k >= 1 && !corner && post && j >= 2 => None,
        _ => Some(band(j)),
    }
}

/// A slab overhanging the lookout, a stepped pyramid with a spire and a horn on each corner.
fn roof(x: i32, z: i32, edge: i32, u: i32, h: i32) -> Option<Material> {
    if u < 0 {
        return None;
    }
    if u == 0 {
        return (edge <= h + 1).then_some(if edge == h + 1 { Material::EndStoneBricks } else { Material::Purpur });
    }
    let corner = x.abs() == h && z.abs() == h;
    let flare = x.abs() == h + 1 && z.abs() == h + 1;
    if (corner && u <= 5) || (flare && u <= 2) {
        return Some(Material::Purpur);
    }
    if u <= h && edge <= h - u {
        return Some(Material::Purpur);
    }
    if x == 0 && z == 0 && u <= h + 3 {
        return Some(if u == h + 3 { Material::Glowstone } else { Material::Purpur });
    }
    None
}

/// Deck and rails of a bridge: three wide, a metre thick, with a rail and now and then a lamp post.
fn bridge(origin: IVec3, dir: u8, len: i32, rise: i32, l: Vec3, cell: IVec3) -> Option<Material> {
    let (a, b) = frame(xz(cell) - xz(origin), dir);
    if !(0..len).contains(&a) || b.abs() > 2 {
        return None;
    }
    let up = l.y - (origin.y as f32 + 0.5 * (rise * (a + 1)) as f32);
    if up < -1.0 {
        return None;
    }
    if b.abs() <= 1 {
        return (up < 0.0).then_some(if a % 4 == 3 { Material::EndStoneBricks } else { Material::Purpur });
    }
    let post = a % 4 == 1;
    match up {
        ..0.5 => Some(Material::Purpur),
        ..1.0 if post => Some(Material::Purpur),
        ..1.5 if post => Some(Material::Glowstone),
        _ => None,
    }
}

/// The ship: `v` across it, `u` along it from the stern at -9 to the bow at 9, `w` up from the deck.
fn ship(v: i32, u: i32, w: i32) -> Option<Material> {
    if !(-9..=9).contains(&u) || v.abs() > 4 {
        return None;
    }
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
    // The cabin at the stern, with a lamp.
    if u <= -4 && v.abs() <= 3 && w <= 4 {
        let wall = v.abs() == 3 || u == -9 || u == -4;
        let door = u == -4 && (0..2).contains(&v) && w < 2;
        let window = w == 2 && v.abs() == 3 && (-7..=-6).contains(&u);
        if u == -6 && v == 0 && w == 3 {
            return Some(Material::Glowstone);
        }
        return ((wall && !door && !window) || w == 4).then_some(band(w));
    }
    // Rails round the deck, open where the bridge arrives; a mast with a yard.
    let rail = w < 2 && (v.abs() == beam || u == -9) && !(v == -4 && (-1..=1).contains(&u));
    if rail {
        return Some(Material::Purpur);
    }
    if (u == 3 && v == 0 && w < 10) || (u == 3 && w == 8 && v.abs() <= 3) {
        return Some(Material::EndStoneBricks);
    }
    None
}

impl Piece {
    fn material(&self, l: Vec3, cell: IVec3) -> Option<Material> {
        match self.kind {
            Kind::Tower(slice) => tower(&slice, l, cell),
            Kind::Bridge { origin, dir, len, rise } => bridge(origin, dir, len, rise, l, cell),
            Kind::Ship { at, dir, flip } => {
                let (v, u) = frame(xz(cell) - xz(at), dir);
                ship(v, if flip { -u } else { u }, cell.y - at.y)
            }
        }
    }
}

/// Where cell `(v, u, w)` of a ship lies in the city's frame.
fn ship_cell(at: IVec3, dir: u8, flip: bool, v: i32, u: i32, w: i32) -> IVec3 {
    let o = unframe(v, if flip { -u } else { u }, dir);
    IVec3::new(at.x + o.x, at.y + w, at.z + o.y)
}

/// Small deterministic random numbers.
struct Rng(u32);

impl Rng {
    fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_add(0x9e37_79b9);
        let mut z = self.0;
        z = (z ^ (z >> 16)).wrapping_mul(0x85eb_ca6b);
        z = (z ^ (z >> 13)).wrapping_mul(0xc2b2_ae35);
        z ^ (z >> 16)
    }

    fn below(&mut self, n: u32) -> u32 {
        self.next() % n
    }

    /// A whole number from `lo` to `hi`, both included.
    fn range(&mut self, lo: i32, hi: i32) -> i32 {
        lo + self.below((hi - lo + 1) as u32) as i32
    }

    fn chance(&mut self, p: f32) -> bool {
        (self.next() >> 8) as f32 / 16_777_216.0 < p
    }

    fn pick<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.below(of.len() as u32) as usize]
    }
}

/// A tower as planned: `n` floors between the ground floor and the lookout.
#[derive(Clone)]
struct Tower {
    c: IVec2,
    h: i32,
    n: i32,
    /// Doorways: floor and side.
    doors: Vec<(i32, u8)>,
    side: u8,
}

impl Tower {
    fn top(&self) -> i32 {
        self.n + 1
    }

    /// From the foundation to the top of the lookout.
    fn body(&self) -> Aabb {
        Aabb {
            lo: IVec3::new(self.c.x - self.h, -5, self.c.y - self.h),
            hi: IVec3::new(self.c.x + self.h + 1, STOREY * (self.n + 2) - 1, self.c.y + self.h + 1),
        }
    }

    fn roof(&self) -> Aabb {
        let r = STOREY * (self.n + 2);
        Aabb {
            lo: IVec3::new(self.c.x - self.h - 1, r - 1, self.c.y - self.h - 1),
            hi: IVec3::new(self.c.x + self.h + 2, r + self.h + 3, self.c.y + self.h + 2),
        }
    }

    fn pieces(&self) -> Vec<Piece> {
        let mask = |floor: i32| self.doors.iter().filter(|d| d.0 == floor).fold(0u8, |m, d| m | 1 << d.1);
        let body = self.body();
        let mut pieces: Vec<Piece> = (0..=self.top())
            .map(|k| {
                let part = [Part::Base, Part::Floor, Part::Lookout][(k > 0) as usize + (k == self.top()) as usize];
                let bounds = Aabb {
                    lo: IVec3::new(body.lo.x, if k == 0 { -5 } else { STOREY * k - 1 }, body.lo.z),
                    hi: IVec3::new(body.hi.x, STOREY * k + 3, body.hi.z),
                };
                let kind = Kind::Tower(Slice { part, c: self.c, h: self.h, top: self.top(), doors: mask(k), side: self.side });
                Piece { bounds, kind }
            })
            .collect();
        let kind = Kind::Tower(Slice { part: Part::Roof, c: self.c, h: self.h, top: self.top(), doors: 0, side: self.side });
        pieces.push(Piece { bounds: self.roof(), kind });
        pieces
    }
}

fn bridge_bounds(origin: IVec3, dir: u8, len: i32, rise: i32) -> Aabb {
    let (a, b) = (xz(origin), step(dir + 1) * 2);
    let end = xz(origin) + step(dir) * (len - 1);
    let corners = [a + b, a - b, end + b, end - b];
    let lo = corners.iter().fold(IVec2::MAX, |m, c| m.min(*c));
    let hi = corners.iter().fold(IVec2::MIN, |m, c| m.max(*c)) + 1;
    let (first, last) = (origin.y as f32 + 0.5 * rise as f32, origin.y as f32 + 0.5 * (rise * len) as f32);
    Aabb {
        lo: IVec3::new(lo.x, (first.min(last) - 1.0).floor() as i32, lo.y),
        hi: IVec3::new(hi.x, (first.max(last) + 1.5).ceil() as i32, hi.y),
    }
}

struct Plan {
    rng: Rng,
    /// Towers stand within this distance of the centre.
    ground: f32,
    towers: Vec<Tower>,
    /// Boxes in use, and kept free.
    taken: Vec<Aabb>,
    extras: Vec<Piece>,
}

impl Plan {
    fn free(&self, b: &Aabb) -> bool {
        b.in_reach() && !self.taken.iter().any(|t| t.overlaps(b))
    }

    fn tower_fits(&self, t: &Tower) -> bool {
        let b = t.body();
        let on_ground = [b.lo.x, b.hi.x].iter().all(|&x| {
            [b.lo.z, b.hi.z].iter().all(|&z| Vec2::new(x as f32, z as f32).length() <= self.ground)
        });
        on_ground && self.free(&b) && self.free(&t.roof())
    }

    fn add_tower(&mut self, t: Tower) -> usize {
        self.taken.extend([t.body(), t.roof()]);
        self.towers.push(t);
        self.towers.len() - 1
    }

    /// A bridge of `(length, rise)` stretches from `from`'s floor on `side`, if it all fits.
    fn bridge(&self, from: usize, floor: i32, side: u8, stretches: &[(i32, i32)]) -> Option<Vec<Piece>> {
        let a = &self.towers[from];
        let mut origin = IVec3::new(a.c.x, STOREY * floor, a.c.y);
        let o = xz(origin) + step(side) * (a.h + 1);
        origin = IVec3::new(o.x, origin.y, o.y);
        let mut pieces = Vec::new();
        for &(len, rise) in stretches {
            let bounds = bridge_bounds(origin, side, len, rise);
            if !self.free(&bounds) || pieces.iter().any(|p: &Piece| p.bounds.overlaps(&bounds)) {
                return None;
            }
            pieces.push(Piece { bounds, kind: Kind::Bridge { origin, dir: side, len, rise } });
            let at = xz(origin) + step(side) * len;
            origin = IVec3::new(at.x, origin.y + rise * len / 2, at.y);
        }
        Some(pieces)
    }

    /// Grows a tower from one of `from`'s floors, joined by a bridge that may climb or descend.
    fn branch(&mut self, from: usize) -> Option<usize> {
        let a = self.towers[from].clone();
        let floor = self.rng.range(1, a.n);
        let side = self.rng.below(4) as u8;
        if a.doors.contains(&(floor, side)) {
            return None;
        }
        let climb = self.rng.pick(&[0, 0, 0, 1, -1]);
        let target = floor + climb;
        let h = self.rng.pick(&[3, 4, 4, 6]);
        let n = self.rng.range(1, 5).max(target);
        let flat = if climb == 0 { self.rng.range(3, 7) } else { self.rng.range(2, 4) };
        let stretches = if climb == 0 {
            vec![(flat, 0)]
        } else {
            vec![(flat / 2, 0), (8, climb), (flat - flat / 2, 0)]
        };
        let length: i32 = stretches.iter().map(|s| s.0).sum();
        let c = a.c + step(side) * (a.h + length + h + 1);
        let b = Tower { c, h, n, doors: vec![(target, (side + 2) % 4)], side: (side + 2) % 4 };
        let pieces = self.bridge(from, floor, side, &stretches)?;
        if !self.tower_fits(&b) || pieces.iter().any(|p| b.body().overlaps(&p.bounds) || b.roof().overlaps(&p.bounds)) {
            return None;
        }
        self.towers[from].doors.push((floor, side));
        self.taken.extend(pieces.iter().map(|p| p.bounds));
        self.extras.extend(pieces);
        Some(self.add_tower(b))
    }

    fn grow(&mut self, from: usize, depth: u32) {
        let wanted = match depth {
            0 => self.rng.range(2, 3),
            1 => self.rng.range(0, 2),
            _ => self.rng.range(0, 1),
        };
        let mut made = 0;
        for _ in 0..10 {
            if made >= wanted {
                break;
            }
            if let Some(child) = self.branch(from) {
                made += 1;
                if depth + 1 < DEPTH {
                    self.grow(child, depth + 1);
                }
            }
        }
    }

    /// Moors a ship at the end of a straight bridge from a high floor, if there is room.
    fn moor_ship(&mut self) -> bool {
        let mut options = Vec::new();
        for (i, t) in self.towers.iter().enumerate() {
            for floor in [t.n, t.top()].into_iter().filter(|f| *f >= 2) {
                for side in 0..4u8 {
                    if !t.doors.contains(&(floor, side)) {
                        options.push((i, floor, side));
                    }
                }
            }
        }
        for _ in 0..options.len() {
            let (from, floor, side) = options.swap_remove(self.rng.below(options.len() as u32) as usize);
            let flip = self.rng.chance(0.5);
            for length in [self.rng.range(6, 9), self.rng.range(10, 13)] {
                let Some(mut pieces) = self.bridge(from, floor, side, &[(length, 0)]) else { continue };
                let a = &self.towers[from];
                let c = a.c + step(side) * (a.h + length + 5);
                let at = IVec3::new(c.x, STOREY * floor, c.y);
                let corners = [(-4, -9), (-4, 9), (4, -9), (4, 9)].map(|(v, u)| ship_cell(at, side, flip, v, u, 0));
                let lo = corners.iter().fold(IVec3::MAX, |m, c| m.min(*c));
                let hi = corners.iter().fold(IVec3::MIN, |m, c| m.max(*c));
                let bounds = Aabb { lo: IVec3::new(lo.x, at.y - 4, lo.z), hi: IVec3::new(hi.x + 1, at.y + 11, hi.z + 1) };
                if !self.free(&bounds) || pieces.iter().any(|p| p.bounds.overlaps(&bounds)) {
                    continue;
                }
                pieces.push(Piece { bounds, kind: Kind::Ship { at, dir: side, flip } });
                self.towers[from].doors.push((floor, side));
                self.taken.extend(pieces.iter().map(|p| p.bounds));
                self.extras.extend(pieces);
                return true;
            }
        }
        false
    }
}

/// A chest or shulker spot in the city's frame, with the way it faces.
struct Spot {
    at: Vec3,
    face: Vec2,
}

struct Layout {
    pieces: Vec<Piece>,
    chests: Vec<Spot>,
    elytra: Option<Spot>,
    shulkers: Vec<Vec3>,
    landing: Vec3,
}

/// Plans a city for an island of the given radius, from `seed` alone.
fn plan(seed: u32, radius: f32) -> Layout {
    let mut plan = Plan { rng: Rng(seed), ground: radius * FLAT - 1.5, towers: Vec::new(), taken: Vec::new(), extras: Vec::new() };
    let side = plan.rng.below(4) as u8;
    let h = plan.rng.pick(&[4, 4, 4, 6]);
    let n = plan.rng.range(3, 7);
    let heart = Tower { c: IVec2::ZERO, h, n, doors: vec![(0, side)], side };
    // The way in stays clear.
    let door = step(side) * (h + 1);
    let (lo, hi) = (door.min(door + step(side) * 3) - 2, door.max(door + step(side) * 3) + 3);
    plan.taken.push(Aabb { lo: IVec3::new(lo.x, 0, lo.y), hi: IVec3::new(hi.x, 3, hi.y) });
    plan.add_tower(heart);
    plan.grow(0, 0);
    let ship = plan.rng.chance(0.5) && plan.moor_ship();

    let mut layout = Layout {
        pieces: Vec::new(),
        chests: Vec::new(),
        elytra: None,
        shulkers: Vec::new(),
        landing: Vec3::ZERO,
    };
    let landing = step(side) * (h + 2);
    layout.landing = Vec3::new(landing.x as f32 + 0.5, 0.0, landing.y as f32 + 0.5);
    let corners = [(1, 1), (1, -1), (-1, -1), (-1, 1)];
    for (i, t) in plan.towers.iter().enumerate() {
        layout.pieces.extend(t.pieces());
        let spot = |floor: i32, corner: usize| {
            let (sx, sz) = corners[corner % 4];
            let at = Vec3::new((t.c.x + sx * (t.h - 1)) as f32 + 0.5, (STOREY * floor) as f32, (t.c.y + sz * (t.h - 1)) as f32 + 0.5);
            Spot { at, face: Vec2::new(-sx as f32, -sz as f32) }
        };
        for floor in 0..=t.n {
            let corner = plan.rng.below(4) as usize;
            let chest = match (i, floor) {
                (0, 0) => false,
                (0, f) => f % 2 == 1 || plan.rng.chance(0.6),
                (_, 0) => plan.rng.chance(0.4),
                _ => plan.rng.chance(0.5),
            };
            if chest {
                layout.chests.push(spot(floor, corner));
            }
            if floor > 0 && plan.rng.chance(0.55) {
                layout.shulkers.push(spot(floor, corner + 2).at);
            }
        }
        layout.shulkers.push(spot(t.top(), plan.rng.below(4) as usize).at);
    }
    layout.pieces.extend(plan.extras.iter().copied());
    if ship && let Some(Piece { kind: Kind::Ship { at, dir, flip }, .. }) = plan.extras.last().copied() {
        let place = |v: i32, u: i32| ship_cell(at, dir, flip, v, u, 0).as_vec3() + Vec3::new(0.5, 0.0, 0.5);
        let toward = |from: Vec3, to: Vec3| Vec2::new(to.x - from.x, to.z - from.z);
        let stern = place(0, -8);
        layout.elytra = Some(Spot { at: stern, face: toward(stern, place(0, -5)) });
        let second = place(-2, -8);
        layout.chests.push(Spot { at: second, face: toward(second, place(-2, -5)) });
        layout.shulkers.extend([place(2, -6), place(1, 6)]);
    }
    layout
}

impl City {
    pub fn new(island: Island) -> Self {
        let id = island.id ^ 0xc17f;
        let center = island.center.floor();
        let layout = plan(id, island.radius);
        let origin = Vec3::new(center.x, island.surface, center.y);
        let yaw = |face: Vec2| (-face.x).atan2(-face.y);
        let chest = |spot: &Spot, elytra: bool| ChestSpot { at: origin + spot.at, yaw: yaw(spot.face), elytra };
        let mut chests: Vec<ChestSpot> = layout.chests.iter().map(|s| chest(s, false)).collect();
        chests.extend(layout.elytra.iter().map(|s| chest(s, true)));
        Self {
            id,
            center,
            base: island.surface,
            chests,
            shulkers: layout.shulkers.iter().map(|s| origin + *s).collect(),
            pieces: layout.pieces,
            landing: origin + layout.landing,
        }
    }

    /// Where to arrive: on the ground in front of the big tower's door.
    pub fn landing(&self) -> Vec3 {
        self.landing
    }

    fn origin(&self) -> Vec3 {
        Vec3::new(self.center.x, self.base, self.center.y)
    }

    /// What the city puts at a world point: `None` leaves the world as it is.
    #[cfg(test)]
    fn block(&self, p: Vec3) -> Option<Block> {
        let near: Vec<&Piece> = self.pieces.iter().collect();
        Self::block_in(&near, p - self.origin())
    }

    fn block_in(near: &[&Piece], l: Vec3) -> Option<Block> {
        let cell = l.floor().as_ivec3();
        near.iter().find(|p| p.bounds.contains(cell)).and_then(|p| p.material(l, cell)).map(Block::solid)
    }

    /// Builds into an n³ region of cells whatever of the city reaches it.
    fn paint(&self, out: &mut [Block], min: Vec3, cell: f32, n: usize) {
        let origin = self.origin();
        let max = min + Vec3::splat(cell * n as f32);
        let (lo, hi) = (min - origin, max - origin);
        let near: Vec<&Piece> =
            self.pieces.iter().filter(|p| p.bounds.lo.as_vec3().cmplt(hi).all() && p.bounds.hi.as_vec3().cmpgt(lo).all()).collect();
        let Some(first) = near.first() else { return };
        let (mut a, mut b) = (first.bounds.lo, first.bounds.hi);
        for p in &near {
            a = a.min(p.bounds.lo);
            b = b.max(p.bounds.hi);
        }
        paint(out, min, cell, n, origin + a.as_vec3(), origin + b.as_vec3(), |p| Self::block_in(&near, p - origin));
    }
}

/// Builds whatever cities reach into an n³ region of cells.
pub(super) fn paint_cities(end: &End, out: &mut [Block], min: Vec3, cell: f32, n: usize) {
    let max = min + Vec3::splat(cell * n as f32);
    let (lo, hi) = (Vec2::new(min.x, min.z), Vec2::new(max.x, max.z));
    let reach = REACH + (hi - lo).length() / 2.0;
    for city in end.cities_near((lo + hi) / 2.0, reach) {
        if city.base + HEIGHT as f32 + 1.0 < min.y || city.base - 5.0 > max.y {
            continue;
        }
        city.paint(out, min, cell, n);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Some cities of the world with seed 1337, nearest the origin first.
    fn cities() -> Vec<City> {
        let mut found = End::new(1337).cities_near(Vec2::ZERO, 4000.0);
        found.sort_by(|a, b| a.center.length().total_cmp(&b.center.length()));
        found
    }

    fn has_ship(city: &City) -> bool {
        city.pieces.iter().any(|p| matches!(p.kind, Kind::Ship { .. }))
    }

    #[test]
    fn a_city_is_the_same_every_time() {
        let a = &cities()[0];
        let b = &cities()[0];
        assert_eq!(a.pieces.len(), b.pieces.len());
        assert_eq!(format!("{:?}", a.chests), format!("{:?}", b.chests));
        assert_eq!(format!("{:?}", a.shulkers), format!("{:?}", b.shulkers));
        assert_eq!(a.landing(), b.landing());
    }

    #[test]
    fn cities_differ_and_stay_within_reach() {
        let cities = cities();
        assert!(cities.len() >= 6, "{} cities", cities.len());
        let layouts: std::collections::HashSet<_> =
            cities.iter().map(|c| (c.pieces.len(), c.chests.len(), c.shulkers.len())).collect();
        assert!(layouts.len() >= 3, "{layouts:?}");
        for city in &cities {
            for (i, a) in city.pieces.iter().enumerate() {
                assert!(a.bounds.in_reach(), "{a:?} out of reach");
                for b in &city.pieces[i + 1..] {
                    assert!(!a.bounds.overlaps(&b.bounds), "{a:?} overlaps {b:?}");
                }
            }
        }
    }

    #[test]
    fn some_cities_have_a_ship_with_the_only_elytra() {
        let cities = cities();
        let ships = cities.iter().filter(|c| has_ship(c)).count();
        assert!(ships > 0 && ships < cities.len(), "{ships} of {}", cities.len());
        for city in &cities {
            let elytra = city.chests.iter().filter(|c| c.elytra).count();
            assert_eq!(elytra, has_ship(city) as usize);
            assert!(city.chests.len() >= 2, "{} chests", city.chests.len());
        }
    }

    #[test]
    fn chests_and_shulkers_stand_on_the_structure() {
        for city in cities() {
            let spots = city.chests.iter().map(|c| c.at).chain(city.shulkers.iter().copied());
            for at in spots {
                assert!(city.block(at - Vec3::Y * 0.1).is_some(), "no floor under {at} of city {}", city.id);
                assert!(city.block(at + Vec3::Y * 0.6).is_none(), "no room over {at} of city {}", city.id);
                assert!(city.block(at + Vec3::Y * 1.4).is_none(), "no head room over {at} of city {}", city.id);
            }
            assert!(!city.shulkers.is_empty());
        }
    }

    #[test]
    fn the_landing_is_clear_in_front_of_an_open_door() {
        for city in cities() {
            let at = city.landing();
            assert!(city.block(at + Vec3::Y * 0.1).is_none() && city.block(at + Vec3::Y * 1.5).is_none());
            // Five metres on, towards the tower, the wall has a doorway in it.
            let tower = city.pieces[0];
            let Kind::Tower(Slice { c, h, doors, .. }) = tower.kind else { panic!("the first piece is the tower") };
            assert_ne!(doors, 0);
            let origin = city.origin();
            let door = (0..4).find(|s| doors & (1 << s) != 0).unwrap();
            let sill = xz_to_world(origin, c + step(door) * h);
            assert!(city.block(sill + Vec3::Y * 1.2).is_none(), "the door is shut");
            assert!(city.block(sill - Vec3::Y * 0.1).is_some(), "no sill");
        }
    }

    fn xz_to_world(origin: Vec3, c: IVec2) -> Vec3 {
        origin + Vec3::new(c.x as f32 + 0.5, 0.0, c.y as f32 + 0.5)
    }

    #[test]
    fn the_stair_climbs_a_storey_in_one_turn() {
        for side in 0..4u8 {
            let mut at = [(0, 0); 8];
            for (x, z) in RING {
                at[ring_index(x, z, side).unwrap() as usize] = (x, z);
            }
            for i in 0..8 {
                let (a, b) = (at[i], at[(i + 1) % 8]);
                assert_eq!((a.0 - b.0).abs() + (a.1 - b.1).abs(), 1, "step {i}");
            }
            assert_eq!(ring_index(0, 0, side), None);
        }
        assert_eq!(step_top(1, 7), step_top(2, -1));
    }

    #[test]
    fn a_tower_is_built_of_purpur_and_bricks() {
        let end = End::new(1337);
        let city = &cities()[0];
        let at = Vec3::new(city.center.x - 8.0, city.base - 1.0, city.center.y - 8.0);
        let found: std::collections::HashSet<_> = end.sample(at, 0.5, 64).iter().map(|b| b.material).collect();
        assert!(found.contains(&Material::Purpur) && found.contains(&Material::EndStoneBricks), "{found:?}");
    }

    /// Every quarter-metre spot a player of this height can walk to from the landing: standing
    /// on something with room above, climbing at most half a metre at a step.
    fn walkable(city: &City) -> std::collections::HashSet<IVec3> {
        let origin = city.origin();
        let solid = |q: IVec3| {
            let l = (q.as_vec3() + 0.5) * 0.25;
            Self_block(city, origin + l)
        };
        let stands = |q: IVec3| solid(q - IVec3::Y) && (0..8).all(|k| !solid(q + IVec3::Y * k));
        let start = ((city.landing() - origin) * 4.0).floor().as_ivec3();
        let mut seen = std::collections::HashSet::from([start]);
        let mut todo = vec![start];
        while let Some(at) = todo.pop() {
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                for dy in [0, 1, 2, -1, -2] {
                    let to = at + IVec3::new(dx, dy, dz);
                    if to.x.abs() < 180 && to.z.abs() < 180 && !seen.contains(&to) && stands(to) {
                        seen.insert(to);
                        todo.push(to);
                        break;
                    }
                }
            }
        }
        seen
    }

    #[allow(non_snake_case)]
    fn Self_block(city: &City, p: Vec3) -> bool {
        // The island under the city is solid ground.
        city.block(p).is_some() || (p.y - city.base < 0.0 && Vec2::new(p.x - city.center.x, p.z - city.center.y).length() < 30.0)
    }

    #[test]
    fn every_chest_and_the_ship_can_be_walked_to() {
        for city in cities().iter().take(12) {
            let reached = walkable(city);
            println!("reached {} chests {} shulkers {}", reached.len(), city.chests.len(), city.shulkers.len());
            let origin = city.origin();
            let near = |at: Vec3| {
                let q = ((at - origin) * 4.0).floor().as_ivec3();
                (-1..=1).any(|dy| reached.contains(&(q + IVec3::Y * dy)))
            };
            for chest in &city.chests {
                assert!(near(chest.at + Vec3::Y * 0.05), "city {} at {}: chest {:?} out of reach", city.id, city.center, chest);
            }
            for at in &city.shulkers {
                assert!(near(*at + Vec3::Y * 0.05), "city {} at {}: shulker {at} out of reach", city.id, city.center);
            }
        }
    }

    #[test]
    fn tmp_dump() {
        for city in cities().iter().take(12) {
            let origin = city.origin();
            let d = city.landing() - origin;
            let yaw = if d.x > 1.0 { 270 } else if d.x < -1.0 { 90 } else if d.z > 1.0 { 180 } else { 0 };
            let front = origin + d.normalize() * (d.length() - 0.5);
            let towers = city.pieces.iter().filter(|p| matches!(p.kind, Kind::Tower(Slice { part: Part::Base, .. }))).count();
            let top = city.pieces.iter().map(|p| p.bounds.hi.y).max().unwrap();
            let clear = (0..48).map(|k| {
                let a = k as f32 * std::f32::consts::TAU / 48.0;
                IVec2::new((a.cos() * 25.0) as i32, (a.sin() * 25.0) as i32)
            }).find(|c| city.pieces.iter().all(|p| {
                let b = p.bounds;
                (c.x < b.lo.x - 9 || c.x > b.hi.x + 9 || c.y < b.lo.z - 9 || c.y > b.hi.z + 9)
            }));
            if let Some(c) = clear {
                let to = (-c.as_vec2()).normalize();
                let yaw = (-to.x).atan2(-to.y).to_degrees();
                println!("OPEN {} {} {} {yaw}", city.center.x + c.x as f32, city.base, city.center.y + c.y as f32);
            }
            println!("SHOT {} c={} {} {} front={} {} yaw={yaw} ship={} towers={towers} h={top} chests={} shulkers={}", city.id, city.center.x, city.base, city.center.y, front.x, front.z, has_ship(city), city.chests.len(), city.shulkers.len());
        }
    }

    #[test]
    fn generating_a_city_is_cheap() {
        let end = End::new(1337);
        let start = std::time::Instant::now();
        for _ in 0..20 {
            std::hint::black_box(end.cities_near(Vec2::ZERO, 2000.0));
        }
        assert!(start.elapsed().as_secs_f32() < 5.0, "{:?}", start.elapsed());
    }
}
