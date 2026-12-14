// Block placement of mineshaft pieces.

use crate::biome::{obfuscate_seed, zoom_quart};
use crate::random::{RandomSource, WorldgenRandom};
use crate::structure::geom::{BoundingBox, Direction, Pos};
use crate::structure::level::{BlockEntity, EntitySpawn, Level};
use crate::structure::ops::Frame;
use crate::structure::{Piece, PiecePlacer, states};
use magnetite_data::blocks;
use magnetite_nbt::{Compound, Tag};
use std::sync::atomic::{AtomicBool, Ordering};

const LOOT: &str = "minecraft:chests/abandoned_mineshaft";

/// Kind specific data of a mineshaft piece.
#[derive(Debug)]
pub enum Part {
    /// Room with the boxes of the entrances of its children.
    Room {
        /// Entrance boxes.
        entrances: Vec<BoundingBox>,
    },
    /// Straight corridor.
    Corridor {
        /// Has rails.
        rails: bool,
        /// Has cobwebs and a spawner.
        spider: bool,
        /// Spawner was placed.
        spider_placed: AtomicBool,
        /// Number of five block sections.
        sections: i32,
    },
    /// Crossing of corridors.
    Crossing {
        /// Has two floors.
        two_floored: bool,
    },
    /// Stairs going down.
    Stairs,
}

/// A mineshaft piece that places its own blocks.
#[derive(Debug)]
pub struct Mineshaft {
    /// Mesa variant with dark oak.
    pub mesa: bool,
    /// Kind data.
    pub part: Part,
}

struct Site {
    f: Frame,
    bbox: BoundingBox,
    planks: u32,
    wood: u32,
    fence: u32,
    air: u32,
}

fn is_liquid(s: u32) -> bool {
    matches!(
        states::block_name(s),
        "minecraft:water" | "minecraft:lava" | "minecraft:bubble_column"
    )
}

fn replaceable(s: u32) -> bool {
    states::is_air(s)
        || is_liquid(s)
        || matches!(
            states::block_name(s),
            "minecraft:glow_lichen" | "minecraft:seagrass" | "minecraft:tall_seagrass"
        )
}

fn falling(s: u32) -> bool {
    let n = states::block_name(s);
    matches!(
        n,
        "minecraft:sand"
            | "minecraft:red_sand"
            | "minecraft:gravel"
            | "minecraft:anvil"
            | "minecraft:chipped_anvil"
            | "minecraft:damaged_anvil"
            | "minecraft:dragon_egg"
    ) || n.ends_with("_concrete_powder")
}

fn support_boxes(s: u32) -> Vec<[f64; 6]> {
    match states::block_name(s) {
        n if n.ends_with("_leaves") => Vec::new(),
        "minecraft:mud" | "minecraft:soul_sand" => vec![[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]],
        _ => blocks::collision_boxes(s).to_vec(),
    }
}

fn face_rects(s: u32, d: Direction) -> Vec<[f64; 4]> {
    const E: f64 = 1e-7;
    support_boxes(s)
        .iter()
        .filter_map(|b| match d {
            Direction::Up => (b[4] >= 1.0 - E).then_some([b[0], b[2], b[3], b[5]]),
            Direction::Down => (b[1] <= E).then_some([b[0], b[2], b[3], b[5]]),
            Direction::North => (b[2] <= E).then_some([b[0], b[1], b[3], b[4]]),
            Direction::South => (b[5] >= 1.0 - E).then_some([b[0], b[1], b[3], b[4]]),
            Direction::West => (b[0] <= E).then_some([b[2], b[1], b[5], b[4]]),
            Direction::East => (b[3] >= 1.0 - E).then_some([b[2], b[1], b[5], b[4]]),
        })
        .collect()
}

fn covers(rects: &[[f64; 4]], t: [f64; 4]) -> bool {
    if rects.is_empty() {
        return false;
    }
    let mut xs = vec![t[0], t[2]];
    let mut zs = vec![t[1], t[3]];
    for r in rects {
        xs.extend([r[0], r[2]].into_iter().filter(|v| *v > t[0] && *v < t[2]));
        zs.extend([r[1], r[3]].into_iter().filter(|v| *v > t[1] && *v < t[3]));
    }
    xs.sort_by(|a, b| a.total_cmp(b));
    zs.sort_by(|a, b| a.total_cmp(b));
    for xw in xs.windows(2).filter(|w| w[1] - w[0] > 1e-9) {
        let cx = (xw[0] + xw[1]) / 2.0;
        for zw in zs.windows(2).filter(|w| w[1] - w[0] > 1e-9) {
            let cz = (zw[0] + zw[1]) / 2.0;
            if !rects
                .iter()
                .any(|r| cx > r[0] && cx < r[2] && cz > r[1] && cz < r[3])
            {
                return false;
            }
        }
    }
    true
}

fn face_sturdy(s: u32, d: Direction) -> bool {
    covers(&face_rects(s, d), [0.0, 0.0, 1.0, 1.0])
}

fn can_support_center(s: u32, d: Direction) -> bool {
    covers(&face_rects(s, d), [0.4375, 0.4375, 0.5625, 0.5625])
}

fn step(p: Pos, d: Direction) -> Pos {
    (p.0 + d.step_x(), p.1 + d.step_y(), p.2 + d.step_z())
}

impl Site {
    fn new(piece: &Piece, chunk_box: &BoundingBox, mesa: bool) -> Site {
        let (planks, wood, fence) = if mesa {
            ("dark_oak_planks", "dark_oak_log", "dark_oak_fence")
        } else {
            ("oak_planks", "oak_log", "oak_fence")
        };
        Site {
            f: Frame::new(piece, chunk_box),
            bbox: piece.bbox,
            planks: states::state(planks),
            wood: states::state(wood),
            fence: states::state(fence),
            air: states::state("cave_air"),
        }
    }

    fn can_replace(&self, level: &Level<'_, '_>, x: i32, y: i32, z: i32) -> bool {
        let n = states::block_name(self.f.get_block(level, x, y, z));
        n != states::block_name(self.planks)
            && n != states::block_name(self.wood)
            && n != states::block_name(self.fence)
            && n != "minecraft:iron_chain"
    }

    fn put(&self, level: &mut Level<'_, '_>, state: u32, x: i32, y: i32, z: i32) {
        self.f
            .place_block_with(level, state, x, y, z, |lv, x, y, z| {
                self.can_replace(lv, x, y, z)
            });
    }

    fn gen_box(&self, level: &mut Level<'_, '_>, a: [i32; 6], edge: u32, fill: u32) {
        for y in a[1]..=a[4] {
            for x in a[0]..=a[3] {
                for z in a[2]..=a[5] {
                    let inner =
                        y != a[1] && y != a[4] && x != a[0] && x != a[3] && z != a[2] && z != a[5];
                    self.put(level, if inner { fill } else { edge }, x, y, z);
                }
            }
        }
    }

    fn air_box(&self, level: &mut Level<'_, '_>, a: [i32; 6]) {
        self.gen_box(level, a, self.air, self.air);
    }

    #[allow(clippy::too_many_arguments)]
    fn maybe_box(
        &self,
        level: &mut Level<'_, '_>,
        random: &mut WorldgenRandom,
        p: f32,
        a: [i32; 6],
        edge: u32,
        fill: u32,
        inside: bool,
    ) {
        for y in a[1]..=a[4] {
            for x in a[0]..=a[3] {
                for z in a[2]..=a[5] {
                    if random.next_float() > p || (inside && !self.f.is_interior(level, x, y, z)) {
                        continue;
                    }
                    let inner =
                        y != a[1] && y != a[4] && x != a[0] && x != a[3] && z != a[2] && z != a[5];
                    self.put(level, if inner { fill } else { edge }, x, y, z);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn maybe_block(
        &self,
        level: &mut Level<'_, '_>,
        random: &mut WorldgenRandom,
        p: f32,
        x: i32,
        y: i32,
        z: i32,
        state: u32,
    ) {
        if random.next_float() < p {
            self.put(level, state, x, y, z);
        }
    }

    fn sphere(&self, level: &mut Level<'_, '_>, a: [i32; 6]) {
        let dx = (a[3] - a[0] + 1) as f32;
        let dy = (a[4] - a[1] + 1) as f32;
        let dz = (a[5] - a[2] + 1) as f32;
        let cx = a[0] as f32 + dx / 2.0;
        let cz = a[2] as f32 + dz / 2.0;
        for y in a[1]..=a[4] {
            let ny = (y - a[1]) as f32 / dy;
            for x in a[0]..=a[3] {
                let nx = (x as f32 - cx) / (dx * 0.5);
                for z in a[2]..=a[5] {
                    let nz = (z as f32 - cz) / (dz * 0.5);
                    if nx * nx + ny * ny + nz * nz <= 1.05 {
                        self.put(level, self.air, x, y, z);
                    }
                }
            }
        }
    }

    fn invalid_location(&self, level: &Level<'_, '_>) -> bool {
        let (b, c) = (&self.bbox, &self.f.chunk_box);
        let x0 = (b.min_x - 1).max(c.min_x);
        let y0 = (b.min_y - 1).max(c.min_y);
        let z0 = (b.min_z - 1).max(c.min_z);
        let x1 = (b.max_x + 1).min(c.max_x);
        let y1 = (b.max_y + 1).min(c.max_y);
        let z1 = (b.max_z + 1).min(c.max_z);
        let (mx, my, mz) = ((x0 + x1) / 2, (y0 + y1) / 2, (z0 + z1) / 2);
        let (qx, qy, qz) = zoom_quart(obfuscate_seed(level.sg.seed()), mx, my, mz);
        if &*level.sg.generator().biome_at(qx, qy, qz).name == "minecraft:deep_dark" {
            return true;
        }
        for y in y0..=y1 {
            for x in x0..=x1 {
                for z in z0..=z1 {
                    let edge = x == x0 || x == x1 || y == y0 || y == y1 || z == z0 || z == z1;
                    if edge && is_liquid(level.get(x, y, z)) {
                        return true;
                    }
                }
            }
        }
        false
    }

    fn is_supporting_box(&self, level: &Level<'_, '_>, x0: i32, x1: i32, y1: i32, z: i32) -> bool {
        (x0..=x1).all(|x| !states::is_air(self.f.get_block(level, x, y1 + 1, z)))
    }

    fn set_planks(&self, level: &mut Level<'_, '_>, x: i32, y: i32, z: i32) {
        if self.f.is_interior(level, x, y, z) {
            let p = self.f.world_pos(x, y, z);
            if !face_sturdy(level.get(p.0, p.1, p.2), Direction::Up) {
                level.set(p.0, p.1, p.2, self.planks);
            }
        }
    }

    fn fill_between(level: &mut Level<'_, '_>, state: u32, x: i32, z: i32, bottom: i32, top: i32) {
        for y in bottom..top {
            level.set(x, y, z, state);
        }
    }

    fn pillar_or_chain(&self, level: &mut Level<'_, '_>, state: u32, x: i32, y: i32, z: i32) {
        let (wx, wy, wz) = self.f.world_pos(x, y, z);
        if !self.f.chunk_box.is_inside(wx, wy, wz) {
            return;
        }
        let mut d = 1;
        let (mut below, mut above) = (true, true);
        while below || above {
            if below {
                let by = wy - d;
                let s = level.get(wx, by, wz);
                let empty = replaceable(s) && !states::is_block(s, "lava");
                if !empty && face_sturdy(s, Direction::Up) {
                    Self::fill_between(level, state, wx, wz, wy - d + 1, wy);
                    return;
                }
                below = d <= 20 && empty && by > level.min_y() + 1;
            }
            if above {
                let ay = wy + d;
                let s = level.get(wx, ay, wz);
                let empty = replaceable(s);
                if !empty && can_support_center(s, Direction::Down) && !falling(s) {
                    level.set(wx, wy + 1, wz, self.fence);
                    let chain = states::state("iron_chain");
                    Self::fill_between(level, chain, wx, wz, wy + 2, wy + d);
                    return;
                }
                above = d <= 50 && empty && ay < level.max_y();
            }
            d += 1;
        }
    }

    fn double_support(&self, level: &mut Level<'_, '_>, x: i32, y: i32, z: i32) {
        let plank = states::block_name(self.planks);
        for dx in [0, 2] {
            if states::block_name(self.f.get_block(level, x + dx, y, z)) == plank {
                self.pillar_or_chain(level, self.wood, x + dx, y, z);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn support(
        &self,
        level: &mut Level<'_, '_>,
        random: &mut WorldgenRandom,
        x0: i32,
        y0: i32,
        z: i32,
        y1: i32,
        x1: i32,
    ) {
        if !self.is_supporting_box(level, x0, x1, y1, z) {
            return;
        }
        let west = states::set(self.fence, "west", "true");
        let east = states::set(self.fence, "east", "true");
        self.gen_box(level, [x0, y0, z, x0, y1 - 1, z], west, self.air);
        self.gen_box(level, [x1, y0, z, x1, y1 - 1, z], east, self.air);
        if random.next_int_bound(4) == 0 {
            self.gen_box(level, [x0, y1, z, x0, y1, z], self.planks, self.air);
            self.gen_box(level, [x1, y1, z, x1, y1, z], self.planks, self.air);
        } else {
            self.gen_box(level, [x0, y1, z, x1, y1, z], self.planks, self.air);
            let torch = |f: &str| states::state_with("minecraft:wall_torch", &[("facing", f)]);
            self.maybe_block(level, random, 0.05, x0 + 1, y1, z - 1, torch("south"));
            self.maybe_block(level, random, 0.05, x0 + 1, y1, z + 1, torch("north"));
        }
    }

    fn sturdy_neighbours(&self, level: &Level<'_, '_>, x: i32, y: i32, z: i32, count: i32) -> bool {
        let p = self.f.world_pos(x, y, z);
        let mut n = 0;
        for d in Direction::ALL {
            let q = step(p, d);
            if self.f.chunk_box.is_inside(q.0, q.1, q.2)
                && face_sturdy(level.get(q.0, q.1, q.2), d.opposite())
            {
                n += 1;
                if n >= count {
                    return true;
                }
            }
        }
        false
    }

    fn cobweb(
        &self,
        level: &mut Level<'_, '_>,
        random: &mut WorldgenRandom,
        p: f32,
        x: i32,
        y: i32,
        z: i32,
    ) {
        if self.f.is_interior(level, x, y, z)
            && random.next_float() < p
            && self.sturdy_neighbours(level, x, y, z, 2)
        {
            self.put(level, states::state("cobweb"), x, y, z);
        }
    }

    fn chest(
        &self,
        level: &mut Level<'_, '_>,
        random: &mut WorldgenRandom,
        x: i32,
        y: i32,
        z: i32,
    ) {
        let p = self.f.world_pos(x, y, z);
        if self.f.chunk_box.is_inside(p.0, p.1, p.2)
            && states::is_air(level.get(p.0, p.1, p.2))
            && !states::is_air(level.get(p.0, p.1 - 1, p.2))
        {
            let shape = if random.next_bool() {
                "north_south"
            } else {
                "east_west"
            };
            let rail = states::state_with("minecraft:rail", &[("shape", shape)]);
            self.put(level, rail, x, y, z);
            let seed = random.next_long();
            let mut nbt = Compound::new();
            nbt.insert("LootTable".into(), Tag::String(LOOT.into()));
            nbt.insert("LootTableSeed".into(), Tag::Long(seed));
            level.out.entities.push(EntitySpawn {
                id: "minecraft:chest_minecart".into(),
                pos: p,
                nbt: Some(nbt),
                fresh: false,
            });
        }
    }

    fn spider(
        &self,
        level: &mut Level<'_, '_>,
        random: &mut WorldgenRandom,
        z: i32,
        placed: &AtomicBool,
    ) {
        let nz = z - 1 + random.next_int_bound(3);
        let p = self.f.world_pos(1, 0, nz);
        if self.f.chunk_box.is_inside(p.0, p.1, p.2) && self.f.is_interior(level, 1, 0, nz) {
            placed.store(true, Ordering::Relaxed);
            level.set(p.0, p.1, p.2, states::state("spawner"));
            let mut be = BlockEntity::new(p, "minecraft:mob_spawner");
            be.set_spawner_entity("minecraft:cave_spider");
            level.out.put_block_entity(be);
        }
    }

    fn corridor(
        &self,
        level: &mut Level<'_, '_>,
        random: &mut WorldgenRandom,
        rails: bool,
        spider: bool,
        placed: &AtomicBool,
        sections: i32,
    ) {
        let length = sections * 5 - 1;
        let air = self.air;
        self.gen_box(level, [0, 0, 0, 2, 1, length], air, air);
        self.maybe_box(level, random, 0.8, [0, 2, 0, 2, 2, length], air, air, false);
        if spider {
            let web = states::state("cobweb");
            self.maybe_box(level, random, 0.6, [0, 0, 0, 2, 1, length], web, air, true);
        }
        for section in 0..sections {
            let z = 2 + section * 5;
            self.support(level, random, 0, 0, z, 2, 2);
            for (p, dz) in [(0.1, -1), (0.1, 1), (0.05, -2), (0.05, 2)] {
                self.cobweb(level, random, p, 0, 2, z + dz);
                self.cobweb(level, random, p, 2, 2, z + dz);
            }
            if random.next_int_bound(100) == 0 {
                self.chest(level, random, 2, 0, z - 1);
            }
            if random.next_int_bound(100) == 0 {
                self.chest(level, random, 0, 0, z + 1);
            }
            if spider && !placed.load(Ordering::Relaxed) {
                self.spider(level, random, z, placed);
            }
        }
        for x in 0..=2 {
            for z in 0..=length {
                self.set_planks(level, x, -1, z);
            }
        }
        self.double_support(level, 0, -1, 2);
        if sections > 1 {
            self.double_support(level, 0, -1, length - 2);
        }
        if rails {
            let rail = states::state_with("minecraft:rail", &[("shape", "north_south")]);
            for z in 0..=length {
                let floor = self.f.get_block(level, 1, -1, z);
                if !states::is_air(floor) && blocks::is_solid_render(floor) {
                    let p = if self.f.is_interior(level, 1, 0, z) {
                        0.7
                    } else {
                        0.9
                    };
                    self.maybe_block(level, random, p, 1, 0, z, rail);
                }
            }
        }
    }

    fn pillar(&self, level: &mut Level<'_, '_>, x: i32, y0: i32, z: i32, y1: i32) {
        if !states::is_air(self.f.get_block(level, x, y1 + 1, z)) {
            self.gen_box(level, [x, y0, z, x, y1, z], self.planks, self.air);
        }
    }

    fn crossing(&self, level: &mut Level<'_, '_>, two_floored: bool) {
        let b = self.bbox;
        if two_floored {
            let t = b.min_y + 3 - 1;
            self.air_box(
                level,
                [b.min_x + 1, b.min_y, b.min_z, b.max_x - 1, t, b.max_z],
            );
            self.air_box(
                level,
                [b.min_x, b.min_y, b.min_z + 1, b.max_x, t, b.max_z - 1],
            );
            self.air_box(
                level,
                [
                    b.min_x + 1,
                    b.max_y - 2,
                    b.min_z,
                    b.max_x - 1,
                    b.max_y,
                    b.max_z,
                ],
            );
            self.air_box(
                level,
                [
                    b.min_x,
                    b.max_y - 2,
                    b.min_z + 1,
                    b.max_x,
                    b.max_y,
                    b.max_z - 1,
                ],
            );
            let m = b.min_y + 3;
            self.air_box(
                level,
                [b.min_x + 1, m, b.min_z + 1, b.max_x - 1, m, b.max_z - 1],
            );
        } else {
            self.air_box(
                level,
                [b.min_x + 1, b.min_y, b.min_z, b.max_x - 1, b.max_y, b.max_z],
            );
            self.air_box(
                level,
                [b.min_x, b.min_y, b.min_z + 1, b.max_x, b.max_y, b.max_z - 1],
            );
        }
        self.pillar(level, b.min_x + 1, b.min_y, b.min_z + 1, b.max_y);
        self.pillar(level, b.min_x + 1, b.min_y, b.max_z - 1, b.max_y);
        self.pillar(level, b.max_x - 1, b.min_y, b.min_z + 1, b.max_y);
        self.pillar(level, b.max_x - 1, b.min_y, b.max_z - 1, b.max_y);
        let y = b.min_y - 1;
        for x in b.min_x..=b.max_x {
            for z in b.min_z..=b.max_z {
                self.set_planks(level, x, y, z);
            }
        }
    }

    fn room(&self, level: &mut Level<'_, '_>, entrances: &[BoundingBox]) {
        let b = self.bbox;
        let top = (b.min_y + 3).min(b.max_y);
        self.air_box(
            level,
            [b.min_x, b.min_y + 1, b.min_z, b.max_x, top, b.max_z],
        );
        for e in entrances {
            self.air_box(
                level,
                [e.min_x, e.max_y - 2, e.min_z, e.max_x, e.max_y, e.max_z],
            );
        }
        self.sphere(
            level,
            [b.min_x, b.min_y + 4, b.min_z, b.max_x, b.max_y, b.max_z],
        );
    }

    fn stairs(&self, level: &mut Level<'_, '_>) {
        self.air_box(level, [0, 5, 0, 2, 7, 1]);
        self.air_box(level, [0, 0, 7, 2, 2, 8]);
        for i in 0..5 {
            let y0 = 5 - i - if i < 4 { 1 } else { 0 };
            self.air_box(level, [0, y0, 2 + i, 2, 7 - i, 2 + i]);
        }
    }
}

impl Mineshaft {
    /// Data of a saved mineshaft piece of a piece type.
    pub fn load(kind: &str, tag: &Compound) -> Mineshaft {
        use crate::structure::load::{box_of, flag, int};
        let part = match kind {
            "msroom" => Part::Room {
                entrances: match tag.get("Entrances") {
                    Some(Tag::List(l)) => l.iter().filter_map(box_of).collect(),
                    _ => Vec::new(),
                },
            },
            "mscorridor" => Part::Corridor {
                rails: flag(tag, "hr"),
                spider: flag(tag, "sc"),
                spider_placed: AtomicBool::new(flag(tag, "hps")),
                sections: int(tag, "Num"),
            },
            "mscrossing" => Part::Crossing {
                two_floored: flag(tag, "tf"),
            },
            _ => Part::Stairs,
        };
        Mineshaft {
            mesa: int(tag, "MST") == 1,
            part,
        }
    }
}

impl PiecePlacer for Mineshaft {
    fn save(&self, _piece: &Piece, tag: &mut Compound) -> bool {
        tag.insert("MST".into(), Tag::Int(self.mesa as i32));
        match &self.part {
            Part::Room { entrances } => {
                let list = entrances
                    .iter()
                    .map(|b| {
                        Tag::IntArray(vec![b.min_x, b.min_y, b.min_z, b.max_x, b.max_y, b.max_z])
                    })
                    .collect();
                tag.insert("Entrances".into(), Tag::List(list));
            }
            Part::Corridor {
                rails,
                spider,
                spider_placed,
                sections,
            } => {
                tag.insert("hr".into(), Tag::from(*rails));
                tag.insert("sc".into(), Tag::from(*spider));
                tag.insert(
                    "hps".into(),
                    Tag::from(spider_placed.load(Ordering::Relaxed)),
                );
                tag.insert("Num".into(), Tag::Int(*sections));
            }
            Part::Crossing { two_floored } => {
                tag.insert("tf".into(), Tag::from(*two_floored));
                tag.insert("D".into(), Tag::Int(0));
            }
            Part::Stairs => {}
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
        let site = Site::new(piece, chunk_box, self.mesa);
        if site.invalid_location(level) {
            return;
        }
        match &self.part {
            Part::Room { entrances } => site.room(level, entrances),
            Part::Corridor {
                rails,
                spider,
                spider_placed,
                sections,
            } => site.corridor(level, random, *rails, *spider, spider_placed, *sections),
            Part::Crossing { two_floored } => site.crossing(level, *two_floored),
            Part::Stairs => site.stairs(level),
        }
    }
}
