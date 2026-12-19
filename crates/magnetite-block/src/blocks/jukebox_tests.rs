// Unit tests of jukebox playlist mode.

use super::*;
use crate::behaviour::{UseContext, behaviour};
use crate::level::flags;
use crate::ticking::testlevel::{TestLevel, stack};
use crate::update::set_block;
use magnetite_entity::gameevent::{Emission, GameEvent};
use magnetite_nbt::Compound;
use magnetite_protocol::types::Particle;

/// The jukebox sits here.
const JUKEBOX: Pos = [0, 5, 0];
/// The playlist chest sits here.
const ABOVE: Pos = [0, 6, 0];

// The test level that also keeps game events and particle spots.
struct Rig {
    l: TestLevel,
    events: Vec<Emission>,
    notes: Vec<[f64; 3]>,
}

impl Level for Rig {
    fn block(&self, pos: Pos) -> u32 {
        self.l.block(pos)
    }
    fn write(&mut self, pos: Pos, state: u32) -> Option<u32> {
        self.l.write(pos, state)
    }
    fn is_loaded(&self, pos: Pos) -> bool {
        self.l.is_loaded(pos)
    }
    fn block_entity(&self, pos: Pos) -> Option<&BlockEntity> {
        self.l.block_entity(pos)
    }
    fn block_entity_mut(&mut self, pos: Pos) -> Option<&mut BlockEntity> {
        self.l.block_entity_mut(pos)
    }
    fn set_block_entity(&mut self, pos: Pos, be: BlockEntity) {
        self.l.set_block_entity(pos, be)
    }
    fn remove_block_entity(&mut self, pos: Pos) -> Option<BlockEntity> {
        self.l.remove_block_entity(pos)
    }
    fn game_time(&self) -> i64 {
        self.l.game_time()
    }
    fn next_int(&mut self, bound: i32) -> i32 {
        self.l.next_int(bound)
    }
    fn next_float(&mut self) -> f32 {
        self.l.next_float()
    }
    fn next_double(&mut self) -> f64 {
        self.l.next_double()
    }
    fn schedule_tick(&mut self, pos: Pos, block: u32, delay: i32, priority: i8) {
        self.l.schedule_tick(pos, block, delay, priority)
    }
    fn schedule_fluid_tick(&mut self, pos: Pos, fluid: u32, delay: i32) {
        self.l.schedule_fluid_tick(pos, fluid, delay)
    }
    fn has_scheduled_tick(&self, pos: Pos, block: u32) -> bool {
        self.l.has_scheduled_tick(pos, block)
    }
    fn level_event(&mut self, event: i32, pos: Pos, data: i32) {
        self.l.level_event(event, pos, data)
    }
    fn block_event(&mut self, pos: Pos, block: u32, b0: u8, b1: u8) {
        self.l.block_event(pos, block, b0, b1)
    }
    fn sound(&mut self, pos: [f64; 3], sound: &str, volume: f32, pitch: f32) {
        self.l.sound(pos, sound, volume, pitch)
    }
    fn spawn_item(&mut self, pos: [f64; 3], item: ItemStack) {
        self.l.spawn_item(pos, item)
    }
    fn spawn_entity(&mut self, kind: &str, pos: [f64; 3], data: Compound) {
        self.l.spawn_entity(kind, pos, data)
    }
    fn place_feature(&mut self, feature: &str, pos: Pos) -> bool {
        self.l.place_feature(feature, pos)
    }
    fn raw_brightness(&self, pos: Pos) -> i32 {
        self.l.raw_brightness(pos)
    }
    fn is_raining_at(&self, pos: Pos) -> bool {
        self.l.is_raining_at(pos)
    }
    fn game_event(&mut self, e: Emission) {
        self.events.push(e);
    }
    fn particles(&mut self, _p: Particle, pos: [f64; 3], _c: i32, _s: [f32; 3], _v: f32) {
        self.notes.push(pos);
    }
}

fn rig() -> Rig {
    Rig {
        l: TestLevel::new(),
        events: Vec::new(),
        notes: Vec::new(),
    }
}

// Places a block like an item would.
fn place(r: &mut Rig, pos: Pos, name: &str) -> u32 {
    let default = state::default_of(name);
    let c = [
        pos[0] as f64 + 0.5,
        pos[1] as f64 + 0.5,
        pos[2] as f64 + 0.5,
    ];
    let ctx = PlaceContext {
        pos,
        clicked: pos,
        face: Dir::Up,
        hit: c,
        yaw: 0.0,
        pitch: 0.0,
        sneaking: false,
        replacing_clicked: false,
        item: ItemStack::empty(),
        player: Some(1),
        dispensed: None,
    };
    let s = behaviour(default)
        .placement_state(r, &ctx, default)
        .expect("placeable");
    set_block(r, pos, s, flags::ALL);
    r.block(pos)
}

fn use_ctx(item: ItemStack) -> UseContext {
    UseContext {
        may_build: true,
        player: 1,
        hand: 0,
        item,
        creative: false,
        sneaking: false,
        face: Dir::Up,
        hit: [0.5; 3],
        inside: false,
        yaw: 0.0,
        pitch: 0.0,
        eye: [0.5, 1.6, 0.5],
        reach: 4.5,
        actions: Vec::new(),
        clicker: Default::default(),
    }
}

fn disc(name: &str) -> ItemStack {
    stack(&format!("minecraft:music_disc_{name}"), 1)
}

fn name(s: &ItemStack) -> &'static str {
    magnetite_data::registries::ITEM
        .name(s.item as u32)
        .unwrap_or("")
}

// Puts a disc in by hand.
fn insert(r: &mut Rig, d: ItemStack) -> UseResult {
    let s = r.block(JUKEBOX);
    behaviour(s).use_item_on(r, s, JUKEBOX, &mut use_ctx(d))
}

// Takes the disc out by hand.
fn take(r: &mut Rig) -> UseResult {
    let s = r.block(JUKEBOX);
    behaviour(s).use_without_item(r, s, JUKEBOX, &mut use_ctx(ItemStack::empty()))
}

fn record_name(r: &Rig) -> Option<&'static str> {
    record_of(r, JUKEBOX).map(|s| name(&s))
}

fn fill_chest(r: &mut Rig, slots: &[(usize, ItemStack)]) {
    let mut items = vec![ItemStack::empty(); 27];
    for (i, s) in slots {
        items[*i] = s.clone();
    }
    let be = r.block_entity_mut(ABOVE).expect("chest entity");
    crate::redstone::container::write_items(be, &items);
}

fn chest_items(r: &Rig) -> Vec<ItemStack> {
    let be = r.block_entity(ABOVE).expect("chest entity");
    crate::redstone::container::read_items(be, 27)
}

// Jumps to the end of the song so the next tick stops it.
fn end_song(r: &mut Rig) {
    let be = r.block_entity_mut(JUKEBOX).expect("jukebox entity");
    be.data.insert(SONG_TICKS.into(), Tag::Long(1_000_000));
}

fn block_changes(r: &Rig) -> usize {
    r.events
        .iter()
        .filter(|e| e.event == GameEvent::BlockChange)
        .count()
}

fn songs_started(r: &Rig) -> usize {
    r.l.events.iter().filter(|e| e.0 == 1010).count()
}

#[test]
fn playlist_mode_follows_a_single_chest_above() {
    let mut r = rig();
    let j = place(&mut r, JUKEBOX, "minecraft:jukebox");
    assert!(!flag(j, "playlist_mode"));
    place(&mut r, ABOVE, "minecraft:chest");
    assert!(flag(r.block(JUKEBOX), "playlist_mode"), "a shape update");
    // A second chest beside it makes a double chest.
    place(&mut r, [1, 6, 0], "minecraft:chest");
    assert_ne!(prop(r.block(ABOVE), "type"), Some("single"));
    assert!(!flag(r.block(JUKEBOX), "playlist_mode"));
    set_block(&mut r, [1, 6, 0], 0, flags::ALL);
    assert!(flag(r.block(JUKEBOX), "playlist_mode"));
    set_block(&mut r, ABOVE, 0, flags::ALL);
    assert!(!flag(r.block(JUKEBOX), "playlist_mode"));
    // Trapped and copper chests are in the tag.
    for (block, on) in [
        ("minecraft:trapped_chest", true),
        ("minecraft:copper_chest", true),
        ("minecraft:waxed_oxidized_copper_chest", true),
        ("minecraft:barrel", false),
    ] {
        place(&mut r, ABOVE, block);
        assert_eq!(flag(r.block(JUKEBOX), "playlist_mode"), on, "{block}");
        set_block(&mut r, ABOVE, 0, flags::ALL);
    }
    // A jukebox placed under a chest starts in playlist mode.
    place(&mut r, [4, 6, 4], "minecraft:chest");
    assert!(flag(
        place(&mut r, [4, 5, 4], "minecraft:jukebox"),
        "playlist_mode"
    ));
    // A chest that shows up without shape updates is seen on a neighbour change.
    let quiet = [8, 5, 8];
    place(&mut r, quiet, "minecraft:jukebox");
    r.l.put([8, 6, 8], "minecraft:chest");
    r.set_block_entity([8, 6, 8], BlockEntity::new("minecraft:chest"));
    assert!(!flag(r.block(quiet), "playlist_mode"));
    let chest = state::block_id(r.block([8, 6, 8]));
    crate::update::neighbor_changed(&mut r, quiet, chest);
    assert!(flag(r.block(quiet), "playlist_mode"));
    assert!(jukebox_playlist_mode(&r, quiet));
}

#[test]
fn next_position_wraps_and_skips_other_items() {
    let mut items = vec![ItemStack::empty(); 5];
    assert_eq!(next_playlist_position(&items, -1), None);
    items[1] = disc("cat");
    items[3] = stack("minecraft:stone", 1);
    items[4] = disc("13");
    assert_eq!(next_playlist_position(&items, -1), Some(1));
    assert_eq!(next_playlist_position(&items, 1), Some(4));
    assert_eq!(next_playlist_position(&items, 4), Some(1));
    // Out of range starts clamp.
    assert_eq!(next_playlist_position(&items, -7), Some(1));
    assert_eq!(next_playlist_position(&items, 99), Some(1));
    assert_eq!(next_playlist_position(&[], 0), None);
}

#[test]
fn a_playlist_takes_discs_from_the_chest_and_loops() {
    let mut r = rig();
    place(&mut r, JUKEBOX, "minecraft:jukebox");
    place(&mut r, ABOVE, "minecraft:chest");
    fill_chest(
        &mut r,
        &[
            (2, disc("cat")),
            (4, stack("minecraft:stone", 3)),
            (5, disc("blocks")),
        ],
    );
    assert_eq!(jukebox_playlist_position(&r, JUKEBOX), -1);
    // An empty playlist jukebox pulls the first disc.
    tick_jukebox(&mut r, JUKEBOX);
    assert_eq!(record_name(&r), Some("minecraft:music_disc_cat"));
    assert!(flag(r.block(JUKEBOX), "has_record"));
    assert!(is_playing(&r, JUKEBOX));
    assert_eq!(songs_started(&r), 1);
    assert_eq!(jukebox_playlist_position(&r, JUKEBOX), 2);
    assert!(chest_items(&r)[2].is_empty());
    // The song ends and the next disc swaps in.
    end_song(&mut r);
    tick_jukebox(&mut r, JUKEBOX);
    assert_eq!(record_name(&r), Some("minecraft:music_disc_blocks"));
    assert_eq!(name(&chest_items(&r)[5]), "minecraft:music_disc_cat");
    assert_eq!(jukebox_playlist_position(&r, JUKEBOX), 5);
    assert!(is_playing(&r, JUKEBOX));
    assert_eq!(songs_started(&r), 2);
    // The search wraps around the chest back to the slot it came from.
    end_song(&mut r);
    tick_jukebox(&mut r, JUKEBOX);
    assert_eq!(record_name(&r), Some("minecraft:music_disc_cat"));
    let items = chest_items(&r);
    assert_eq!(name(&items[5]), "minecraft:music_disc_blocks");
    assert_eq!(items[4].count, 3, "stone is never played");
    // The position is saved with the jukebox.
    assert_eq!(
        r.block_entity(JUKEBOX).unwrap().data.get(PLAYLIST_POSITION),
        Some(&Tag::Int(5))
    );
}

#[test]
fn a_lone_disc_loops_only_in_playlist_mode() {
    let mut r = rig();
    place(&mut r, JUKEBOX, "minecraft:jukebox");
    place(&mut r, ABOVE, "minecraft:chest");
    assert_eq!(insert(&mut r, disc("cat")), UseResult::Success);
    assert_eq!(songs_started(&r), 1);
    // With no disc in the chest the same song starts again.
    end_song(&mut r);
    tick_jukebox(&mut r, JUKEBOX);
    assert_eq!(songs_started(&r), 2);
    assert!(is_playing(&r, JUKEBOX));
    assert_eq!(record_name(&r), Some("minecraft:music_disc_cat"));
    assert_eq!(jukebox_playlist_position(&r, JUKEBOX), -1);
    // Without the chest the song stops and the disc stays.
    set_block(&mut r, ABOVE, 0, flags::ALL);
    end_song(&mut r);
    tick_jukebox(&mut r, JUKEBOX);
    tick_jukebox(&mut r, JUKEBOX);
    assert_eq!(songs_started(&r), 2);
    assert!(!is_playing(&r, JUKEBOX));
    assert!(r.l.events.iter().any(|e| e.0 == 1011));
    assert_eq!(record_name(&r), Some("minecraft:music_disc_cat"));
    assert!(flag(r.block(JUKEBOX), "has_record"));
}

#[test]
fn a_popped_disc_flies_over_the_playlist_chest() {
    let mut r = rig();
    place(&mut r, JUKEBOX, "minecraft:jukebox");
    place(&mut r, ABOVE, "minecraft:chest");
    insert(&mut r, disc("cat"));
    assert_eq!(take(&mut r), UseResult::Success);
    let (at, item) = r.l.items.last().cloned().expect("a dropped disc");
    assert_eq!(name(&item), "minecraft:music_disc_cat");
    assert_eq!(at, [0.5, 5.0 + 2.200000047683716, 0.5]);
    assert!(!flag(r.block(JUKEBOX), "has_record"));
    assert!(!is_playing(&r, JUKEBOX));
    // Without a chest it pops just above the jukebox near the middle.
    set_block(&mut r, ABOVE, 0, flags::ALL);
    insert(&mut r, disc("cat"));
    take(&mut r);
    let (at, _) = r.l.items.last().cloned().expect("a dropped disc");
    assert_eq!(at[1], 6.01);
    assert!((at[0] - 0.5).abs() <= 0.35 && (at[2] - 0.5).abs() <= 0.35);
    assert_eq!(take(&mut r), UseResult::Pass);
}

#[test]
fn playlist_inserts_make_one_block_change_and_notes_rise() {
    let mut r = rig();
    place(&mut r, JUKEBOX, "minecraft:jukebox");
    // A plain jukebox reports its own change and the player change.
    insert(&mut r, disc("cat"));
    assert_eq!(block_changes(&r), 2);
    tick_jukebox(&mut r, JUKEBOX);
    assert_eq!(r.notes, vec![[0.5, 5.0 + f64::from(1.2f32), 0.5]]);
    take(&mut r);
    place(&mut r, ABOVE, "minecraft:chest");
    r.events.clear();
    r.notes.clear();
    // In playlist mode only the player change is left.
    insert(&mut r, disc("cat"));
    assert_eq!(block_changes(&r), 1);
    assert!(r.events.iter().any(|e| e.source.is_some()));
    tick_jukebox(&mut r, JUKEBOX);
    assert_eq!(r.notes, vec![[0.5, 5.0 + f64::from(2.2f32), 0.5]]);
}

#[test]
fn the_comparator_reads_the_song_and_the_jukebox_powers_while_playing() {
    let mut r = rig();
    let j = place(&mut r, JUKEBOX, "minecraft:jukebox");
    let b = behaviour(j);
    assert!(b.is_signal_source(j));
    assert_eq!(b.analog_output(&r, j, JUKEBOX), Some(0));
    insert(&mut r, disc("cat"));
    let j = r.block(JUKEBOX);
    assert_eq!(b.analog_output(&r, j, JUKEBOX), Some(2));
    assert_eq!(b.signal(&r, j, JUKEBOX, Dir::North), 15);
    end_song(&mut r);
    tick_jukebox(&mut r, JUKEBOX);
    assert_eq!(b.signal(&r, j, JUKEBOX, Dir::North), 0);
    assert_eq!(b.analog_output(&r, j, JUKEBOX), Some(2));
}

#[test]
fn a_jukebox_item_with_a_disc_places_with_the_record_flag() {
    let mut r = rig();
    let j = place(&mut r, JUKEBOX, "minecraft:jukebox");
    let be = r.block_entity_mut(JUKEBOX).expect("jukebox entity");
    be.data.insert(
        RECORD.into(),
        Tag::Compound(magnetite_entity::item_to_nbt(&disc("cat"))),
    );
    behaviour(j).placed_by(&mut r, j, JUKEBOX, Some(1));
    assert!(flag(r.block(JUKEBOX), "has_record"));
}

#[test]
fn a_song_written_into_the_disc_plays_for_its_own_time() {
    use magnetite_protocol::types::JukeboxSongDef;
    let mut r = rig();
    place(&mut r, JUKEBOX, "minecraft:jukebox");
    let mut own = disc("cat");
    let song = JukeboxSongDef {
        sound: magnetite_entity::any_sound("test:tune"),
        description: "Tune".into(),
        length_in_seconds: 2.0,
        comparator_output: 11,
    };
    let song = ComponentValue::Jukebox(Holder::Direct(song));
    crate::items::stack::set_component(&mut own, "minecraft:jukebox_playable", song);
    insert(&mut r, own);
    assert!(r.l.events.iter().any(|e| e.0 == 1010 && e.2 == -1));
    let j = r.block(JUKEBOX);
    assert_eq!(behaviour(j).analog_output(&r, j, JUKEBOX), Some(11));
    for _ in 0..60 {
        tick_jukebox(&mut r, JUKEBOX);
    }
    assert!(is_playing(&r, JUKEBOX));
    tick_jukebox(&mut r, JUKEBOX);
    assert!(!is_playing(&r, JUKEBOX));
}
