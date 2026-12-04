//! Strongholds: stone-brick halls deep underground, one in every square kilometre or so. A
//! corridor leads from a portal room, whose twelve frames ring a pit, through a crossing to a
//! library and a few side cells. Plans are cached by region like villages.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use bevy::math::{IVec2, IVec3, Vec2, Vec3};

use super::{
    blocks::{Block, Material},
    end::paint,
    generator::{Generator, hash2},
};

/// One stronghold per square this wide.
pub const REGION: f32 = 1024.0;
const MARGIN: i32 = 130;
/// Height of the floors' tops, in metres: well under any ocean floor, above the bedrock.
pub const FLOOR: i32 = -40;
/// How far a plan reaches from its portal room.
const REACH: f32 = 64.0;
/// Frames stand this high.
const FRAME_HEIGHT: f32 = 0.75;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Portal,
    Hall,
}

/// An interior in whole metres, `hi` exclusive.
#[derive(Clone, Copy, Debug)]
struct Piece {
    lo: IVec3,
    hi: IVec3,
    kind: Kind,
}

impl Piece {
    fn has(&self, c: IVec3) -> bool {
        c.cmpge(self.lo).all() && c.cmplt(self.hi).all()
    }

    /// With the walls around it.
    fn walled(&self, c: IVec3) -> bool {
        c.cmpge(self.lo - 1).all() && c.cmplt(self.hi + 1).all()
    }
}

pub struct Stronghold {
    pub id: u32,
    /// The middle of the sheet that fills the pit once all eyes are in.
    pub portal: Vec3,
    /// The metre cell each frame stands on.
    pub frames: [IVec3; 12],
    /// Floor spots for torches and chests.
    pub torches: Vec<Vec3>,
    pub chests: Vec<Vec3>,
    pieces: Vec<Piece>,
    shelves: Vec<Piece>,
    pit: Piece,
    /// Everything it covers, walls included.
    pub bounds: (IVec3, IVec3),
}

/// A quarter-turn of whole-metre coordinates.
fn rot(x: i32, z: i32, q: u8) -> (i32, i32) {
    match q % 4 {
        0 => (x, z),
        1 => (-z, x),
        2 => (-x, -z),
        _ => (z, -x),
    }
}

/// A plan in its own frame, turned and moved into the world.
struct Frame {
    q: u8,
    at: IVec2,
}

impl Frame {
    fn point(&self, x: i32, z: i32) -> IVec2 {
        let (x, z) = rot(x, z, self.q);
        IVec2::new(x, z) + self.at
    }

    /// A box given as local x, z ranges and heights above the floor.
    fn piece(&self, x: (i32, i32), z: (i32, i32), y: (i32, i32), kind: Kind) -> Piece {
        let (a, b) = (self.point(x.0, z.0), self.point(x.1, z.1));
        Piece {
            lo: IVec3::new(a.x.min(b.x), FLOOR + y.0, a.y.min(b.y)),
            hi: IVec3::new(a.x.max(b.x), FLOOR + y.1, a.y.max(b.y)),
            kind,
        }
    }

    /// The world cell of a local cell.
    fn cell(&self, x: i32, z: i32) -> IVec2 {
        let (a, b) = (self.point(x, z), self.point(x + 1, z + 1));
        a.min(b)
    }

    fn floor_spot(&self, x: i32, z: i32) -> Vec3 {
        let c = self.cell(x, z);
        Vec3::new(c.x as f32 + 0.5, FLOOR as f32, c.y as f32 + 0.5)
    }
}

impl Stronghold {
    fn plan(region: IVec2) -> Self {
        let id = hash2(region + IVec2::new(55, -12));
        let span = REGION as u32 - 2 * MARGIN as u32;
        let at = region * REGION as i32 + IVec2::new(MARGIN + (id % span) as i32, MARGIN + ((id >> 12) % span) as i32);
        let f = Frame { q: (id >> 28) as u8 % 4, at };
        use Kind::*;
        let pieces = vec![
            f.piece((-7, 8), (-7, 8), (-1, 9), Portal),
            // From the portal room to a crossing, a library behind it, and cells to the sides.
            f.piece((-1, 2), (7, 21), (0, 3), Hall),
            f.piece((-4, 5), (21, 30), (0, 5), Hall),
            f.piece((-1, 2), (30, 38), (0, 3), Hall),
            f.piece((-6, 7), (38, 50), (0, 8), Hall),
            f.piece((5, 17), (24, 27), (0, 3), Hall),
            f.piece((16, 23), (22, 29), (0, 4), Hall),
            f.piece((-14, -3), (24, 27), (0, 3), Hall),
            f.piece((-20, -13), (23, 28), (0, 4), Hall),
            f.piece((7, 19), (-1, 2), (0, 3), Hall),
            f.piece((18, 25), (-3, 4), (0, 4), Hall),
        ];
        let shelves = [((-5, -3), (40, 48)), ((4, 6), (40, 48)), ((0, 2), (41, 48))]
            .map(|(x, z)| f.piece(x, z, (0, 3), Hall))
            .to_vec();
        let cell = |x: i32, z: i32| {
            let c = f.cell(x, z);
            IVec3::new(c.x, FLOOR, c.y)
        };
        // Three frames on each side of the pit; the corners stay open.
        let local = (-1..2).flat_map(|i| [(i, -2), (i, 2), (-2, i), (2, i)]);
        let mut frames = [IVec3::ZERO; 12];
        for (slot, (x, z)) in frames.iter_mut().zip(local) {
            *slot = cell(x, z);
        }
        let centre = f.cell(0, 0);
        let torches = [
            (-6, -6), (7, -6), (-6, 7), (7, 7), (-6, 0), (7, 0), (-1, 12), (1, 18), (-4, 21), (4, 21), (-4, 29),
            (4, 29), (-1, 33), (-6, 38), (6, 38), (-6, 49), (6, 49), (16, 22), (22, 28), (-20, 23), (-14, 27),
            (18, -3), (24, 3), (10, 24), (-8, 26),
        ]
        .map(|(x, z)| f.floor_spot(x, z))
        .to_vec();
        let chests = [(6, 49), (22, 22), (-20, 27), (24, -3)].map(|(x, z)| f.floor_spot(x, z)).to_vec();
        let pit = f.piece((-1, 2), (-1, 2), (-1, 0), Portal);
        let lo = pieces.iter().fold(IVec3::MAX, |a, p| a.min(p.lo)) - 1;
        let hi = pieces.iter().fold(IVec3::MIN, |a, p| a.max(p.hi)) + 1;
        Self {
            id,
            portal: Vec3::new(centre.x as f32 + 0.5, FLOOR as f32 + FRAME_HEIGHT, centre.y as f32 + 0.5),
            frames,
            torches,
            chests,
            pieces,
            shelves,
            pit,
            bounds: (lo, hi),
        }
    }

    /// Where the portal room is, seen from above.
    pub fn center(&self) -> Vec2 {
        Vec2::new(self.portal.x, self.portal.z)
    }

    /// What the stronghold puts at a point: `None` leaves the world as it is.
    fn block(&self, p: Vec3) -> Option<Block> {
        let c = p.floor().as_ivec3();
        if c.cmplt(self.bounds.0).any() || c.cmpge(self.bounds.1).any() {
            return None;
        }
        if self.frames.contains(&c) {
            return Some(if p.y - (c.y as f32) < FRAME_HEIGHT {
                Block::solid(Material::EndPortalFrame)
            } else {
                Block::AIR
            });
        }
        if self.pit.has(c) {
            return Some(Block::AIR);
        }
        if let Some(room) = self.pieces.iter().find(|r| r.kind == Kind::Portal && r.has(c)) {
            // A raised floor, a metre thick, round the pit.
            return Some(if c.y == room.lo.y { Block::solid(Material::Bricks) } else { Block::AIR });
        }
        if self.pieces.iter().any(|r| r.has(c)) {
            return Some(if self.shelves.iter().any(|s| s.has(c)) { Block::solid(Material::Planks) } else { Block::AIR });
        }
        if self.pieces.iter().any(|r| r.walled(c)) {
            let roll = hash2(IVec2::new(c.x.wrapping_mul(31) ^ c.y, c.z)) % 100;
            let material = match roll {
                0..70 => Material::Bricks,
                70..88 => Material::Cobblestone,
                _ => Material::Stone,
            };
            return Some(Block::solid(material));
        }
        None
    }
}

/// Cached plans by region.
#[derive(Default)]
pub struct Strongholds(Mutex<HashMap<IVec2, Arc<Stronghold>>>);

impl Generator {
    /// The stronghold of a region; every region has one.
    pub fn stronghold(&self, region: IVec2) -> Arc<Stronghold> {
        let mut cache = self.strongholds.0.lock().expect("stronghold cache");
        cache.entry(region).or_insert_with(|| Arc::new(Stronghold::plan(region))).clone()
    }

    /// Strongholds that may reach into the area between `lo` and `hi`.
    pub fn strongholds_near(&self, lo: Vec2, hi: Vec2) -> Vec<Arc<Stronghold>> {
        let a = ((lo - REACH) / REGION).floor().as_ivec2();
        let b = ((hi + REACH) / REGION).floor().as_ivec2();
        (a.y..=b.y)
            .flat_map(|z| (a.x..=b.x).map(move |x| IVec2::new(x, z)))
            .map(|r| self.stronghold(r))
            .filter(|s| {
                let (slo, shi) = s.bounds;
                slo.x as f32 <= hi.x && slo.z as f32 <= hi.y && shi.x as f32 >= lo.x && shi.z as f32 >= lo.y
            })
            .collect()
    }

    /// The stronghold closest to a point, in this region or the ones around it.
    pub fn nearest_stronghold(&self, p: Vec2) -> Arc<Stronghold> {
        let home = (p / REGION).floor().as_ivec2();
        (-2..=2)
            .flat_map(|z| (-2..=2).map(move |x| home + IVec2::new(x, z)))
            .map(|r| self.stronghold(r))
            .min_by(|a, b| a.center().distance(p).total_cmp(&b.center().distance(p)))
            .expect("some stronghold")
    }

    /// Builds whatever strongholds reach into an n³ region of cells.
    pub(super) fn build_strongholds(&self, out: &mut [Block], min: Vec3, cell: f32, n: usize) {
        let max = min + Vec3::splat(cell * n as f32);
        if min.y > (FLOOR + 12) as f32 || max.y < (FLOOR - 3) as f32 {
            return;
        }
        for s in self.strongholds_near(Vec2::new(min.x, min.z), Vec2::new(max.x, max.z)) {
            paint(out, min, cell, n, s.bounds.0.as_vec3(), s.bounds.1.as_vec3(), |p| s.block(p));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strongholds_are_a_kilometre_or_so_apart_and_underground() {
        let g = Generator::new(1337);
        let a = g.stronghold(IVec2::new(0, 0));
        let b = g.stronghold(IVec2::new(1, 0));
        let d = a.center().distance(b.center());
        assert!(d > 300.0 && d < 2000.0, "{d}");
        assert!(a.bounds.0.y < FLOOR && a.bounds.1.y < 0);
        let near = g.nearest_stronghold(Vec2::new(5.0, 5.0));
        assert!(near.center().length() < 1500.0);
    }

    #[test]
    fn the_portal_room_has_twelve_frames_round_a_pit() {
        for seed in [1, 2, 3] {
            let g = Generator::new(seed);
            let s = g.stronghold(IVec2::new(-1, 2));
            let mut distinct = s.frames.to_vec();
            distinct.sort_by_key(|c| (c.x, c.y, c.z));
            distinct.dedup();
            assert_eq!(distinct.len(), 12);
            let middle = s.center();
            for f in &s.frames {
                let d = (Vec2::new(f.x as f32 + 0.5, f.z as f32 + 0.5) - middle).abs();
                assert!(d.max_element() == 2.0 && d.min_element() <= 1.0, "{f} vs {middle}");
            }
            // The blocks are really there: frames, a clear pit, bricks round it.
            let min = Vec3::new(s.portal.x - 8.0, FLOOR as f32 - 3.0, s.portal.z - 8.0);
            let blocks = g.sample(min, 0.25, 64, true);
            let count = |m: Material| blocks.iter().filter(|b| b.material == m).count();
            assert_eq!(count(Material::EndPortalFrame), 12 * 16 * 3, "seed {seed}");
            assert!(count(Material::Bricks) > 5_000);
            let at = |p: Vec3| g.sample(p - Vec3::splat(0.125), 0.25, 1, true)[0];
            assert!(at(s.portal + Vec3::Y * 0.5).is_air());
            assert!(at(s.portal - Vec3::Y * 1.4).is_air(), "the pit is open");
            assert!(!at(s.portal - Vec3::Y * 2.4).is_air(), "a floor under the pit");
            let f = s.frames[0].as_vec3() + Vec3::new(0.5, 0.4, 0.5);
            assert_eq!(at(f).material, Material::EndPortalFrame);
        }
    }

    #[test]
    fn the_halls_are_open_from_the_portal_room_to_the_library() {
        let g = Generator::new(7);
        let s = g.stronghold(IVec2::new(0, 0));
        let at = |p: Vec3| g.sample(p - Vec3::splat(0.125), 0.5, 1, true)[0];
        for torch in &s.torches {
            assert!(at(*torch + Vec3::Y * 0.6).is_air(), "{torch} is in a wall");
            assert!(!at(*torch - Vec3::Y * 0.3).is_air(), "{torch} has no floor");
        }
        for chest in &s.chests {
            assert!(at(*chest + Vec3::Y * 0.6).is_air() && !at(*chest - Vec3::Y * 0.3).is_air());
        }
    }
}
