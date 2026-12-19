// Per world build limits of the block position commands.

use magnetite_command::lang::render;
use magnetite_command::server::{LootReq, PlaceOp, TitleKind};
use magnetite_command::*;
use magnetite_entity::slot_source::SlotOwner;
use magnetite_nbt::{Compound, Tag};
use magnetite_text::Component;
use std::collections::HashMap;
use uuid::Uuid;

const OUT: &str = "That position is out of this world!";
const UNLOADED: &str = "That position is not loaded";
const NETHER: &str = "minecraft:the_nether";

type Key = (String, [i32; 3]);

struct W {
    out: Vec<String>,
    world: WorldState,
    lists: Lists,
    dim: String,
    dir: std::path::PathBuf,
    blocks: HashMap<Key, u32>,
    bes: HashMap<Key, Compound>,
    placed: Vec<(String, PlaceOp)>,
}

impl W {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("magnetite-bounds-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        W {
            out: Vec::new(),
            world: WorldState::default(),
            lists: Lists::load(&dir, false, 4),
            dim: "minecraft:overworld".into(),
            dir,
            blocks: HashMap::new(),
            bes: HashMap::new(),
            placed: Vec::new(),
        }
    }

    fn key(&self, p: [i32; 3]) -> Key {
        (self.dim.clone(), p)
    }

    fn at(&self, dim: &str, p: [i32; 3]) -> u32 {
        self.blocks.get(&(dim.to_owned(), p)).copied().unwrap_or(0)
    }

    fn put(&mut self, dim: &str, p: [i32; 3], state: u32) {
        self.blocks.insert((dim.to_owned(), p), state);
    }

    fn chest(&mut self, dim: &str, p: [i32; 3]) {
        self.put(dim, p, state("chest"));
        self.bes.insert((dim.to_owned(), p), Compound::new());
    }
}

impl Drop for W {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn loaded(p: [i32; 3]) -> bool {
    (p[0] >> 4).abs() <= 4 && (p[2] >> 4).abs() <= 4
}

fn state(name: &str) -> u32 {
    magnetite_data::blocks::default_state(name).unwrap()
}

impl Server for W {
    fn players(&self) -> Vec<Target> {
        Vec::new()
    }
    fn entities(&self) -> Vec<Target> {
        Vec::new()
    }
    fn tell(&mut self, _p: i32, msg: Component) {
        self.out.push(render(&msg));
    }
    fn console(&mut self, line: String) {
        self.out.push(line);
    }
    fn kick(&mut self, _: i32, _: Component, _: &str) {}
    fn set_game_mode(&mut self, _: i32, _: GameMode) -> ModeChange {
        ModeChange::Done
    }
    fn teleport(&mut self, _: i32, _: [f64; 3], _: Option<[f32; 2]>) {}
    fn summon(
        &mut self,
        _: &str,
        _: [f64; 3],
    ) -> Result<Target, magnetite_command::dispatch::CommandError> {
        Err(magnetite_command::lang::text("no").into())
    }
    fn kill(&mut self, _: i32) {}
    fn set_block(&mut self, pos: [i32; 3], state: u32) -> bool {
        let (min, max) = magnetite_command::util::y_range(&self.dim);
        if !loaded(pos) || !(min..=max).contains(&pos[1]) {
            return false;
        }
        let k = self.key(pos);
        self.blocks.insert(k, state) != Some(state)
    }
    fn block(&self, pos: [i32; 3]) -> Option<u32> {
        loaded(pos).then(|| self.at(&self.dim, pos))
    }
    fn is_loaded(&self, pos: [i32; 3]) -> bool {
        loaded(pos)
    }
    fn block_entity_nbt(&self, pos: [i32; 3]) -> Option<Compound> {
        self.bes.get(&self.key(pos)).cloned()
    }
    fn set_block_entity_nbt(&mut self, pos: [i32; 3], tag: &Compound) -> bool {
        let k = self.key(pos);
        match self.bes.get_mut(&k) {
            Some(be) => {
                *be = tag.clone();
                true
            }
            None => false,
        }
    }
    fn slot_names(&self, holder: &SlotHolder, slots: &str) -> Option<Vec<String>> {
        match holder {
            SlotHolder::Block(p) if self.bes.contains_key(&self.key(*p)) => {
                Some(vec![slots.replace('*', "0")])
            }
            _ => None,
        }
    }
    fn get_slot(&self, _: &SlotHolder, _: &str) -> Option<Compound> {
        Some(Compound::new())
    }
    fn put_slot(&mut self, _: &SlotHolder, _: &str, _: Option<&Compound>) -> bool {
        true
    }
    fn is_container(&self, pos: [i32; 3]) -> bool {
        self.bes.contains_key(&self.key(pos))
    }
    fn item_slot(&self, owner: SlotOwner, slot: i32) -> Option<Compound> {
        match owner {
            SlotOwner::Block(p) if self.is_container(p) && (0..27).contains(&slot) => {
                Some(Compound::new())
            }
            _ => None,
        }
    }
    fn set_item_slot(&mut self, _: SlotOwner, _: i32, _: &Compound) -> bool {
        true
    }
    fn roll_loot(&mut self, _: &serde_json::Value, _: &LootReq) -> Vec<Compound> {
        let mut c = Compound::new();
        c.insert("id".into(), Tag::String("minecraft:stone".into()));
        c.insert("count".into(), Tag::Int(1));
        vec![c]
    }
    fn fill_biome(
        &mut self,
        _: [i32; 3],
        _: [i32; 3],
        _: &str,
        _: Option<&str>,
    ) -> Result<i32, &'static str> {
        Ok(1)
    }
    fn place(&mut self, op: &PlaceOp) -> Result<(), &'static str> {
        self.placed.push((self.dim.clone(), op.clone()));
        Ok(())
    }
    fn set_spawn(&mut self, _: i32, _: [i32; 3], _: [f32; 2]) {}
    fn transfer(&mut self, _: i32, _: &str, _: i32) {}
    fn title(&mut self, _: i32, _: TitleKind) {}
    fn stop(&mut self) {}
    fn save(&mut self, _: bool) -> bool {
        true
    }
    fn max_players(&self) -> usize {
        20
    }
    fn online_mode(&self) -> bool {
        false
    }
    fn ip(&self, _: i32) -> Option<String> {
        None
    }
    fn permissions_changed(&mut self, _: Uuid) {}
    fn set_property(&mut self, _: &str, _: &str) {}
    fn world(&mut self) -> &mut WorldState {
        &mut self.world
    }
    fn world_ref(&self) -> &WorldState {
        &self.world
    }
    fn lists(&mut self) -> magnetite_command::ListsGuard<'_> {
        Box::new(&mut self.lists)
    }
    fn tps(&self) -> TpsReport {
        TpsReport::default()
    }
    fn dimensions(&self) -> Vec<String> {
        ["overworld", "the_nether", "the_end"]
            .map(|d| format!("minecraft:{d}"))
            .to_vec()
    }
    fn current_dimension(&self) -> String {
        self.dim.clone()
    }
    fn enter_dimension(&mut self, dim: &str) -> bool {
        if !self.dimensions().iter().any(|d| d == dim) {
            return false;
        }
        self.dim = dim.to_owned();
        true
    }
}

fn run(w: &mut W, d: &Dispatcher, line: &str) -> i32 {
    w.out.clear();
    d.execute(w, &Source::console(), line)
}

// Runs a line in the nether through execute in.
fn nether(w: &mut W, d: &Dispatcher, line: &str) -> i32 {
    run(w, d, &format!("execute in {NETHER} run {line}"))
}

fn last(w: &W) -> String {
    w.out.last().cloned().unwrap_or_default()
}

// The message above the line that shows the place of an error.
fn before_last(w: &W) -> &str {
    w.out.iter().rev().nth(1).map_or("", String::as_str)
}

#[test]
fn setblock_and_fill_follow_the_world_height() {
    let d = Dispatcher::new();
    let mut w = W::new("setblock");
    assert_eq!(run(&mut w, &d, "setblock 0 319 0 stone"), 1);
    assert_eq!(run(&mut w, &d, "setblock 0 320 0 stone"), 0);
    assert_eq!(last(&w), OUT);
    assert_eq!(run(&mut w, &d, "setblock 0 -65 0 stone"), 0);
    assert_eq!(last(&w), OUT);
    // The nether builds from 0 to 255.
    assert_eq!(nether(&mut w, &d, "setblock 0 255 0 stone"), 1);
    assert_eq!(nether(&mut w, &d, "setblock 0 256 0 stone"), 0);
    assert_eq!(last(&w), OUT);
    assert_eq!(nether(&mut w, &d, "setblock 0 -1 0 stone"), 0);
    assert_eq!(last(&w), OUT);
    assert_eq!(nether(&mut w, &d, "fill 0 250 0 1 256 1 stone"), 0);
    assert_eq!(last(&w), OUT);
    assert_eq!(nether(&mut w, &d, "fill 0 250 0 1 255 1 stone"), 23);
    // An unloaded chunk fails first.
    assert_eq!(run(&mut w, &d, "setblock 1000 9999 0 stone"), 0);
    assert_eq!(last(&w), UNLOADED);
    assert_eq!(run(&mut w, &d, "fill 0 0 0 1000 9999 0 stone"), 0);
    assert_eq!(last(&w), UNLOADED);
}

#[test]
fn clone_checks_each_corner_in_its_own_dimension() {
    let d = Dispatcher::new();
    let mut w = W::new("clone");
    for (begin, end, dest) in [
        ("0 320 0", "1 300 1", "8 0 8"),
        ("0 300 0", "1 -65 1", "8 0 8"),
        ("0 0 0", "1 1 1", "8 320 8"),
    ] {
        assert_eq!(run(&mut w, &d, &format!("clone {begin} {end} {dest}")), 0);
        assert_eq!(last(&w), OUT, "{begin} {end} {dest}");
    }
    // Unloaded comes before the height check for a corner.
    assert_eq!(run(&mut w, &d, "clone 1000 999 0 1 1 1 8 0 8"), 0);
    assert_eq!(last(&w), UNLOADED);
    // The source corners use the source dimension and the destination the target one.
    assert_eq!(
        run(&mut w, &d, "clone from the_nether 0 300 0 1 300 1 8 0 8"),
        0
    );
    assert_eq!(last(&w), OUT);
    assert_eq!(
        run(&mut w, &d, "clone 0 300 0 1 300 1 to the_nether 8 300 8"),
        0
    );
    assert_eq!(last(&w), OUT);
    assert_eq!(nether(&mut w, &d, "clone 0 300 0 0 300 0 8 0 8"), 0);
    assert_eq!(last(&w), OUT);
    assert_eq!(run(&mut w, &d, "clone from nowhere 0 0 0 1 1 1 8 0 8"), 0);
    assert_eq!(last(&w), "Unknown dimension 'minecraft:nowhere'");
    // A nether column copied above the overworld top keeps only what fits and counts that.
    let stone = state("stone");
    for y in 10..=30 {
        w.put(NETHER, [0, y, 0], stone);
    }
    let n = run(
        &mut w,
        &d,
        "clone from the_nether 0 10 0 0 30 0 to overworld 0 310 0",
    );
    assert_eq!(n, 10, "{}", last(&w));
    assert_eq!(last(&w), "Successfully cloned 10 block(s)");
    assert_eq!(w.at("minecraft:overworld", [0, 319, 0]), stone);
    assert_eq!(w.at("minecraft:overworld", [0, 320, 0]), 0);
    // The same box in two dimensions is no overlap.
    assert_eq!(
        run(
            &mut w,
            &d,
            "clone from the_nether 0 10 0 0 12 0 to overworld 0 10 0 replace move"
        ),
        3
    );
    assert_eq!(w.at(NETHER, [0, 11, 0]), 0);
    assert_eq!(w.at("minecraft:overworld", [0, 11, 0]), stone);
    assert_eq!(run(&mut w, &d, "clone 0 10 0 0 12 0 0 11 0"), 0);
    assert_eq!(last(&w), "The source and destination areas cannot overlap");
}

#[test]
fn data_block_checks_bounds_then_block_entities() {
    let d = Dispatcher::new();
    let mut w = W::new("data");
    w.chest(NETHER, [0, 100, 0]);
    w.chest("minecraft:overworld", [0, 300, 0]);
    assert_eq!(run(&mut w, &d, "data get block 0 300 0"), 1);
    assert_eq!(run(&mut w, &d, "data get block 0 320 0"), 0);
    assert_eq!(last(&w), OUT);
    assert_eq!(run(&mut w, &d, "data get block 1000 64 0"), 0);
    assert_eq!(last(&w), UNLOADED);
    assert_eq!(run(&mut w, &d, "data get block 0 64 0"), 0);
    assert_eq!(last(&w), "The target block is not a block entity");
    assert_eq!(nether(&mut w, &d, "data get block 0 100 0"), 1);
    assert_eq!(nether(&mut w, &d, "data get block 0 300 0"), 0);
    assert_eq!(last(&w), OUT);
    assert_eq!(nether(&mut w, &d, "data merge block 0 256 0 {}"), 0);
    assert_eq!(last(&w), OUT);
    // The source of a modify resolves before its target.
    assert_eq!(
        nether(
            &mut w,
            &d,
            "data modify block 0 64 0 Items set from block 0 300 0 Items"
        ),
        0
    );
    assert_eq!(last(&w), OUT);
    // Execute conditions, stores and macro sources use the same check.
    assert_eq!(nether(&mut w, &d, "execute if data block 0 300 0 Items"), 0);
    assert_eq!(last(&w), OUT);
    assert_eq!(
        nether(
            &mut w,
            &d,
            "execute store result block 0 300 0 Count int 1 run seed"
        ),
        0
    );
    assert_eq!(last(&w), OUT);
}

#[test]
fn place_checks_ids_and_positions_in_vanilla_order() {
    let d = Dispatcher::new();
    let mut w = W::new("place");
    // Feature, structure and pool ids come first.
    assert_eq!(run(&mut w, &d, "place feature minecraft:nope 0 999 0"), 0);
    assert_eq!(
        before_last(&w),
        "Can't find element 'minecraft:nope' in registry 'minecraft:worldgen/feature'"
    );
    assert_eq!(run(&mut w, &d, "place structure minecraft:nope 0 999 0"), 0);
    assert!(before_last(&w).contains("minecraft:nope"));
    assert_eq!(
        run(
            &mut w,
            &d,
            "place jigsaw minecraft:nope minecraft:x 1 0 999 0"
        ),
        0
    );
    assert!(before_last(&w).contains("minecraft:nope"));
    // Then the given position.
    for line in [
        "place feature minecraft:oak 0 320 0",
        "place structure minecraft:village_plains 0 320 0",
        "place jigsaw minecraft:village/plains/town_centers minecraft:bottom 1 0 320 0",
        "place template minecraft:nope 0 320 0",
    ] {
        assert_eq!(run(&mut w, &d, line), 0, "{line}");
        assert_eq!(last(&w), OUT, "{line}");
    }
    assert_eq!(nether(&mut w, &d, "place feature minecraft:oak 0 256 0"), 0);
    assert_eq!(last(&w), OUT);
    assert_eq!(run(&mut w, &d, "place feature minecraft:oak 1000 64 0"), 0);
    assert_eq!(last(&w), UNLOADED);
    assert!(w.placed.is_empty());
    // A position inside the world reaches the game.
    assert_eq!(nether(&mut w, &d, "place feature minecraft:oak 0 255 0"), 1);
    assert_eq!(
        w.placed.pop(),
        Some((
            NETHER.to_owned(),
            PlaceOp::Feature {
                id: "minecraft:oak".into(),
                pos: [0, 255, 0]
            }
        ))
    );
    // Without a position the source position is used as is.
    assert_eq!(
        run(
            &mut w,
            &d,
            "execute positioned 0 999 0 run place template minecraft:x"
        ),
        1
    );
    assert_eq!(
        run(
            &mut w,
            &d,
            "place template minecraft:x 0 64 0 clockwise_90 none 0.5 7"
        ),
        1
    );
    let Some((_, PlaceOp::Template { seed, rotation, .. })) = w.placed.pop() else {
        panic!("template");
    };
    assert_eq!((seed, rotation), (Some(7), 1));
}

#[test]
fn other_block_position_commands_use_the_world_height() {
    let d = Dispatcher::new();
    let mut w = W::new("others");
    w.chest(NETHER, [0, 100, 0]);
    for line in [
        "fillbiome 0 250 0 3 256 3 minecraft:plains",
        "loot spawn 0 64 0 mine 0 256 0",
        "loot spawn 0 64 0 fish minecraft:gameplay/fishing 0 256 0",
        "loot insert 0 256 0 loot minecraft:blocks/stone",
        "loot replace block 0 256 0 container.0 loot minecraft:blocks/stone",
        "item replace block 0 256 0 container.0 with minecraft:stone",
        "item replace block 0 100 0 container.0 from block 0 256 0 container.0",
        "item modify block 0 256 0 container.0 minecraft:nope",
        "execute if items block 0 256 0 container.0 minecraft:stone",
        "execute if block 0 256 0 minecraft:air",
        "execute if blocks 0 0 0 0 0 0 0 256 0 all",
    ] {
        assert_eq!(nether(&mut w, &d, line), 0, "{line}");
        assert_eq!(last(&w), OUT, "{line}");
    }
    assert_eq!(
        nether(&mut w, &d, "fillbiome 0 250 0 3 255 3 minecraft:plains"),
        1
    );
    assert_eq!(
        nether(
            &mut w,
            &d,
            "loot insert 0 100 0 loot minecraft:blocks/stone"
        ),
        1
    );
    assert_eq!(
        nether(
            &mut w,
            &d,
            "item replace block 0 100 0 container.0 with minecraft:stone"
        ),
        1
    );
}
