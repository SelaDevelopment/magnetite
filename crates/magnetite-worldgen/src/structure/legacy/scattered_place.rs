// Block placement of desert pyramids, jungle temples, swamp huts and buried treasure.

use crate::generator::HeightmapKind;
use crate::random::{Random, RandomSource, WorldgenRandom, XoroshiroRandomSource};
use crate::structure::geom::{BoundingBox, Direction, Pos, Rotation, shuffle};
use crate::structure::level::{BlockEntity, EntitySpawn, Level};
use crate::structure::ops::{Frame, create_chest_at};
use crate::structure::{Piece, PieceData, PiecePlacer, states};
use magnetite_data::blocks;
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

fn st(name: &str, props: &[(&str, &str)]) -> u32 {
    states::state_with(name, props)
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

// States counted by the heightmap that ignores leaves.
fn motion_flags() -> &'static [bool] {
    static F: OnceLock<Vec<bool>> = OnceLock::new();
    F.get_or_init(|| {
        let tag = crate::grid::tag_states("blocks_motion_in_heightmap_no_leaves");
        tag.iter()
            .enumerate()
            .map(|(s, t)| *t || blocks::fluid(s as u32) != blocks::Fluid::None)
            .collect()
    })
}

// First free y of the motion blocking heightmap without leaves.
fn ground_height(level: &Level<'_, '_>, x: i32, z: i32) -> i32 {
    let flags = motion_flags();
    let mut y = if level.inside(x, z) {
        level.max_y()
    } else {
        let spill = level
            .out
            .spill
            .iter()
            .filter(|(p, _)| p.0 == x && p.2 == z)
            .map(|(p, _)| p.1)
            .max()
            .unwrap_or(level.min_y());
        (level.height(HeightmapKind::WorldSurfaceWg, x, z) - 1)
            .max(spill)
            .min(level.max_y())
    };
    while y >= level.min_y() {
        if flags
            .get(level.get(x, y, z) as usize)
            .copied()
            .unwrap_or(false)
        {
            return y + 1;
        }
        y -= 1;
    }
    level.min_y()
}

// Region random of the level.
fn level_random() -> XoroshiroRandomSource {
    XoroshiroRandomSource::new(1)
}

// Height position and moved box of a scattered piece.
#[derive(Debug)]
struct Ground {
    state: Mutex<(i32, BoundingBox)>,
}

impl Ground {
    fn new(b: BoundingBox) -> Ground {
        Ground {
            state: Mutex::new((-1, b)),
        }
    }

    fn bbox(&self) -> BoundingBox {
        lock(&self.state).1
    }

    // True once the first placement chose the height.
    fn begun(&self) -> bool {
        lock(&self.state).0 != -1
    }

    fn average(
        &self,
        level: &Level<'_, '_>,
        chunk_box: &BoundingBox,
        offset: i32,
    ) -> Option<BoundingBox> {
        let mut s = lock(&self.state);
        if s.0 >= 0 {
            return Some(s.1);
        }
        let b = s.1;
        let (mut total, mut count) = (0, 0);
        for z in b.min_z..=b.max_z {
            for x in b.min_x..=b.max_x {
                if chunk_box.is_inside(x, 64, z) {
                    total += ground_height(level, x, z);
                    count += 1;
                }
            }
        }
        if count == 0 {
            return None;
        }
        s.0 = total / count;
        let dy = s.0 - b.min_y + offset;
        s.1.move_by(0, dy, 0);
        Some(s.1)
    }

    fn lowest(&self, level: &Level<'_, '_>, offset: i32) -> BoundingBox {
        let mut s = lock(&self.state);
        if s.0 >= 0 {
            return s.1;
        }
        let b = s.1;
        let mut low = level.max_y() + 1;
        for z in b.min_z..=b.max_z {
            for x in b.min_x..=b.max_x {
                low = low.min(ground_height(level, x, z));
            }
        }
        s.0 = low;
        let dy = low - b.min_y + offset;
        s.1.move_by(0, dy, 0);
        s.1
    }
}

struct Pen<'a, 'l, 'g> {
    f: Frame,
    lv: &'a mut Level<'l, 'g>,
}

impl Pen<'_, '_, '_> {
    fn put(&mut self, s: u32, x: i32, y: i32, z: i32) {
        self.f.place_block(self.lv, s, x, y, z);
    }

    fn fill(&mut self, c: [i32; 6], edge: u32, fill: u32, skip: bool) {
        self.f.generate_box(
            self.lv, c[0], c[1], c[2], c[3], c[4], c[5], edge, fill, skip,
        );
    }

    fn solid(&mut self, c: [i32; 6], s: u32) {
        self.fill(c, s, s, false);
    }

    fn air(&mut self, c: [i32; 6]) {
        self.f
            .generate_air_box(self.lv, c[0], c[1], c[2], c[3], c[4], c[5]);
    }
}

fn pos_long(p: Pos) -> i64 {
    ((p.0 as i64 & 0x3FF_FFFF) << 38) | ((p.2 as i64 & 0x3FF_FFFF) << 12) | (p.1 as i64 & 0xFFF)
}

const SUSPICIOUS: &str = "minecraft:archaeology/desert_pyramid";

fn suspicious_sand(level: &mut Level<'_, '_>, chunk_box: &BoundingBox, p: Pos) {
    if chunk_box.is_inside(p.0, p.1, p.2) {
        level.set(p.0, p.1, p.2, states::state("minecraft:suspicious_sand"));
        let mut be = BlockEntity::new(p, "minecraft:brushable_block");
        be.set_loot(SUSPICIOUS, pos_long(p));
        level.out.put_block_entity(be);
    }
}

/// Desert pyramid piece.
#[derive(Debug)]
pub struct DesertPyramid {
    ground: Ground,
    chests: [AtomicBool; 4],
    sand: Mutex<Vec<Pos>>,
    roof: Mutex<Pos>,
}

impl DesertPyramid {
    /// Piece data for a pyramid box.
    pub fn data(bbox: BoundingBox) -> PieceData {
        PieceData::Custom(Arc::new(DesertPyramid {
            ground: Ground::new(bbox),
            chests: Default::default(),
            sand: Mutex::new(Vec::new()),
            roof: Mutex::new((0, 0, 0)),
        }))
    }

    fn after_place(&self, level: &mut Level<'_, '_>, chunk_box: &BoundingBox) {
        let bbox = self.ground.bbox();
        let mut unique: BTreeSet<(i32, i32, i32)> = BTreeSet::new();
        for p in lock(&self.sand).iter() {
            unique.insert((p.1, p.2, p.0));
        }
        let roof = *lock(&self.roof);
        suspicious_sand(level, chunk_box, roof);
        let mut list: Vec<Pos> = unique.iter().map(|k| (k.2, k.0, k.1)).collect();
        let c = bbox.center();
        let mut r = Random::new(true, level.sg.seed())
            .fork_positional()
            .at(c.0, c.1, c.2);
        shuffle(&mut list, &mut r);
        let mut left = (list.len() as i32).min(r.next_int_range(5, 8));
        for p in list {
            if left > 0 {
                left -= 1;
                suspicious_sand(level, chunk_box, p);
            } else if chunk_box.is_inside(p.0, p.1, p.2) {
                level.set(p.0, p.1, p.2, states::state("minecraft:sand"));
            }
        }
    }

    fn roof_piece(&self, pen: &mut Pen<'_, '_, '_>, x: i32, y: i32, z: i32) {
        let s = if level_random().next_float() < 0.33 {
            states::state("minecraft:sandstone")
        } else {
            states::state("minecraft:sand")
        };
        pen.put(s, x, y, z);
    }

    fn collapsed_roof(&self, pen: &mut Pen<'_, '_, '_>, c: [i32; 5]) {
        let [x0, y0, z0, x1, z1] = c;
        for x in x0..=x1 {
            for z in z0..=z1 {
                self.roof_piece(pen, x, y0, z);
            }
        }
        let w = pen.f.world_pos(x0, y0, z0);
        let mut r = Random::new(true, pen.lv.sg.seed())
            .fork_positional()
            .at(w.0, w.1, w.2);
        let rx = r.next_int_between_inclusive(x0, x1);
        let rz = r.next_int_between_inclusive(z0, z1);
        *lock(&self.roof) = (
            pen.f.world_x(rx, rz),
            pen.f.world_y(y0),
            pen.f.world_z(rx, rz),
        );
    }

    fn sand_at(&self, pen: &Pen<'_, '_, '_>, x: i32, y: i32, z: i32) {
        lock(&self.sand).push(pen.f.world_pos(x, y, z));
    }

    fn sand_box(&self, pen: &Pen<'_, '_, '_>, c: [i32; 6]) {
        for y in c[1]..=c[4] {
            for x in c[0]..=c[3] {
                for z in c[2]..=c[5] {
                    self.sand_at(pen, x, y, z);
                }
            }
        }
    }

    fn cellar_stairs(&self, pen: &mut Pen<'_, '_, '_>, c: Pos) {
        let (x, y, z) = c;
        let stairs = states::rotate(states::state("minecraft:sandstone_stairs"), Rotation::Ccw90);
        pen.put(stairs, 13, -1, 17);
        pen.put(stairs, 14, -2, 17);
        pen.put(stairs, 15, -3, 17);
        let sand = states::state("minecraft:sand");
        let stone = states::state("minecraft:sandstone");
        let variant = level_random().next_bool();
        pen.put(sand, x - 4, y + 4, z + 4);
        pen.put(sand, x - 3, y + 4, z + 4);
        pen.put(sand, x - 2, y + 4, z + 4);
        pen.put(sand, x - 1, y + 4, z + 4);
        pen.put(sand, x, y + 4, z + 4);
        pen.put(sand, x - 2, y + 3, z + 4);
        pen.put(if variant { sand } else { stone }, x - 1, y + 3, z + 4);
        pen.put(if !variant { sand } else { stone }, x, y + 3, z + 4);
        pen.put(sand, x - 1, y + 2, z + 4);
        pen.put(stone, x, y + 2, z + 4);
        pen.put(sand, x, y + 1, z + 4);
    }

    fn cellar_room(&self, pen: &mut Pen<'_, '_, '_>, c: Pos) {
        let (x, y, z) = c;
        let cut = states::state("minecraft:cut_sandstone");
        let glyph = states::state("minecraft:chiseled_sandstone");
        let rings = |pen: &mut Pen<'_, '_, '_>, yy: i32, s: u32| {
            pen.fill([x - 3, yy, z - 3, x - 3, yy, z + 2], s, s, true);
            pen.fill([x + 3, yy, z - 3, x + 3, yy, z + 2], s, s, true);
            pen.fill([x - 3, yy, z - 3, x + 3, yy, z - 2], s, s, true);
            pen.fill([x - 3, yy, z + 3, x + 3, yy, z + 3], s, s, true);
        };
        rings(pen, y + 1, cut);
        rings(pen, y + 2, glyph);
        rings(pen, -1, cut);
        self.sand_box(pen, [x - 2, y + 1, z - 2, x + 2, y + 3, z + 2]);
        self.collapsed_roof(pen, [x - 2, y + 4, z - 2, x + 2, z + 2]);
        let orange = states::state("minecraft:orange_terracotta");
        let blue = states::state("minecraft:blue_terracotta");
        pen.put(blue, x, y, z);
        pen.put(orange, x + 1, y, z - 1);
        pen.put(orange, x + 1, y, z + 1);
        pen.put(orange, x - 1, y, z - 1);
        pen.put(orange, x - 1, y, z + 1);
        pen.put(orange, x + 2, y, z);
        pen.put(orange, x - 2, y, z);
        pen.put(orange, x, y, z + 2);
        pen.put(orange, x, y, z - 2);
        pen.put(orange, x + 3, y, z);
        self.sand_at(pen, x + 3, y + 1, z);
        self.sand_at(pen, x + 3, y + 2, z);
        pen.put(cut, x + 4, y + 1, z);
        pen.put(glyph, x + 4, y + 2, z);
        pen.put(orange, x - 3, y, z);
        self.sand_at(pen, x - 3, y + 1, z);
        self.sand_at(pen, x - 3, y + 2, z);
        pen.put(cut, x - 4, y + 1, z);
        pen.put(glyph, x - 4, y + 2, z);
        pen.put(orange, x, y, z + 3);
        self.sand_at(pen, x, y + 1, z + 3);
        self.sand_at(pen, x, y + 2, z + 3);
        pen.put(orange, x, y, z - 3);
        self.sand_at(pen, x, y + 1, z - 3);
        self.sand_at(pen, x, y + 2, z - 3);
        pen.put(cut, x, y + 1, z - 4);
        pen.put(glyph, x, -2, z - 4);
    }
}

// Size and height fields every scattered piece saves.
fn scattered_fields(ground: &Ground, piece: &Piece, tag: &mut magnetite_nbt::Compound) {
    use magnetite_nbt::Tag;
    let b = piece.bbox;
    let (sx, sz) = (b.max_x - b.min_x + 1, b.max_z - b.min_z + 1);
    let along_x = matches!(piece.orientation, Some(Direction::West | Direction::East));
    let (width, depth) = if along_x { (sz, sx) } else { (sx, sz) };
    tag.insert("Width".into(), Tag::Int(width));
    tag.insert("Height".into(), Tag::Int(b.max_y - b.min_y + 1));
    tag.insert("Depth".into(), Tag::Int(depth));
    tag.insert("HPos".into(), Tag::Int(lock(&ground.state).0));
}

fn flag_tag(tag: &mut magnetite_nbt::Compound, key: &str, v: &AtomicBool) {
    tag.insert(
        key.into(),
        magnetite_nbt::Tag::from(v.load(Ordering::Relaxed)),
    );
}

/// Piece data of a saved scattered piece or buried treasure.
pub(in crate::structure) fn load(
    kind: &str,
    bbox: BoundingBox,
    tag: &magnetite_nbt::Compound,
) -> PieceData {
    use crate::structure::load::{flag, int};
    let ground = Ground {
        state: Mutex::new((int(tag, "HPos"), bbox)),
    };
    let placed = |key: &str| AtomicBool::new(flag(tag, key));
    match kind {
        "tedp" => PieceData::Custom(Arc::new(DesertPyramid {
            ground,
            chests: [0, 1, 2, 3].map(|i| placed(&format!("hasPlacedChest{i}"))),
            sand: Mutex::new(Vec::new()),
            roof: Mutex::new((0, 0, 0)),
        })),
        "tejp" => PieceData::Custom(Arc::new(JungleTemple {
            ground,
            main_chest: placed("placedMainChest"),
            hidden_chest: placed("placedHiddenChest"),
            trap1: placed("placedTrap1"),
            trap2: placed("placedTrap2"),
        })),
        "tesh" => PieceData::Custom(Arc::new(SwampHut {
            ground,
            witch: placed("Witch"),
            cat: placed("Cat"),
        })),
        _ => BuriedTreasure::data(),
    }
}

impl PiecePlacer for DesertPyramid {
    fn begun(&self) -> bool {
        self.ground.begun()
    }

    fn save(&self, piece: &Piece, tag: &mut magnetite_nbt::Compound) -> bool {
        scattered_fields(&self.ground, piece, tag);
        for (i, c) in self.chests.iter().enumerate() {
            flag_tag(tag, &format!("hasPlacedChest{i}"), c);
        }
        true
    }

    fn place(
        &self,
        piece: &Piece,
        level: &mut Level<'_, '_>,
        random: &mut WorldgenRandom,
        chunk_box: &BoundingBox,
        _reference: Pos,
    ) {
        let offset = -random.next_int_bound(3);
        let bbox = self.ground.lowest(level, offset);
        let f = Frame::with(bbox, piece.orientation, chunk_box);
        self.body(&mut Pen { f, lv: level }, random);
        self.after_place(level, chunk_box);
    }
}

impl DesertPyramid {
    fn body(&self, p: &mut Pen<'_, '_, '_>, random: &mut WorldgenRandom) {
        let (w, d) = (21, 21);
        let stone = states::state("minecraft:sandstone");
        let cut = states::state("minecraft:cut_sandstone");
        let glyph = states::state("minecraft:chiseled_sandstone");
        let orange = states::state("minecraft:orange_terracotta");
        let blue = states::state("minecraft:blue_terracotta");
        let air = 0;
        p.solid([0, -4, 0, w - 1, 0, d - 1], stone);
        for i in 1..=9 {
            p.solid([i, i, i, w - 1 - i, i, d - 1 - i], stone);
            p.solid([i + 1, i, i + 1, w - 2 - i, i, d - 2 - i], air);
        }
        for x in 0..w {
            for z in 0..d {
                p.f.fill_column_down(p.lv, stone, x, -5, z);
            }
        }
        let stairs = |f: &str| st("minecraft:sandstone_stairs", &[("facing", f)]);
        let (north, south, east, west) = (
            stairs("north"),
            stairs("south"),
            stairs("east"),
            stairs("west"),
        );
        p.fill([0, 0, 0, 4, 9, 4], stone, air, false);
        p.solid([1, 10, 1, 3, 10, 3], stone);
        p.put(north, 2, 10, 0);
        p.put(south, 2, 10, 4);
        p.put(east, 0, 10, 2);
        p.put(west, 4, 10, 2);
        p.fill([w - 5, 0, 0, w - 1, 9, 4], stone, air, false);
        p.solid([w - 4, 10, 1, w - 2, 10, 3], stone);
        p.put(north, w - 3, 10, 0);
        p.put(south, w - 3, 10, 4);
        p.put(east, w - 5, 10, 2);
        p.put(west, w - 1, 10, 2);
        p.fill([8, 0, 0, 12, 4, 4], stone, air, false);
        p.solid([9, 1, 0, 11, 3, 4], air);
        for c in [(9, 1), (9, 2), (9, 3), (10, 3), (11, 3), (11, 2), (11, 1)] {
            p.put(cut, c.0, c.1, 1);
        }
        p.fill([4, 1, 1, 8, 3, 3], stone, air, false);
        p.solid([4, 1, 2, 8, 2, 2], air);
        p.fill([12, 1, 1, 16, 3, 3], stone, air, false);
        p.solid([12, 1, 2, 16, 2, 2], air);
        p.solid([5, 4, 5, w - 6, 4, d - 6], stone);
        p.solid([9, 4, 9, 11, 4, 11], air);
        p.solid([8, 1, 8, 8, 3, 8], cut);
        p.solid([12, 1, 8, 12, 3, 8], cut);
        p.solid([8, 1, 12, 8, 3, 12], cut);
        p.solid([12, 1, 12, 12, 3, 12], cut);
        p.solid([1, 1, 5, 4, 4, 11], stone);
        p.solid([w - 5, 1, 5, w - 2, 4, 11], stone);
        p.solid([6, 7, 9, 6, 7, 11], stone);
        p.solid([w - 7, 7, 9, w - 7, 7, 11], stone);
        p.solid([5, 5, 9, 5, 7, 11], cut);
        p.solid([w - 6, 5, 9, w - 6, 7, 11], cut);
        p.put(air, 5, 5, 10);
        p.put(air, 5, 6, 10);
        p.put(air, 6, 6, 10);
        p.put(air, w - 6, 5, 10);
        p.put(air, w - 6, 6, 10);
        p.put(air, w - 7, 6, 10);
        p.solid([2, 4, 4, 2, 6, 4], air);
        p.solid([w - 3, 4, 4, w - 3, 6, 4], air);
        p.put(north, 2, 4, 5);
        p.put(north, 2, 3, 4);
        p.put(north, w - 3, 4, 5);
        p.put(north, w - 3, 3, 4);
        p.solid([1, 1, 3, 2, 2, 3], stone);
        p.solid([w - 3, 1, 3, w - 2, 2, 3], stone);
        p.put(stone, 1, 1, 2);
        p.put(stone, w - 2, 1, 2);
        let slab = states::state("minecraft:sandstone_slab");
        p.put(slab, 1, 2, 2);
        p.put(slab, w - 2, 2, 2);
        p.put(west, 2, 1, 2);
        p.put(east, w - 3, 1, 2);
        p.solid([4, 3, 5, 4, 3, 17], stone);
        p.solid([w - 5, 3, 5, w - 5, 3, 17], stone);
        p.solid([3, 1, 5, 4, 2, 16], air);
        p.solid([w - 6, 1, 5, w - 5, 2, 16], air);
        for z in (5..=17).step_by(2) {
            p.put(cut, 4, 1, z);
            p.put(glyph, 4, 2, z);
            p.put(cut, w - 5, 1, z);
            p.put(glyph, w - 5, 2, z);
        }
        for c in [
            (10, 7),
            (10, 8),
            (9, 9),
            (11, 9),
            (8, 10),
            (12, 10),
            (7, 10),
            (13, 10),
            (9, 11),
            (11, 11),
            (10, 12),
            (10, 13),
        ] {
            p.put(orange, c.0, 0, c.1);
        }
        p.put(blue, 10, 0, 10);
        for x in [0, w - 1] {
            // rows from y 2 to 8 over z 1 to 3
            let rows = ["cOc", "cOc", "OgO", "cOc", "OgO", "OOO", "ccc"];
            for (i, row) in rows.iter().enumerate() {
                for (j, ch) in row.chars().enumerate() {
                    p.put(pick(ch, cut, orange, glyph), x, 2 + i as i32, 1 + j as i32);
                }
            }
        }
        for x in [2, w - 3] {
            let rows = ["cOc", "cOc", "OgO", "cOc", "OgO", "OOO", "ccc"];
            for (i, row) in rows.iter().enumerate() {
                for (j, ch) in row.chars().enumerate() {
                    p.put(
                        pick(ch, cut, orange, glyph),
                        x - 1 + j as i32,
                        2 + i as i32,
                        0,
                    );
                }
            }
        }
        p.solid([8, 4, 0, 12, 6, 0], cut);
        p.put(air, 8, 6, 0);
        p.put(air, 12, 6, 0);
        p.put(orange, 9, 5, 0);
        p.put(glyph, 10, 5, 0);
        p.put(orange, 11, 5, 0);
        p.solid([8, -14, 8, 12, -11, 12], cut);
        p.solid([8, -10, 8, 12, -10, 12], glyph);
        p.solid([8, -9, 8, 12, -9, 12], cut);
        p.solid([8, -8, 8, 12, -1, 12], stone);
        p.solid([9, -11, 9, 11, -1, 11], air);
        p.put(states::state("minecraft:stone_pressure_plate"), 10, -11, 10);
        p.fill(
            [9, -13, 9, 11, -13, 11],
            states::state("minecraft:tnt"),
            air,
            false,
        );
        p.put(air, 8, -11, 10);
        p.put(air, 8, -10, 10);
        p.put(glyph, 7, -10, 10);
        p.put(cut, 7, -11, 10);
        p.put(air, 12, -11, 10);
        p.put(air, 12, -10, 10);
        p.put(glyph, 13, -10, 10);
        p.put(cut, 13, -11, 10);
        p.put(air, 10, -11, 8);
        p.put(air, 10, -10, 8);
        p.put(glyph, 10, -10, 7);
        p.put(cut, 10, -11, 7);
        p.put(air, 10, -11, 12);
        p.put(air, 10, -10, 12);
        p.put(glyph, 10, -10, 13);
        p.put(cut, 10, -11, 13);
        for dir in Direction::HORIZONTAL {
            let i = dir.data_2d() as usize;
            if !self.chests[i].load(Ordering::Relaxed) {
                let ok = p.f.create_chest(
                    p.lv,
                    random,
                    10 + dir.step_x() * 2,
                    -11,
                    10 + dir.step_z() * 2,
                    "minecraft:chests/desert_pyramid",
                );
                self.chests[i].store(ok, Ordering::Relaxed);
            }
        }
        let center = (16, -4, 13);
        self.cellar_stairs(p, center);
        self.cellar_room(p, center);
    }
}

fn pick(ch: char, cut: u32, orange: u32, glyph: u32) -> u32 {
    match ch {
        'c' => cut,
        'O' => orange,
        _ => glyph,
    }
}

/// Jungle temple piece.
#[derive(Debug)]
pub struct JungleTemple {
    ground: Ground,
    main_chest: AtomicBool,
    hidden_chest: AtomicBool,
    trap1: AtomicBool,
    trap2: AtomicBool,
}

impl JungleTemple {
    /// Piece data for a temple box.
    pub fn data(bbox: BoundingBox) -> PieceData {
        PieceData::Custom(Arc::new(JungleTemple {
            ground: Ground::new(bbox),
            main_chest: AtomicBool::new(false),
            hidden_chest: AtomicBool::new(false),
            trap1: AtomicBool::new(false),
            trap2: AtomicBool::new(false),
        }))
    }
}

struct Temple<'a, 'l, 'g, 'r> {
    p: Pen<'a, 'l, 'g>,
    r: &'r mut WorldgenRandom,
    cobble: u32,
    mossy: u32,
}

impl Temple<'_, '_, '_, '_> {
    fn stone(&mut self, c: [i32; 6]) {
        let (cobble, mossy) = (self.cobble, self.mossy);
        let Temple { p, r, .. } = self;
        p.f.generate_box_select(
            p.lv,
            c[0],
            c[1],
            c[2],
            c[3],
            c[4],
            c[5],
            false,
            &mut **r,
            |r, _, _, _, _| if r.next_float() < 0.4 { cobble } else { mossy },
        );
    }
}

impl PiecePlacer for JungleTemple {
    fn begun(&self) -> bool {
        self.ground.begun()
    }

    fn save(&self, piece: &Piece, tag: &mut magnetite_nbt::Compound) -> bool {
        scattered_fields(&self.ground, piece, tag);
        flag_tag(tag, "placedMainChest", &self.main_chest);
        flag_tag(tag, "placedHiddenChest", &self.hidden_chest);
        flag_tag(tag, "placedTrap1", &self.trap1);
        flag_tag(tag, "placedTrap2", &self.trap2);
        true
    }

    fn place(
        &self,
        piece: &Piece,
        level: &mut Level<'_, '_>,
        random: &mut WorldgenRandom,
        chunk_box: &BoundingBox,
        _reference: Pos,
    ) {
        let Some(bbox) = self.ground.average(level, chunk_box, 0) else {
            return;
        };
        let f = Frame::with(bbox, piece.orientation, chunk_box);
        let mut t = Temple {
            p: Pen { f, lv: level },
            r: random,
            cobble: states::state("minecraft:cobblestone"),
            mossy: states::state("minecraft:mossy_cobblestone"),
        };
        self.body(&mut t);
    }
}

impl JungleTemple {
    fn body(&self, t: &mut Temple<'_, '_, '_, '_>) {
        let mossy = t.mossy;
        let chisel = states::state("minecraft:chiseled_stone_bricks");
        let stairs = |f: &str| st("minecraft:cobblestone_stairs", &[("facing", f)]);
        let (east, west, south, north) = (
            stairs("east"),
            stairs("west"),
            stairs("south"),
            stairs("north"),
        );
        let hook = |f: &str| {
            st(
                "minecraft:tripwire_hook",
                &[("facing", f), ("attached", "true")],
            )
        };
        let wire_ew = st(
            "minecraft:tripwire",
            &[("east", "true"), ("west", "true"), ("attached", "true")],
        );
        let wire_ns = st(
            "minecraft:tripwire",
            &[("north", "true"), ("south", "true"), ("attached", "true")],
        );
        let rs = |props: &[(&str, &str)]| st("minecraft:redstone_wire", props);
        let ns = rs(&[("north", "side"), ("south", "side")]);
        for c in [
            [0, -4, 0, 11, 0, 14],
            [2, 1, 2, 9, 2, 2],
            [2, 1, 12, 9, 2, 12],
            [2, 1, 3, 2, 2, 11],
            [9, 1, 3, 9, 2, 11],
            [1, 3, 1, 10, 6, 1],
            [1, 3, 13, 10, 6, 13],
            [1, 3, 2, 1, 6, 12],
            [10, 3, 2, 10, 6, 12],
            [2, 3, 2, 9, 3, 12],
            [2, 6, 2, 9, 6, 12],
            [3, 7, 3, 8, 7, 11],
            [4, 8, 4, 7, 8, 10],
        ] {
            t.stone(c);
        }
        for c in [
            [3, 1, 3, 8, 2, 11],
            [4, 3, 6, 7, 3, 9],
            [2, 4, 2, 9, 5, 12],
            [4, 6, 5, 7, 6, 9],
            [5, 7, 6, 6, 7, 8],
            [5, 1, 2, 6, 2, 2],
            [5, 2, 12, 6, 2, 12],
            [5, 5, 1, 6, 5, 1],
            [5, 5, 13, 6, 5, 13],
        ] {
            t.p.air(c);
        }
        for (x, y, z) in [(1, 5, 5), (10, 5, 5), (1, 5, 9), (10, 5, 9)] {
            t.p.put(0, x, y, z);
        }
        for z in [0, 14] {
            for x in [2, 4, 7, 9] {
                t.stone([x, 4, z, x, 5, z]);
            }
        }
        t.stone([5, 6, 0, 6, 6, 0]);
        for x in [0, 11] {
            for z in (2..=12).step_by(2) {
                t.stone([x, 4, z, x, 5, z]);
            }
            t.stone([x, 6, 5, x, 6, 5]);
            t.stone([x, 6, 9, x, 6, 9]);
        }
        for c in [
            [2, 7, 2, 2, 9, 2],
            [9, 7, 2, 9, 9, 2],
            [2, 7, 12, 2, 9, 12],
            [9, 7, 12, 9, 9, 12],
            [4, 9, 4, 4, 9, 4],
            [7, 9, 4, 7, 9, 4],
            [4, 9, 10, 4, 9, 10],
            [7, 9, 10, 7, 9, 10],
            [5, 9, 7, 6, 9, 7],
        ] {
            t.stone(c);
        }
        for (s, x, y, z) in [
            (north, 5, 9, 6),
            (north, 6, 9, 6),
            (south, 5, 9, 8),
            (south, 6, 9, 8),
            (north, 4, 0, 0),
            (north, 5, 0, 0),
            (north, 6, 0, 0),
            (north, 7, 0, 0),
            (north, 4, 1, 8),
            (north, 4, 2, 9),
            (north, 4, 3, 10),
            (north, 7, 1, 8),
            (north, 7, 2, 9),
            (north, 7, 3, 10),
        ] {
            t.p.put(s, x, y, z);
        }
        for c in [
            [4, 1, 9, 4, 1, 9],
            [7, 1, 9, 7, 1, 9],
            [4, 1, 10, 7, 2, 10],
            [5, 4, 5, 6, 4, 5],
        ] {
            t.stone(c);
        }
        t.p.put(east, 4, 4, 5);
        t.p.put(west, 7, 4, 5);
        for i in 0..4 {
            t.p.put(south, 5, -i, 6 + i);
            t.p.put(south, 6, -i, 6 + i);
            t.p.air([5, -i, 7 + i, 6, -i, 9 + i]);
        }
        t.p.air([1, -3, 12, 10, -1, 13]);
        t.p.air([1, -3, 1, 3, -1, 13]);
        t.p.air([1, -3, 1, 9, -1, 5]);
        for z in (1..=13).step_by(2) {
            t.stone([1, -3, z, 1, -2, z]);
        }
        for z in (2..=12).step_by(2) {
            t.stone([1, -1, z, 3, -1, z]);
        }
        for c in [
            [2, -2, 1, 5, -2, 1],
            [7, -2, 1, 9, -2, 1],
            [6, -3, 1, 6, -3, 1],
            [6, -1, 1, 6, -1, 1],
        ] {
            t.stone(c);
        }
        t.p.put(hook("east"), 1, -3, 8);
        t.p.put(hook("west"), 4, -3, 8);
        t.p.put(wire_ew, 2, -3, 8);
        t.p.put(wire_ew, 3, -3, 8);
        for z in [7, 6, 5, 4, 3, 2] {
            t.p.put(ns, 5, -3, z);
        }
        t.p.put(rs(&[("north", "side"), ("west", "side")]), 5, -3, 1);
        t.p.put(rs(&[("east", "side"), ("west", "side")]), 4, -3, 1);
        t.p.put(mossy, 3, -3, 1);
        if !self.trap1.load(Ordering::Relaxed) {
            let ok = self.dispenser(t, 3, -2, 1, Direction::North);
            self.trap1.store(ok, Ordering::Relaxed);
        }
        let vine = |side: &str| st("minecraft:vine", &[(side, "true")]);
        t.p.put(vine("south"), 3, -2, 2);
        t.p.put(hook("north"), 7, -3, 1);
        t.p.put(hook("south"), 7, -3, 5);
        t.p.put(wire_ns, 7, -3, 2);
        t.p.put(wire_ns, 7, -3, 3);
        t.p.put(wire_ns, 7, -3, 4);
        t.p.put(rs(&[("east", "side"), ("west", "side")]), 8, -3, 6);
        t.p.put(rs(&[("west", "side"), ("south", "side")]), 9, -3, 6);
        t.p.put(rs(&[("north", "side"), ("south", "up")]), 9, -3, 5);
        t.p.put(mossy, 9, -3, 4);
        t.p.put(ns, 9, -2, 4);
        if !self.trap2.load(Ordering::Relaxed) {
            let ok = self.dispenser(t, 9, -2, 3, Direction::West);
            self.trap2.store(ok, Ordering::Relaxed);
        }
        t.p.put(vine("east"), 8, -1, 3);
        t.p.put(vine("east"), 8, -2, 3);
        if !self.main_chest.load(Ordering::Relaxed) {
            let ok = self.chest(t, 8, -3, 3);
            self.main_chest.store(ok, Ordering::Relaxed);
        }
        for (x, y, z) in [
            (9, -3, 2),
            (8, -3, 1),
            (4, -3, 5),
            (5, -2, 5),
            (5, -1, 5),
            (6, -3, 5),
            (7, -2, 5),
            (7, -1, 5),
            (8, -3, 5),
        ] {
            t.p.put(mossy, x, y, z);
        }
        t.stone([9, -1, 1, 9, -1, 5]);
        t.p.air([8, -3, 8, 10, -1, 10]);
        t.p.put(chisel, 8, -2, 11);
        t.p.put(chisel, 9, -2, 11);
        t.p.put(chisel, 10, -2, 11);
        let lever = st("minecraft:lever", &[("facing", "north"), ("face", "wall")]);
        t.p.put(lever, 8, -2, 12);
        t.p.put(lever, 9, -2, 12);
        t.p.put(lever, 10, -2, 12);
        t.stone([8, -3, 8, 8, -3, 10]);
        t.stone([10, -3, 8, 10, -3, 10]);
        t.p.put(mossy, 10, -2, 9);
        t.p.put(ns, 8, -2, 9);
        t.p.put(ns, 8, -2, 10);
        t.p.put(
            rs(&[
                ("north", "side"),
                ("south", "side"),
                ("east", "side"),
                ("west", "side"),
            ]),
            10,
            -1,
            9,
        );
        let piston = |f: &str| st("minecraft:sticky_piston", &[("facing", f)]);
        t.p.put(piston("up"), 9, -2, 8);
        t.p.put(piston("west"), 10, -2, 8);
        t.p.put(piston("west"), 10, -1, 8);
        t.p.put(st("minecraft:repeater", &[("facing", "north")]), 10, -2, 10);
        if !self.hidden_chest.load(Ordering::Relaxed) {
            let ok = self.chest(t, 9, -3, 10);
            self.hidden_chest.store(ok, Ordering::Relaxed);
        }
    }

    fn dispenser(
        &self,
        t: &mut Temple<'_, '_, '_, '_>,
        x: i32,
        y: i32,
        z: i32,
        f: Direction,
    ) -> bool {
        t.p.f.create_dispenser(
            t.p.lv,
            &mut *t.r,
            x,
            y,
            z,
            f,
            "minecraft:chests/jungle_temple_dispenser",
        )
    }

    fn chest(&self, t: &mut Temple<'_, '_, '_, '_>, x: i32, y: i32, z: i32) -> bool {
        t.p.f
            .create_chest(t.p.lv, &mut *t.r, x, y, z, "minecraft:chests/jungle_temple")
    }
}

/// Swamp hut piece.
#[derive(Debug)]
pub struct SwampHut {
    ground: Ground,
    witch: AtomicBool,
    cat: AtomicBool,
}

impl SwampHut {
    /// Piece data for a hut box.
    pub fn data(bbox: BoundingBox) -> PieceData {
        PieceData::Custom(Arc::new(SwampHut {
            ground: Ground::new(bbox),
            witch: AtomicBool::new(false),
            cat: AtomicBool::new(false),
        }))
    }
}

impl PiecePlacer for SwampHut {
    fn begun(&self) -> bool {
        self.ground.begun()
    }

    fn save(&self, piece: &Piece, tag: &mut magnetite_nbt::Compound) -> bool {
        scattered_fields(&self.ground, piece, tag);
        flag_tag(tag, "Witch", &self.witch);
        flag_tag(tag, "Cat", &self.cat);
        true
    }

    fn place(
        &self,
        piece: &Piece,
        level: &mut Level<'_, '_>,
        _random: &mut WorldgenRandom,
        chunk_box: &BoundingBox,
        _reference: Pos,
    ) {
        let Some(bbox) = self.ground.average(level, chunk_box, 0) else {
            return;
        };
        let f = Frame::with(bbox, piece.orientation, chunk_box);
        let mut p = Pen { f, lv: level };
        let planks = states::state("minecraft:spruce_planks");
        let log = states::state("minecraft:oak_log");
        let fence = states::state("minecraft:oak_fence");
        for c in [
            [1, 1, 1, 5, 1, 7],
            [1, 4, 2, 5, 4, 7],
            [2, 1, 0, 4, 1, 0],
            [2, 2, 2, 3, 3, 2],
            [1, 2, 3, 1, 3, 6],
            [5, 2, 3, 5, 3, 6],
            [2, 2, 7, 4, 3, 7],
        ] {
            p.solid(c, planks);
        }
        for c in [
            [1, 0, 2, 1, 3, 2],
            [5, 0, 2, 5, 3, 2],
            [1, 0, 7, 1, 3, 7],
            [5, 0, 7, 5, 3, 7],
        ] {
            p.solid(c, log);
        }
        p.put(fence, 2, 3, 2);
        p.put(fence, 3, 3, 7);
        p.put(0, 1, 3, 4);
        p.put(0, 5, 3, 4);
        p.put(0, 5, 3, 5);
        p.put(states::state("minecraft:potted_red_mushroom"), 1, 3, 5);
        p.put(states::state("minecraft:crafting_table"), 3, 2, 6);
        p.put(states::state("minecraft:cauldron"), 4, 2, 6);
        p.put(fence, 1, 2, 1);
        p.put(fence, 5, 2, 1);
        let stairs = |f: &str, shape: &str| {
            st(
                "minecraft:spruce_stairs",
                &[("facing", f), ("shape", shape)],
            )
        };
        let (north, east, west, south) = (
            stairs("north", "straight"),
            stairs("east", "straight"),
            stairs("west", "straight"),
            stairs("south", "straight"),
        );
        p.solid([0, 4, 1, 6, 4, 1], north);
        p.solid([0, 4, 2, 0, 4, 7], east);
        p.solid([6, 4, 2, 6, 4, 7], west);
        p.solid([0, 4, 8, 6, 4, 8], south);
        p.put(stairs("north", "outer_right"), 0, 4, 1);
        p.put(stairs("north", "outer_left"), 6, 4, 1);
        p.put(stairs("south", "outer_left"), 0, 4, 8);
        p.put(stairs("south", "outer_right"), 6, 4, 8);
        for z in [2, 7] {
            for x in [1, 5] {
                p.f.fill_column_down(p.lv, log, x, -1, z);
            }
        }
        let pos = p.f.world_pos(2, 2, 5);
        if !self.witch.load(Ordering::Relaxed) && chunk_box.is_inside(pos.0, pos.1, pos.2) {
            self.witch.store(true, Ordering::Relaxed);
            spawn(p.lv, "minecraft:witch", pos);
        }
        if !self.cat.load(Ordering::Relaxed) && chunk_box.is_inside(pos.0, pos.1, pos.2) {
            self.cat.store(true, Ordering::Relaxed);
            spawn(p.lv, "minecraft:cat", pos);
        }
    }
}

fn spawn(level: &mut Level<'_, '_>, id: &str, pos: Pos) {
    level.out.entities.push(EntitySpawn::mob(id, pos));
}

/// Buried treasure piece.
#[derive(Debug)]
pub struct BuriedTreasure;

impl BuriedTreasure {
    /// Piece data of a buried treasure.
    pub fn data() -> PieceData {
        PieceData::Custom(Arc::new(BuriedTreasure))
    }
}

fn liquid(s: u32) -> bool {
    states::is_block(s, "water") || states::is_block(s, "lava")
}

impl PiecePlacer for BuriedTreasure {
    fn save(&self, _piece: &Piece, _tag: &mut magnetite_nbt::Compound) -> bool {
        true
    }

    fn place(
        &self,
        piece: &Piece,
        level: &mut Level<'_, '_>,
        random: &mut WorldgenRandom,
        chunk_box: &BoundingBox,
        _reference: Pos,
    ) {
        let (x, z) = (piece.bbox.min_x, piece.bbox.min_z);
        let mut y = level.height(HeightmapKind::OceanFloorWg, x, z);
        while y > level.min_y() {
            let current = level.get(x, y, z);
            let below = level.get(x, y - 1, z);
            if ["sandstone", "stone", "andesite", "granite", "diorite"]
                .iter()
                .any(|n| states::is_block(below, n))
            {
                let soft = if !states::is_air(current) && !liquid(current) {
                    current
                } else {
                    states::state("minecraft:sand")
                };
                for d in Direction::ALL {
                    let r = (x + d.step_x(), y + d.step_y(), z + d.step_z());
                    let rs = level.get(r.0, r.1, r.2);
                    if states::is_air(rs) || liquid(rs) {
                        let br = level.get(r.0, r.1 - 1, r.2);
                        let put = if (states::is_air(br) || liquid(br)) && d != Direction::Up {
                            below
                        } else {
                            soft
                        };
                        level.set(r.0, r.1, r.2, put);
                    }
                }
                create_chest_at(
                    level,
                    chunk_box,
                    random,
                    (x, y, z),
                    "minecraft:chests/buried_treasure",
                    None,
                );
                return;
            }
            y -= 1;
        }
    }
}
