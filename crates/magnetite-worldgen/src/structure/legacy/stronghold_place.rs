// Stronghold block placement.

use super::K;
use crate::random::{RandomSource, WorldgenRandom};
use crate::structure::geom::{BoundingBox, Direction, Pos};
use crate::structure::level::{BlockEntity, Level};
use crate::structure::ops::Frame;
use crate::structure::{Piece, PiecePlacer, states};

/// Entry door kinds of a piece.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Door {
    Opening,
    Wood,
    Grates,
    Iron,
}

impl Door {
    pub(super) fn from_roll(n: i32) -> Door {
        match n {
            2 => Door::Wood,
            3 => Door::Grates,
            4 => Door::Iron,
            _ => Door::Opening,
        }
    }
}

/// Placer of one stronghold piece.
#[derive(Debug)]
pub(super) struct Placer {
    pub k: K,
    pub door: Door,
}

struct Blocks {
    stone: u32,
    cracked: u32,
    mossy: u32,
    infested: u32,
    air: u32,
    smooth_slab: u32,
    double_slab: u32,
    brick_slab: u32,
}

impl Blocks {
    fn new() -> Blocks {
        let st = states::state;
        Blocks {
            stone: st("minecraft:stone_bricks"),
            cracked: st("minecraft:cracked_stone_bricks"),
            mossy: st("minecraft:mossy_stone_bricks"),
            infested: st("minecraft:infested_stone_bricks"),
            air: st("minecraft:cave_air"),
            smooth_slab: st("minecraft:smooth_stone_slab"),
            double_slab: states::state_with("minecraft:smooth_stone_slab", &[("type", "double")]),
            brick_slab: st("minecraft:stone_brick_slab"),
        }
    }

    fn select(&self, r: &mut WorldgenRandom, edge: bool) -> u32 {
        if !edge {
            return self.air;
        }
        let f = r.next_float();
        if f < 0.2 {
            self.cracked
        } else if f < 0.5 {
            self.mossy
        } else if f < 0.55 {
            self.infested
        } else {
            self.stone
        }
    }
}

struct W<'a, 'l, 'g, 'r> {
    f: Frame,
    lv: &'a mut Level<'l, 'g>,
    r: &'r mut WorldgenRandom,
    b: Blocks,
}

fn st(name: &str, props: &[(&str, &str)]) -> u32 {
    states::state_with(name, props)
}

impl W<'_, '_, '_, '_> {
    fn put(&mut self, s: u32, x: i32, y: i32, z: i32) {
        self.f.place_block(self.lv, s, x, y, z);
    }

    fn fill(&mut self, c: [i32; 6], s: u32) {
        self.f
            .generate_box(self.lv, c[0], c[1], c[2], c[3], c[4], c[5], s, s, false);
    }

    fn air(&mut self, c: [i32; 6]) {
        self.fill(c, self.b.air);
    }

    fn stones(&mut self, c: [i32; 6], skip: bool) {
        let W { f, lv, r, b } = self;
        f.generate_box_select(
            lv,
            c[0],
            c[1],
            c[2],
            c[3],
            c[4],
            c[5],
            skip,
            &mut **r,
            |r, _, _, _, edge| b.select(r, edge),
        );
    }

    fn door_frame(&mut self, x: i32, y: i32, z: i32) {
        let stone = self.b.stone;
        self.put(stone, x, y, z);
        self.put(stone, x, y + 1, z);
        self.put(stone, x, y + 2, z);
        self.put(stone, x + 1, y + 2, z);
        self.put(stone, x + 2, y + 2, z);
        self.put(stone, x + 2, y + 1, z);
        self.put(stone, x + 2, y, z);
    }

    fn door(&mut self, kind: Door, x: i32, y: i32, z: i32) {
        match kind {
            Door::Opening => self.air([x, y, z, x + 2, y + 2, z]),
            Door::Wood => {
                self.door_frame(x, y, z);
                self.put(st("minecraft:oak_door", &[]), x + 1, y, z);
                self.put(
                    st("minecraft:oak_door", &[("half", "upper")]),
                    x + 1,
                    y + 1,
                    z,
                );
            }
            Door::Grates => {
                let air = self.b.air;
                self.put(air, x + 1, y, z);
                self.put(air, x + 1, y + 1, z);
                let w = bars(&[("west", "true")]);
                let e = bars(&[("east", "true")]);
                let we = bars(&[("east", "true"), ("west", "true")]);
                self.put(w, x, y, z);
                self.put(w, x, y + 1, z);
                self.put(we, x, y + 2, z);
                self.put(we, x + 1, y + 2, z);
                self.put(we, x + 2, y + 2, z);
                self.put(e, x + 2, y + 1, z);
                self.put(e, x + 2, y, z);
            }
            Door::Iron => {
                self.door_frame(x, y, z);
                self.put(st("minecraft:iron_door", &[]), x + 1, y, z);
                self.put(
                    st("minecraft:iron_door", &[("half", "upper")]),
                    x + 1,
                    y + 1,
                    z,
                );
                let n = st("minecraft:stone_button", &[("facing", "north")]);
                let s = st("minecraft:stone_button", &[("facing", "south")]);
                self.put(n, x + 2, y + 1, z + 1);
                self.put(s, x + 2, y + 1, z - 1);
            }
        }
    }

    fn chest(&mut self, x: i32, y: i32, z: i32, loot: &str) {
        self.f.create_chest(self.lv, self.r, x, y, z, loot);
    }
}

fn torch_wall(facing: &str) -> u32 {
    st("minecraft:wall_torch", &[("facing", facing)])
}

fn bars(props: &[(&str, &str)]) -> u32 {
    st("minecraft:iron_bars", props)
}

fn fence(props: &[(&str, &str)]) -> u32 {
    st("minecraft:oak_fence", props)
}

impl W<'_, '_, '_, '_> {
    fn straight(&mut self, door: Door, left: bool, right: bool) {
        self.stones([0, 0, 0, 4, 4, 6], true);
        self.door(door, 1, 1, 0);
        self.door(Door::Opening, 1, 1, 6);
        let e = torch_wall("east");
        let w = torch_wall("west");
        for (s, x, z) in [(e, 1, 1), (w, 3, 1), (e, 1, 5), (w, 3, 5)] {
            self.f
                .maybe_generate_block(self.lv, self.r, 0.1, x, 2, z, s);
        }
        if left {
            self.air([0, 1, 2, 0, 3, 4]);
        }
        if right {
            self.air([4, 1, 2, 4, 3, 4]);
        }
    }

    fn chest_corridor(&mut self, door: Door) {
        let b = self.b.stone;
        let slab = self.b.brick_slab;
        self.stones([0, 0, 0, 4, 4, 6], true);
        self.door(door, 1, 1, 0);
        self.door(Door::Opening, 1, 1, 6);
        self.fill([3, 1, 2, 3, 1, 4], b);
        self.put(slab, 3, 1, 1);
        self.put(slab, 3, 1, 5);
        self.put(slab, 3, 2, 2);
        self.put(slab, 3, 2, 4);
        for z in 2..=4 {
            self.put(slab, 2, 1, z);
        }
        self.chest(3, 2, 3, "minecraft:chests/stronghold_corridor");
    }

    fn filler(&mut self, steps: i32) {
        let s = self.b.stone;
        let a = self.b.air;
        for i in 0..steps {
            for x in 0..5 {
                self.put(s, x, 0, i);
            }
            for y in 1..=3 {
                self.put(s, 0, y, i);
                self.put(a, 1, y, i);
                self.put(a, 2, y, i);
                self.put(a, 3, y, i);
                self.put(s, 4, y, i);
            }
            for x in 0..5 {
                self.put(s, x, 4, i);
            }
        }
    }

    fn five(&mut self, door: Door, ll: bool, lh: bool, rl: bool, rh: bool) {
        let slab = self.b.smooth_slab;
        let dbl = self.b.double_slab;
        self.stones([0, 0, 0, 9, 8, 10], true);
        self.door(door, 4, 3, 0);
        if ll {
            self.air([0, 3, 1, 0, 5, 3]);
        }
        if rl {
            self.air([9, 3, 1, 9, 5, 3]);
        }
        if lh {
            self.air([0, 5, 7, 0, 7, 9]);
        }
        if rh {
            self.air([9, 5, 7, 9, 7, 9]);
        }
        self.air([5, 1, 10, 7, 3, 10]);
        self.stones([1, 2, 1, 8, 2, 6], false);
        self.stones([4, 1, 5, 4, 4, 9], false);
        self.stones([8, 1, 5, 8, 4, 9], false);
        self.stones([1, 4, 7, 3, 4, 9], false);
        self.stones([1, 3, 5, 3, 3, 6], false);
        self.fill([1, 3, 4, 3, 3, 4], slab);
        self.fill([1, 4, 6, 3, 4, 6], slab);
        self.stones([5, 1, 7, 7, 1, 8], false);
        self.fill([5, 1, 9, 7, 1, 9], slab);
        self.fill([5, 2, 7, 7, 2, 7], slab);
        self.fill([4, 5, 7, 4, 5, 9], slab);
        self.fill([8, 5, 7, 8, 5, 9], slab);
        self.fill([5, 5, 7, 7, 5, 9], dbl);
        self.put(torch_wall("south"), 6, 5, 6);
    }

    fn turn(&mut self, door: Door, left: bool, dir: Direction) {
        self.stones([0, 0, 0, 4, 4, 4], true);
        self.door(door, 1, 1, 0);
        let ne = matches!(dir, Direction::North | Direction::East);
        if ne == left {
            self.air([0, 1, 1, 0, 3, 3]);
        } else {
            self.air([4, 1, 1, 4, 3, 3]);
        }
    }

    fn prison(&mut self, door: Door) {
        self.stones([0, 0, 0, 8, 4, 10], true);
        self.door(door, 1, 1, 0);
        self.air([1, 1, 10, 3, 3, 10]);
        self.stones([4, 1, 1, 4, 3, 1], false);
        self.stones([4, 1, 3, 4, 3, 3], false);
        self.stones([4, 1, 7, 4, 3, 7], false);
        self.stones([4, 1, 9, 4, 3, 9], false);
        let ns = bars(&[("north", "true"), ("south", "true")]);
        let nse = bars(&[("north", "true"), ("south", "true"), ("east", "true")]);
        let we = bars(&[("west", "true"), ("east", "true")]);
        for y in 1..=3 {
            self.put(ns, 4, y, 4);
            self.put(nse, 4, y, 5);
            self.put(ns, 4, y, 6);
            self.put(we, 5, y, 5);
            self.put(we, 6, y, 5);
            self.put(we, 7, y, 5);
        }
        self.put(ns, 4, 3, 2);
        self.put(ns, 4, 3, 8);
        let bottom = st("minecraft:iron_door", &[("facing", "west")]);
        let top = st(
            "minecraft:iron_door",
            &[("facing", "west"), ("half", "upper")],
        );
        self.put(bottom, 4, 1, 2);
        self.put(top, 4, 2, 2);
        self.put(bottom, 4, 1, 8);
        self.put(top, 4, 2, 8);
    }

    fn room(&mut self, door: Door, ty: i32) {
        let s = self.b.stone;
        let slab = self.b.smooth_slab;
        self.stones([0, 0, 0, 10, 6, 10], true);
        self.door(door, 4, 1, 0);
        self.air([4, 1, 10, 6, 3, 10]);
        self.air([0, 1, 4, 0, 3, 6]);
        self.air([10, 1, 4, 10, 3, 6]);
        match ty {
            0 => {
                self.put(s, 5, 1, 5);
                self.put(s, 5, 2, 5);
                self.put(s, 5, 3, 5);
                self.put(torch_wall("west"), 4, 3, 5);
                self.put(torch_wall("east"), 6, 3, 5);
                self.put(torch_wall("south"), 5, 3, 4);
                self.put(torch_wall("north"), 5, 3, 6);
                for (x, z) in [
                    (4, 4),
                    (4, 5),
                    (4, 6),
                    (6, 4),
                    (6, 5),
                    (6, 6),
                    (5, 4),
                    (5, 6),
                ] {
                    self.put(slab, x, 1, z);
                }
            }
            1 => {
                for i in 0..5 {
                    self.put(s, 3, 1, 3 + i);
                    self.put(s, 7, 1, 3 + i);
                    self.put(s, 3 + i, 1, 3);
                    self.put(s, 3 + i, 1, 7);
                }
                self.put(s, 5, 1, 5);
                self.put(s, 5, 2, 5);
                self.put(s, 5, 3, 5);
                self.put(st("minecraft:water", &[]), 5, 4, 5);
            }
            2 => self.room_cobble(),
            _ => {}
        }
    }

    fn room_cobble(&mut self) {
        let c = st("minecraft:cobblestone", &[]);
        let p = st("minecraft:oak_planks", &[]);
        for z in 1..=9 {
            self.put(c, 1, 3, z);
            self.put(c, 9, 3, z);
        }
        for x in 1..=9 {
            self.put(c, x, 3, 1);
            self.put(c, x, 3, 9);
        }
        for (x, y, z) in [
            (5, 1, 4),
            (5, 1, 6),
            (5, 3, 4),
            (5, 3, 6),
            (4, 1, 5),
            (6, 1, 5),
            (4, 3, 5),
            (6, 3, 5),
        ] {
            self.put(c, x, y, z);
        }
        for y in 1..=3 {
            self.put(c, 4, y, 4);
            self.put(c, 6, y, 4);
            self.put(c, 4, y, 6);
            self.put(c, 6, y, 6);
        }
        self.put(st("minecraft:wall_torch", &[]), 5, 3, 5);
        for z in 2..=8 {
            self.put(p, 2, 3, z);
            self.put(p, 3, 3, z);
            if !(4..=6).contains(&z) {
                self.put(p, 4, 3, z);
                self.put(p, 5, 3, z);
                self.put(p, 6, 3, z);
            }
            self.put(p, 7, 3, z);
            self.put(p, 8, 3, z);
        }
        let ladder = st("minecraft:ladder", &[("facing", "west")]);
        self.put(ladder, 9, 1, 3);
        self.put(ladder, 9, 2, 3);
        self.put(ladder, 9, 3, 3);
        self.chest(3, 4, 8, "minecraft:chests/stronghold_crossing");
    }

    fn stairs_down(&mut self, door: Door) {
        let s = self.b.stone;
        let slab = self.b.smooth_slab;
        self.stones([0, 0, 0, 4, 10, 4], true);
        self.door(door, 1, 7, 0);
        self.door(Door::Opening, 1, 1, 4);
        for (b, x, y, z) in [
            (s, 2, 6, 1),
            (s, 1, 5, 1),
            (slab, 1, 6, 1),
            (s, 1, 5, 2),
            (s, 1, 4, 3),
            (slab, 1, 5, 3),
            (s, 2, 4, 3),
            (s, 3, 3, 3),
            (slab, 3, 4, 3),
            (s, 3, 3, 2),
            (s, 3, 2, 1),
            (slab, 3, 3, 1),
            (s, 2, 2, 1),
            (s, 1, 1, 1),
            (slab, 1, 2, 1),
            (s, 1, 1, 2),
            (slab, 1, 1, 3),
        ] {
            self.put(b, x, y, z);
        }
    }

    fn straight_stairs(&mut self, door: Door) {
        let s = self.b.stone;
        self.stones([0, 0, 0, 4, 10, 7], true);
        self.door(door, 1, 7, 0);
        self.door(Door::Opening, 1, 1, 7);
        let stairs = st("minecraft:cobblestone_stairs", &[("facing", "south")]);
        for i in 0..6 {
            self.put(stairs, 1, 6 - i, 1 + i);
            self.put(stairs, 2, 6 - i, 1 + i);
            self.put(stairs, 3, 6 - i, 1 + i);
            if i < 5 {
                self.put(s, 1, 5 - i, 1 + i);
                self.put(s, 2, 5 - i, 1 + i);
                self.put(s, 3, 5 - i, 1 + i);
            }
        }
    }

    fn portal(&mut self) {
        let lava = st("minecraft:lava", &[]);
        self.stones([0, 0, 0, 10, 7, 15], false);
        self.door(Door::Grates, 4, 1, 0);
        self.stones([1, 6, 1, 1, 6, 14], false);
        self.stones([9, 6, 1, 9, 6, 14], false);
        self.stones([2, 6, 1, 8, 6, 2], false);
        self.stones([2, 6, 14, 8, 6, 14], false);
        self.stones([1, 1, 1, 2, 1, 4], false);
        self.stones([8, 1, 1, 9, 1, 4], false);
        self.fill([1, 1, 1, 1, 1, 3], lava);
        self.fill([9, 1, 1, 9, 1, 3], lava);
        self.stones([3, 1, 8, 7, 1, 12], false);
        self.fill([4, 1, 9, 6, 1, 11], lava);
        let ns = bars(&[("north", "true"), ("south", "true")]);
        let we = bars(&[("west", "true"), ("east", "true")]);
        for z in (3..14).step_by(2) {
            self.fill([0, 3, z, 0, 4, z], ns);
            self.fill([10, 3, z, 10, 4, z], ns);
        }
        for x in (2..9).step_by(2) {
            self.fill([x, 3, 15, x, 4, 15], we);
        }
        let stairs = st("minecraft:stone_brick_stairs", &[("facing", "north")]);
        self.stones([4, 1, 5, 6, 1, 7], false);
        self.stones([4, 2, 6, 6, 2, 7], false);
        self.stones([4, 3, 7, 6, 3, 7], false);
        for x in 4..=6 {
            self.put(stairs, x, 1, 4);
            self.put(stairs, x, 2, 5);
            self.put(stairs, x, 3, 6);
        }
        let mut eyes = [false; 12];
        let mut all = true;
        for e in eyes.iter_mut() {
            *e = self.r.next_float() > 0.9;
            all &= *e;
        }
        let frame = |facing: &str, eye: bool| {
            let eye = if eye { "true" } else { "false" };
            st(
                "minecraft:end_portal_frame",
                &[("facing", facing), ("eye", eye)],
            )
        };
        let spots = [
            ("north", 4, 8),
            ("north", 5, 8),
            ("north", 6, 8),
            ("south", 4, 12),
            ("south", 5, 12),
            ("south", 6, 12),
            ("east", 3, 9),
            ("east", 3, 10),
            ("east", 3, 11),
            ("west", 7, 9),
            ("west", 7, 10),
            ("west", 7, 11),
        ];
        for (i, (d, x, z)) in spots.into_iter().enumerate() {
            self.put(frame(d, eyes[i]), x, 3, z);
        }
        if all {
            let p = st("minecraft:end_portal", &[]);
            for z in 9..=11 {
                for x in 4..=6 {
                    self.put(p, x, 3, z);
                }
            }
        }
        let pos: Pos = self.f.world_pos(5, 3, 6);
        if self.f.chunk_box.is_inside(pos.0, pos.1, pos.2) {
            self.lv
                .set(pos.0, pos.1, pos.2, st("minecraft:spawner", &[]));
            let mut be = BlockEntity::new(pos, "minecraft:mob_spawner");
            be.set_spawner_entity("minecraft:silverfish");
            self.lv.out.put_block_entity(be);
        }
    }

    fn library(&mut self, door: Door, tall: bool) {
        let planks = st("minecraft:oak_planks", &[]);
        let shelf = st("minecraft:bookshelf", &[]);
        let h = if tall { 11 } else { 6 };
        self.stones([0, 0, 0, 13, h - 1, 14], true);
        self.door(door, 4, 1, 0);
        let web = st("minecraft:cobweb", &[]);
        self.f.generate_maybe_box(
            self.lv, self.r, 0.07, 2, 1, 1, 11, 4, 13, web, web, false, false,
        );
        for d in 1..=13 {
            if (d - 1) % 4 == 0 {
                self.fill([1, 1, d, 1, 4, d], planks);
                self.fill([12, 1, d, 12, 4, d], planks);
                self.put(torch_wall("east"), 2, 3, d);
                self.put(torch_wall("west"), 11, 3, d);
                if tall {
                    self.fill([1, 6, d, 1, 9, d], planks);
                    self.fill([12, 6, d, 12, 9, d], planks);
                }
            } else {
                self.fill([1, 1, d, 1, 4, d], shelf);
                self.fill([12, 1, d, 12, 4, d], shelf);
                if tall {
                    self.fill([1, 6, d, 1, 9, d], shelf);
                    self.fill([12, 6, d, 12, 9, d], shelf);
                }
            }
        }
        for d in (3..12).step_by(2) {
            self.fill([3, 1, d, 4, 3, d], shelf);
            self.fill([6, 1, d, 7, 3, d], shelf);
            self.fill([9, 1, d, 10, 3, d], shelf);
        }
        if tall {
            self.library_top(planks);
        }
        self.chest(3, 3, 5, "minecraft:chests/stronghold_library");
        if tall {
            let a = self.b.air;
            self.put(a, 12, 9, 1);
            self.chest(12, 8, 1, "minecraft:chests/stronghold_library");
        }
    }

    fn library_top(&mut self, planks: u32) {
        self.fill([1, 5, 1, 3, 5, 13], planks);
        self.fill([10, 5, 1, 12, 5, 13], planks);
        self.fill([4, 5, 1, 9, 5, 2], planks);
        self.fill([4, 5, 12, 9, 5, 13], planks);
        self.put(planks, 9, 5, 11);
        self.put(planks, 8, 5, 11);
        self.put(planks, 9, 5, 10);
        let t = "true";
        let we = fence(&[("west", t), ("east", t)]);
        let ns = fence(&[("north", t), ("south", t)]);
        self.fill([3, 6, 3, 3, 6, 11], ns);
        self.fill([10, 6, 3, 10, 6, 9], ns);
        self.fill([4, 6, 2, 9, 6, 2], we);
        self.fill([4, 6, 12, 7, 6, 12], we);
        self.put(fence(&[("north", t), ("east", t)]), 3, 6, 2);
        self.put(fence(&[("south", t), ("east", t)]), 3, 6, 12);
        self.put(fence(&[("north", t), ("west", t)]), 10, 6, 2);
        for i in 0..=2 {
            self.put(fence(&[("south", t), ("west", t)]), 8 + i, 6, 12 - i);
            if i != 2 {
                self.put(fence(&[("north", t), ("east", t)]), 8 + i, 6, 11 - i);
            }
        }
        let ladder = st("minecraft:ladder", &[("facing", "south")]);
        for y in 1..=7 {
            self.put(ladder, 10, y, 13);
        }
        let e = fence(&[("east", t)]);
        let w = fence(&[("west", t)]);
        self.put(e, 6, 9, 7);
        self.put(w, 7, 9, 7);
        self.put(e, 6, 8, 7);
        self.put(w, 7, 8, 7);
        let all = fence(&[("north", t), ("south", t), ("west", t), ("east", t)]);
        self.put(all, 6, 7, 7);
        self.put(all, 7, 7, 7);
        self.put(e, 5, 7, 7);
        self.put(w, 8, 7, 7);
        self.put(fence(&[("east", t), ("north", t)]), 6, 7, 6);
        self.put(fence(&[("east", t), ("south", t)]), 6, 7, 8);
        self.put(fence(&[("west", t), ("north", t)]), 7, 7, 6);
        self.put(fence(&[("west", t), ("south", t)]), 7, 7, 8);
        let torch = st("minecraft:torch", &[]);
        for (x, z) in [(5, 7), (8, 7), (6, 6), (6, 8), (7, 6), (7, 8)] {
            self.put(torch, x, 8, z);
        }
    }
}

impl PiecePlacer for Placer {
    fn save(&self, piece: &Piece, tag: &mut magnetite_nbt::Compound) -> bool {
        use magnetite_nbt::Tag;
        let door = match self.door {
            Door::Opening => "OPENING",
            Door::Wood => "WOOD_DOOR",
            Door::Grates => "GRATES",
            Door::Iron => "IRON_DOOR",
        };
        tag.insert("EntryDoor".into(), Tag::from(door));
        let flag = |k: &str, v: bool, tag: &mut magnetite_nbt::Compound| {
            tag.insert(k.into(), Tag::from(v));
        };
        match self.k {
            K::Start => flag("Source", true, tag),
            K::Stairs => flag("Source", false, tag),
            K::Straight(l, r) => {
                flag("Left", l, tag);
                flag("Right", r, tag);
            }
            K::Room(t) => {
                tag.insert("Type".into(), Tag::Int(t));
            }
            K::Five(a, b, c, d) => {
                flag("leftLow", a, tag);
                flag("leftHigh", b, tag);
                flag("rightLow", c, tag);
                flag("rightHigh", d, tag);
            }
            K::Chest => flag("Chest", true, tag),
            K::Library => flag("Tall", piece.bbox.max_y - piece.bbox.min_y + 1 > 6, tag),
            K::Portal => flag("Mob", true, tag),
            K::Filler => {
                let b = &piece.bbox;
                let steps =
                    if matches!(piece.orientation, Some(Direction::North | Direction::South)) {
                        b.max_z - b.min_z + 1
                    } else {
                        b.max_x - b.min_x + 1
                    };
                tag.insert("Steps".into(), Tag::Int(steps));
            }
            K::Prison | K::Left | K::Right | K::StraightStairs => {}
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
        let dir = piece.orientation.unwrap_or(Direction::North);
        let mut w = W {
            f: Frame::new(piece, chunk_box),
            lv: level,
            r: random,
            b: Blocks::new(),
        };
        let door = self.door;
        match self.k {
            K::Start | K::Stairs => w.stairs_down(door),
            K::Straight(l, r) => w.straight(door, l, r),
            K::Prison => w.prison(door),
            K::Left => w.turn(door, true, dir),
            K::Right => w.turn(door, false, dir),
            K::Room(t) => w.room(door, t),
            K::StraightStairs => w.straight_stairs(door),
            K::Five(a, b, c, d) => w.five(door, a, b, c, d),
            K::Chest => w.chest_corridor(door),
            K::Library => {
                let tall = piece.bbox.max_y - piece.bbox.min_y + 1 > 6;
                w.library(door, tall);
            }
            K::Portal => w.portal(),
            K::Filler => {
                let b = piece.bbox;
                let steps = if matches!(dir, Direction::North | Direction::South) {
                    b.max_z - b.min_z + 1
                } else {
                    b.max_x - b.min_x + 1
                };
                w.filler(steps);
            }
        }
    }
}
