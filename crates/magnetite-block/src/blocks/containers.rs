// Chests, barrels, furnaces, shulker boxes, workbenches and other blocks that hold items or open menus.

use super::attached::default_entity;
use super::util::*;
use crate::behaviour::{Behaviour, PlaceContext, UseAction, UseContext, UseResult};
use crate::level::{BeesOut, Dir, Level, Pos, center, offset};
use crate::state::{self, flag, int, prop, with};
use magnetite_entity::loot_refill::{forget_table, sealed};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::{ComponentValue, Holder, ItemStack};
use magnetite_world::BlockEntity;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// Spawns the items of a list tag.
pub fn drop_items(level: &mut dyn Level, pos: Pos, items: Vec<ItemStack>) {
    // The last part of a huge stack holds all that is left.
    const MOST_PARTS: usize = 64;
    for mut stack in items {
        let mut parts = 0;
        let (x, y, z) = (
            pos[0] as f64 + level.next_double() * 0.75 + 0.125,
            pos[1] as f64 + level.next_double() * 0.75,
            pos[2] as f64 + level.next_double() * 0.75 + 0.125,
        );
        while stack.count > 0 {
            parts += 1;
            let n = match parts {
                MOST_PARTS => stack.count,
                _ => (level.next_int(21) + 10).min(stack.count),
            };
            let mut part = stack.clone();
            part.count = n;
            stack.count -= n;
            level.spawn_item([x, y, z], part);
        }
    }
}

/// Item stacks saved under a list key of a block entity.
pub fn saved_items(be: &BlockEntity, key: &str) -> Vec<ItemStack> {
    match be.data.get(key) {
        Some(Tag::List(list)) => list
            .iter()
            .filter_map(Tag::as_compound)
            .filter_map(magnetite_entity::item_from_nbt)
            .collect(),
        _ => Vec::new(),
    }
}

fn copper_age(state: u32) -> i32 {
    let n = short(state);
    if n.contains("exposed") {
        1
    } else if n.contains("weathered") {
        2
    } else if n.contains("oxidized") {
        3
    } else {
        0
    }
}

fn unwaxed(state: u32) -> u32 {
    let n = short(state);
    match n.strip_prefix("waxed_") {
        Some(base) => state::copy_props(state, block_default(&format!("minecraft:{base}"))),
        None => state,
    }
}

// A double copper chest takes the less oxidized block of its two halves.
fn copper_sync(level: &dyn Level, pos: Pos, s: u32) -> u32 {
    if !short(s).ends_with("copper_chest") || prop(s, "type") == Some("single") {
        return s;
    }
    let c = level.block(offset(pos, chest_connected(s)));
    if !short(c).ends_with("copper_chest") {
        return s;
    }
    let (mut a, mut b) = (s, c);
    if short(a).starts_with("waxed_") != short(b).starts_with("waxed_") {
        a = unwaxed(a);
        b = unwaxed(b);
    }
    let pick = if copper_age(s) <= copper_age(c) { a } else { b };
    state::copy_props(s, state::default_state(pick))
}

/// Tells a container block that its number of viewers changed.
pub fn viewers_changed(level: &mut dyn Level, pos: Pos, count: i32) {
    let s = level.block(pos);
    let id = state::block_id(s);
    match short(s) {
        "barrel" => {
            set(level, pos, state::with_flag(s, "open", count > 0));
        }
        n if n.ends_with("chest") || n.ends_with("shulker_box") => {
            level.block_event(pos, id, 1, count.clamp(0, 255) as u8);
            if n == "trapped_chest" {
                crate::redstone::trapped_chest_viewers_changed(level, pos, count);
            }
        }
        _ => {}
    }
}

/// What a container block is.
#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    /// Single and double chests.
    Chest,
    /// Ender chests.
    EnderChest,
    /// Barrels.
    Barrel,
    /// Furnaces, smokers and blast furnaces.
    Furnace,
    /// Brewing stands.
    Brewing,
    /// Shulker boxes.
    Shulker,
    /// Beacons.
    Beacon,
}

/// Blocks with a container block entity.
pub struct Container(pub Kind);

// Chests that join into a double chest.
fn chest_joins(this: u32, other: u32) -> bool {
    if short(this).ends_with("copper_chest") {
        short(other).ends_with("copper_chest")
    } else {
        same_block(other, this)
    }
}

fn chest_partner_facing(level: &dyn Level, pos: Pos, dir: Dir, this: u32) -> Option<Dir> {
    let s = level.block(offset(pos, dir));
    (chest_joins(this, s) && prop(s, "type") == Some("single")).then(|| facing(s))
}

/// The state a chest takes when set facing a way.
pub fn chest_state_at(level: &dyn Level, pos: Pos, default: u32, f: Dir) -> u32 {
    let kind = chest_type(level, pos, f, default);
    let s = with(with_dir(default, "facing", f), "type", kind);
    copper_sync(level, pos, s)
}

fn chest_connected(state: u32) -> Dir {
    let f = facing(state);
    if prop(state, "type") == Some("left") {
        f.clockwise()
    } else {
        f.counter_clockwise()
    }
}

fn chest_type(level: &dyn Level, pos: Pos, f: Dir, this: u32) -> &'static str {
    if chest_partner_facing(level, pos, f.clockwise(), this) == Some(f) {
        "left"
    } else if chest_partner_facing(level, pos, f.counter_clockwise(), this) == Some(f) {
        "right"
    } else {
        "single"
    }
}

fn blocked_above(level: &dyn Level, pos: Pos) -> bool {
    magnetite_data::block_data::is_redstone_conductor(level.block(offset(pos, Dir::Up)))
}

/// True when a cat sits on a chest.
pub(crate) fn cat_above(level: &dyn Level, pos: Pos) -> bool {
    let lo = offset(pos, Dir::Up).map(f64::from);
    level.cat_sits_in(lo, lo.map(|v| v + 1.0))
}

/// True when something on a chest or its other half keeps it shut.
pub fn chest_shut(level: &dyn Level, state: u32, pos: Pos) -> bool {
    let other = prop(state, "type")
        .filter(|&t| t != "single")
        .map(|_| offset(pos, chest_connected(state)));
    let shut = |p: Pos| blocked_above(level, p) || cat_above(level, p);
    shut(pos) || other.is_some_and(shut)
}

impl Container {
    fn items(level: &dyn Level, pos: Pos) -> Vec<ItemStack> {
        level
            .block_entity(pos)
            .map(|b| saved_items(b, "Items"))
            .unwrap_or_default()
    }
}

impl Behaviour for Container {
    fn is_signal_source(&self, state: u32) -> bool {
        crate::state::is(state, "minecraft:trapped_chest")
    }
    fn signal(&self, level: &dyn Level, state: u32, pos: Pos, _dir: Dir) -> i32 {
        if crate::state::is(state, "minecraft:trapped_chest") {
            crate::redstone::trapped_chest_signal(level, pos)
        } else {
            0
        }
    }
    fn direct_signal(&self, level: &dyn Level, state: u32, pos: Pos, dir: Dir) -> i32 {
        if dir == Dir::Up {
            self.signal(level, state, pos, dir)
        } else {
            0
        }
    }
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let h = ctx.horizontal_facing();
        Some(match self.0 {
            Kind::Chest => {
                let mut kind = "single";
                let mut f = h.opposite();
                let click = ctx.face;
                if click.is_horizontal() && ctx.sneaking {
                    let n = chest_partner_facing(level, ctx.pos, click.opposite(), default);
                    if let Some(nf) = n.filter(|nf| nf.axis() != click.axis()) {
                        f = nf;
                        kind = if f.counter_clockwise() == click.opposite() {
                            "right"
                        } else {
                            "left"
                        };
                    }
                }
                if kind == "single" && !ctx.sneaking {
                    kind = chest_type(level, ctx.pos, f, default);
                }
                let s = with(with_dir(default, "facing", f), "type", kind);
                copper_sync(level, ctx.pos, waterlog_from(level, ctx.pos, s))
            }
            Kind::EnderChest => {
                waterlog_from(level, ctx.pos, with_dir(default, "facing", h.opposite()))
            }
            Kind::Barrel => with_dir(
                default,
                "facing",
                ctx.nearest_looking_direction().opposite(),
            ),
            Kind::Furnace => with_dir(default, "facing", h.opposite()),
            Kind::Shulker => with_dir(default, "facing", ctx.face),
            Kind::Brewing | Kind::Beacon => default,
        })
    }
    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        dir: Dir,
        _npos: Pos,
        n: u32,
    ) -> u32 {
        keep_water(level, state, pos);
        if self.0 != Kind::Chest {
            return state;
        }
        let joins = chest_joins(state, n);
        let mut out = state;
        if joins && dir.is_horizontal() {
            let nt = prop(n, "type").unwrap_or("single");
            if prop(state, "type") == Some("single")
                && nt != "single"
                && facing(state) == facing(n)
                && chest_connected(n) == dir.opposite()
            {
                out = with(state, "type", if nt == "left" { "right" } else { "left" });
            }
        } else if prop(state, "type") != Some("single") && chest_connected(state) == dir {
            return with(state, "type", "single");
        }
        // A joined copper chest takes the block of its other half.
        if joins
            && short(out).ends_with("copper_chest")
            && prop(out, "type") != Some("single")
            && chest_connected(out) == dir
        {
            return state::copy_props(out, state::default_state(n));
        }
        out
    }
    fn player_will_destroy(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        player: i32,
        creative: bool,
    ) {
        // A shulker box keeps its items.
        if self.0 == Kind::Shulker {
            let who = if creative {
                None
            } else {
                level.loot_party(player)
            };
            crate::container_loot::unpack(level, pos, who.as_ref());
            if creative && Self::items(level, pos).iter().any(|i| !i.is_empty()) {
                drop_whole(level, state, pos, center(pos));
            }
            // The dropped box never fills again.
            if let Some(be) = level.block_entity_mut(pos)
                && !sealed(&be.data)
            {
                forget_table(&mut be.data);
            }
        }
    }
    fn pre_remove(&self, level: &mut dyn Level, _state: u32, pos: Pos) {
        if matches!(self.0, Kind::Shulker | Kind::EnderChest) {
            return;
        }
        crate::container_loot::unpack(level, pos, None);
        let items = Self::items(level, pos);
        drop_items(level, pos, items);
        if self.0 == Kind::Furnace {
            drop_experience(level, pos);
        }
    }
    fn use_without_item(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        match self.0 {
            Kind::EnderChest if blocked_above(level, pos) => return UseResult::Success,
            Kind::Chest if chest_shut(level, state, pos) => return UseResult::Success,
            Kind::Shulker if !shulker_can_open(level, state, pos) => {
                return UseResult::Success;
            }
            _ => {}
        }
        ctx.actions.push(UseAction::OpenMenu { pos });
        UseResult::Success
    }
    fn new_block_entity(&self, state: u32) -> Option<BlockEntity> {
        default_entity(state)
    }
}

/// Tells plugins that a block entity left the world. Only a lit beacon makes a sound.
pub fn block_entity_gone(level: &mut dyn Level, pos: Pos) {
    let Some(be) = level.block_entity(pos) else {
        return;
    };
    if be.kind != "minecraft:beacon" {
        return;
    }
    let levels = be.data.get("Levels").and_then(Tag::as_i64);
    crate::asks::beacon_state(pos, false);
    if levels.is_some_and(|v| v > 0) {
        level.sound(center(pos), "minecraft:block.beacon.deactivate", 1.0, 1.0);
    }
}

// A broken furnace gives the experience nobody took yet.
fn drop_experience(level: &mut dyn Level, pos: Pos) {
    use magnetite_inventory::furnace::{Furnace, experience};
    let Some(be) = level.block_entity(pos) else {
        return;
    };
    let used = Furnace::load(&be.data).used;
    for xp in experience(&used, || level.next_float()) {
        let xp = crate::asks::furnace_exp(pos, None, xp);
        crate::loot::award_xp(level, pos, xp, magnetite_entity::OrbReason::Furnace, None);
    }
}

// The shulker opens when the half block in front of it holds no collision.
fn shulker_can_open(level: &dyn Level, state: u32, pos: Pos) -> bool {
    let f = facing(state);
    let n = level.block(offset(pos, f));
    let axis = match f {
        Dir::West | Dir::East => 0,
        Dir::Down | Dir::Up => 1,
        _ => 2,
    };
    magnetite_data::blocks::collision_boxes(n)
        .iter()
        .all(|b| match f {
            Dir::Up | Dir::South | Dir::East => b[axis] >= 0.5 - 1.0e-6,
            _ => b[axis + 3] <= 0.5 + 1.0e-6,
        })
}

/// Blocks that only open a menu.
pub struct Workbench(pub Bench);

/// Placement rule of a workbench.
#[derive(Clone, Copy)]
pub enum Bench {
    /// No facing.
    Plain,
    /// Facing opposite of the look direction.
    Opposite,
    /// On a floor, a wall or a ceiling.
    FaceAttached,
}

impl Behaviour for Workbench {
    fn placement_state(&self, _level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        match self.0 {
            Bench::Plain => Some(default),
            Bench::Opposite => Some(with_dir(
                default,
                "facing",
                ctx.horizontal_facing().opposite(),
            )),
            Bench::FaceAttached => super::attached::face_attached(ctx, default),
        }
    }
    fn use_without_item(
        &self,
        _level: &mut dyn Level,
        _state: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        ctx.actions.push(UseAction::OpenMenu { pos });
        UseResult::Success
    }
    fn new_block_entity(&self, state: u32) -> Option<BlockEntity> {
        default_entity(state)
    }
}

/// Jukeboxes hold one music disc and play through the single chest above in playlist mode.
pub struct Jukebox;

impl Behaviour for Jukebox {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        Some(with_playlist_mode(level, default, ctx.pos))
    }
    fn neighbor_changed(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        _source: u32,
        _moved: bool,
    ) {
        let updated = with_playlist_mode(level, state, pos);
        if updated != state {
            set_quiet(level, pos, updated);
        }
    }
    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        _dir: Dir,
        _npos: Pos,
        _n: u32,
    ) -> u32 {
        with_playlist_mode(level, state, pos)
    }
    fn placed_by(&self, level: &mut dyn Level, state: u32, pos: Pos, _player: Option<i32>) {
        // A jukebox item that carries a disc places with the record flag.
        if level
            .block_entity(pos)
            .is_some_and(|b| b.data.contains_key(RECORD))
        {
            set_quiet(level, pos, with_flag_(state, true));
        }
    }
    fn is_signal_source(&self, _state: u32) -> bool {
        true
    }
    fn signal(&self, level: &dyn Level, _state: u32, pos: Pos, _dir: Dir) -> i32 {
        if is_playing(level, pos) { 15 } else { 0 }
    }
    fn analog_output(&self, level: &dyn Level, _state: u32, pos: Pos) -> Option<i32> {
        let song = record_of(level, pos).and_then(|d| song_of(&d));
        Some(song.map_or(0, |s| s.signal))
    }
    fn pre_remove(&self, level: &mut dyn Level, _state: u32, pos: Pos) {
        pop_out(level, pos);
    }
    fn use_item_on(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        // Anything with a jukebox song goes in.
        if flag(state, "has_record") || !is_music_disc(&ctx.item) {
            return UseResult::TryEmptyHand;
        }
        let mut disc = ctx.item.clone();
        disc.count = 1;
        if !ctx.creative {
            ctx.item.count -= 1;
        }
        set_the_item(level, pos, disc);
        crate::game_event(
            level,
            crate::GameEvent::BlockChange,
            pos,
            Some(ctx.player),
            Some(state),
        );
        UseResult::Success
    }
    fn use_without_item(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        _ctx: &mut UseContext,
    ) -> UseResult {
        if flag(state, "has_record") && level.block_entity(pos).is_some() {
            pop_out(level, pos);
            UseResult::Success
        } else {
            UseResult::Pass
        }
    }
    fn new_block_entity(&self, state: u32) -> Option<BlockEntity> {
        default_entity(state)
    }
}

fn with_flag_(state: u32, v: bool) -> u32 {
    state::with_flag(state, "has_record", v)
}

/// Saved disc of a jukebox.
const RECORD: &str = "RecordItem";
/// Saved ticks of the song a jukebox plays.
const SONG_TICKS: &str = "ticks_since_song_started";
/// Saved slot of the container above that the playlist reached.
const PLAYLIST_POSITION: &str = "playlist_position";

/// True when a jukebox plays through the single chest above it.
pub fn jukebox_playlist_mode(level: &dyn Level, pos: Pos) -> bool {
    let above = offset(pos, Dir::Up);
    let s = level.block(above);
    in_tag(s, "minecraft:jukebox_containers")
        && level
            .block_entity(above)
            .is_some_and(|b| crate::redstone::container::container_size(&b.kind).is_some())
        && (!magnetite_data::block_data::is_a(s, "ChestBlock") || prop(s, "type") == Some("single"))
}

// The state with playlist mode set from the block above.
fn with_playlist_mode(level: &dyn Level, state: u32, pos: Pos) -> u32 {
    state::with_flag(state, "playlist_mode", jukebox_playlist_mode(level, pos))
}

/// Playlist slot of a jukebox for its menu data slot.
pub fn jukebox_playlist_position(level: &dyn Level, pos: Pos) -> i32 {
    playlist_position(level, pos).unwrap_or(-1)
}

fn playlist_position(level: &dyn Level, pos: Pos) -> Option<i32> {
    let v = level.block_entity(pos)?.data.get(PLAYLIST_POSITION)?;
    v.as_i64().map(|v| v as i32)
}

fn set_playlist_position(level: &mut dyn Level, pos: Pos, slot: Option<usize>) {
    let slot = slot.map(|s| s as i32);
    if playlist_position(level, pos) == slot {
        return;
    }
    if let Some(be) = level.block_entity_mut(pos) {
        match slot {
            Some(s) => {
                be.data.insert(PLAYLIST_POSITION.into(), Tag::Int(s));
            }
            None => {
                be.data.shift_remove(PLAYLIST_POSITION);
            }
        }
    }
}

// Anything with a jukebox song counts as a disc.
fn is_music_disc(stack: &ItemStack) -> bool {
    !stack.is_empty() && crate::items::stack::has_component(stack, "minecraft:jukebox_playable")
}

// Next slot after a start slot that holds a disc.
fn next_playlist_position(items: &[ItemStack], start: i32) -> Option<usize> {
    let size = items.len() as i32;
    let start = start.clamp(-1, size);
    (1..=size)
        .map(|o| ((start + o) % size) as usize)
        .find(|&slot| is_music_disc(&items[slot]))
}

// What a jukebox plays.
struct Song {
    // Number in the registry. Songs written into the disc have none.
    id: i32,
    ticks: i64,
    signal: i32,
}

fn song_ticks(seconds: f32) -> i64 {
    (seconds * 20.0).ceil() as i64
}

// Song a disc plays.
fn song_of(disc: &ItemStack) -> Option<Song> {
    let songs = magnetite_data::network::registry("minecraft:jukebox_song");
    let name = match crate::items::stack::patched(disc, "minecraft:jukebox_playable") {
        Some(ComponentValue::Jukebox(Holder::Direct(song))) => {
            return Some(Song {
                id: -1,
                ticks: song_ticks(song.length_in_seconds),
                signal: song.comparator_output,
            });
        }
        Some(ComponentValue::Jukebox(Holder::Reference(id))) => {
            songs?.entries.get(*id as usize).map(|e| e.id.clone())?
        }
        _ if crate::items::stack::removed(disc, "minecraft:jukebox_playable") => return None,
        _ => crate::items::stack::default_component(disc, "minecraft:jukebox_playable")?
            .as_str()?
            .to_owned(),
    };
    let (ticks, signal) = song_facts(&name);
    let id = songs.and_then(|r| r.id_of(&name)).unwrap_or(0) as i32;
    Some(Song { id, ticks, signal })
}

// Song length in ticks and comparator output.
fn song_facts(song: &str) -> (i64, i32) {
    static FACTS: OnceLock<Mutex<HashMap<String, (i64, i32)>>> = OnceLock::new();
    let cache = FACTS.get_or_init(Default::default);
    if let Some(f) = cache.lock().ok().and_then(|c| c.get(song).copied()) {
        return f;
    }
    let short = song.strip_prefix("minecraft:").unwrap_or(song);
    let json = magnetite_data::files::data_json(&format!("jukebox_song/{short}.json"));
    let secs = json
        .as_ref()
        .and_then(|j| j["length_in_seconds"].as_f64())
        .unwrap_or(0.0);
    let comparator = json
        .as_ref()
        .and_then(|j| j["comparator_output"].as_i64())
        .unwrap_or(0);
    let facts = (song_ticks(secs as f32), comparator as i32);
    if let Ok(mut c) = cache.lock() {
        c.insert(song.to_owned(), facts);
    }
    facts
}

/// True while the jukebox at a position plays a song.
pub fn jukebox_playing(level: &dyn Level, pos: Pos) -> bool {
    state::is(level.block(pos), "minecraft:jukebox") && is_playing(level, pos)
}

/// Plays the disc inside from the start.
pub fn jukebox_start(level: &mut dyn Level, pos: Pos) -> bool {
    if !state::is(level.block(pos), "minecraft:jukebox") || is_playing(level, pos) {
        return false;
    }
    let Some(disc) = record_of(level, pos).filter(|d| !d.is_empty()) else {
        return false;
    };
    if let Some(song) = song_of(&disc) {
        play_song(level, pos, &song);
    }
    true
}

/// Stops the song and leaves the disc inside.
pub fn jukebox_stop(level: &mut dyn Level, pos: Pos) {
    if state::is(level.block(pos), "minecraft:jukebox") {
        stop_song(level, pos);
    }
}

/// Throws the disc out.
pub fn jukebox_eject(level: &mut dyn Level, pos: Pos) -> bool {
    let full = state::is(level.block(pos), "minecraft:jukebox")
        && record_of(level, pos).is_some_and(|d| !d.is_empty());
    if full {
        pop_out(level, pos);
    }
    full
}

/// Puts the saved disc in again after its data changed.
pub fn jukebox_reload(level: &mut dyn Level, pos: Pos) {
    if state::is(level.block(pos), "minecraft:jukebox") {
        let disc = record_of(level, pos).unwrap_or_default();
        set_the_item(level, pos, disc);
    }
}

fn record_of(level: &dyn Level, pos: Pos) -> Option<ItemStack> {
    match level.block_entity(pos)?.data.get(RECORD) {
        Some(Tag::Compound(c)) => magnetite_entity::item_from_nbt(c),
        _ => None,
    }
}

fn is_playing(level: &dyn Level, pos: Pos) -> bool {
    level
        .block_entity(pos)
        .is_some_and(|b| b.data.contains_key(SONG_TICKS))
}

fn jukebox_id() -> u32 {
    state::block_id(state::default_of("minecraft:jukebox"))
}

// A disc that plays in a playlist jukebox loops.
fn should_loop(level: &dyn Level, pos: Pos) -> bool {
    record_of(level, pos).is_some_and(|d| is_music_disc(&d)) && jukebox_playlist_mode(level, pos)
}

// Puts a disc in or takes it out and plays or stops its song.
pub(super) fn set_the_item(level: &mut dyn Level, pos: Pos, item: ItemStack) {
    let inserted = !item.is_empty();
    let song = song_of(&item).filter(|_| inserted);
    if let Some(be) = level.block_entity_mut(pos) {
        if inserted {
            be.data.insert(
                RECORD.into(),
                Tag::Compound(magnetite_entity::item_to_nbt(&item)),
            );
        } else {
            be.data.shift_remove(RECORD);
        }
    }
    let state = level.block(pos);
    if state::is(state, "minecraft:jukebox") {
        let new = with_flag_(state, inserted);
        set_quiet(level, pos, new);
        // A disc going into a playlist jukebox makes no block change event.
        if !inserted || !jukebox_playlist_mode(level, pos) {
            crate::game_event(level, crate::GameEvent::BlockChange, pos, None, Some(new));
        }
    }
    match song {
        Some(song) => play_song(level, pos, &song),
        None => stop_song(level, pos),
    }
}

// Starts the song of a disc.
fn play_song(level: &mut dyn Level, pos: Pos, song: &Song) {
    if let Some(be) = level.block_entity_mut(pos) {
        be.data.insert(SONG_TICKS.into(), Tag::Long(0));
    }
    level.level_event(1010, pos, song.id);
    on_song_changed(level, pos);
}

// Stops a playing song.
fn stop_song(level: &mut dyn Level, pos: Pos) {
    let playing = level
        .block_entity_mut(pos)
        .and_then(|b| b.data.shift_remove(SONG_TICKS))
        .is_some();
    if playing {
        let state = level.block(pos);
        level.game_event(
            magnetite_entity::gameevent::Emission::at_block(
                magnetite_entity::gameevent::GameEvent::JukeboxStopPlay,
                pos,
            )
            .with_state(Some(state)),
        );
        level.level_event(1011, pos, 0);
        on_song_changed(level, pos);
    }
}

// Loops a stopped playlist and tells neighbours and comparators.
fn on_song_changed(level: &mut dyn Level, pos: Pos) {
    if !is_playing(level, pos) && should_loop(level, pos) {
        try_advance_playlist(level, pos, true);
    }
    let id = jukebox_id();
    crate::update::update_neighbors_at(level, pos, id);
    crate::update::update_neighbour_for_output_signal(level, pos, id);
}

// Swaps in the next disc of the container above or replays the song.
fn try_advance_playlist(level: &mut dyn Level, pos: Pos, replay: bool) {
    use crate::redstone::container::{container_size, read_items, write_items};
    let above = offset(pos, Dir::Up);
    let Some(mut items) = level
        .block_entity(above)
        .and_then(|b| Some(read_items(b, container_size(&b.kind)?)))
    else {
        return;
    };
    let next = next_playlist_position(&items, playlist_position(level, pos).unwrap_or(-1));
    set_playlist_position(level, pos, next);
    let current = record_of(level, pos).unwrap_or_default();
    match next {
        // The disc that played goes where the next one was.
        Some(slot) => {
            let record = std::mem::replace(&mut items[slot], current);
            if let Some(be) = level.block_entity_mut(above) {
                write_items(be, &items);
            }
            let chest = state::block_id(level.block(above));
            crate::update::update_neighbour_for_output_signal(level, above, chest);
            set_the_item(level, pos, record);
        }
        None if replay => set_the_item(level, pos, current),
        None => {}
    }
}

/// One tick of a jukebox.
pub fn tick_jukebox(level: &mut dyn Level, pos: Pos) {
    let state = level.block(pos);
    if !state::is(state, "minecraft:jukebox") {
        return;
    }
    if flag(state, "has_record") {
        if is_playing(level, pos) {
            tick_song(level, pos, state);
        } else if should_loop(level, pos) {
            try_advance_playlist(level, pos, true);
        }
    } else if flag(state, "playlist_mode") {
        try_advance_playlist(level, pos, false);
    }
}

// The song runs out or allays hear it and notes rise.
fn tick_song(level: &mut dyn Level, pos: Pos, state: u32) {
    let Some(ticks) = level
        .block_entity(pos)
        .and_then(|b| b.data.get(SONG_TICKS))
        .and_then(Tag::as_i64)
    else {
        return;
    };
    let length = record_of(level, pos)
        .and_then(|d| song_of(&d))
        .map_or(0, |s| s.ticks);
    if ticks >= length + 20 {
        stop_song(level, pos);
        return;
    }
    if ticks % 20 == 0 {
        level.game_event(
            magnetite_entity::gameevent::Emission::at_block(
                magnetite_entity::gameevent::GameEvent::JukeboxPlay,
                pos,
            )
            .with_state(Some(state)),
        );
        // Notes rise one block higher over a playlist chest.
        let lift = 1.2f32 + if should_loop(level, pos) { 1.0 } else { 0.0 };
        let at = [
            pos[0] as f64 + 0.5,
            pos[1] as f64 + f64::from(lift),
            pos[2] as f64 + 0.5,
        ];
        let color = level.next_int(4) as f32 / 24.0;
        if let Some(note) = magnetite_data::registries::PARTICLE_TYPE.id("minecraft:note") {
            let p = magnetite_protocol::types::Particle {
                kind: note as i32,
                options: magnetite_protocol::types::ParticleOptions::None,
            };
            level.particles(p, at, 0, [color, 0.0, 0.0], 1.0);
        }
    }
    // The counter is server data.
    if let Some(be) = level.block_entity_quiet(pos) {
        be.data.insert(SONG_TICKS.into(), Tag::Long(ticks + 1));
    }
}

// Throws the disc out.
fn pop_out(level: &mut dyn Level, pos: Pos) {
    let Some(item) = record_of(level, pos).filter(|i| !i.is_empty()) else {
        return;
    };
    set_the_item(level, pos, ItemStack::empty());
    let (x, y, z) = (pos[0] as f64, pos[1] as f64, pos[2] as f64);
    let at = if jukebox_playlist_mode(level, pos) {
        [x + 0.5, y + 2.200000047683716, z + 0.5]
    } else {
        let dx = f64::from((level.next_float() - 0.5) * 0.7);
        let dz = f64::from((level.next_float() - 0.5) * 0.7);
        [x + 0.5 + dx, y + 1.01, z + 0.5 + dz]
    };
    level.spawn_item(at, item);
    on_song_changed(level, pos);
}

/// Rolls the harvest table of a full hive that was sheared.
pub(crate) fn honeycomb(
    level: &mut dyn Level,
    state: u32,
    pos: Pos,
    tool: &ItemStack,
    by: Option<i32>,
) -> Vec<ItemStack> {
    let be = level.block_entity(pos).cloned();
    let params = crate::loot::LootParams {
        tool: Some(tool),
        be: be.as_ref(),
        interacting: by,
        ..Default::default()
    };
    let table = "loot_table/harvest/beehive.json";
    crate::loot::roll_path(level, table, state, pos, &params)
}

// Drops a block with everything its block entity holds.
fn drop_whole(level: &mut dyn Level, state: u32, pos: Pos, at: [f64; 3]) {
    let Some(mut held) = level
        .block_entity(pos)
        .map(crate::items::blockentity::components)
    else {
        return;
    };
    if let Some(honey) = prop(state, "honey_level") {
        let mut kept = Compound::new();
        kept.insert("honey_level".into(), Tag::String(honey.to_owned()));
        held.insert("minecraft:block_state".into(), Tag::Compound(kept));
    }
    let mut item = stack(state::name(state), 1);
    crate::loot::apply_components(&mut item, held);
    level.spawn_item(at, item);
}

/// Beehives and bee nests give honey comb and bottles.
pub struct Beehive;

impl Behaviour for Beehive {
    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        _dir: Dir,
        _neighbor_pos: Pos,
        neighbor: u32,
    ) -> u32 {
        if state::is(neighbor, "minecraft:fire") && level.block_entity(pos).is_some() {
            level.release_bees(pos, BeesOut::Fire);
        }
        state
    }
    fn placement_state(&self, _l: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        Some(with_dir(
            default,
            "facing",
            ctx.horizontal_facing().opposite(),
        ))
    }
    fn use_item_on(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        if int(state, "honey_level") < 5 {
            return UseResult::TryEmptyHand;
        }
        let name = item_name(&ctx.item);
        let reset = state::with_int(state, "honey_level", 0);
        if name == "minecraft:shears" {
            let drops = honeycomb(level, state, pos, &ctx.item, Some(ctx.player));
            let asked = crate::asks::shear_block(ctx.player, pos, &ctx.item, ctx.hand, drops);
            let Some(drops) = asked else {
                return UseResult::Pass;
            };
            level.sound(ctx.clicker.feet, "minecraft:block.beehive.shear", 1.0, 1.0);
            crate::game_event(level, crate::GameEvent::Shear, pos, Some(ctx.player), None);
            for item in drops {
                crate::registry::pop_resource(level, pos, item);
            }
            crate::items::hurt_held(level, ctx, 1);
        } else if name == "minecraft:glass_bottle" {
            let fill = "minecraft:item.bottle.fill";
            level.sound_by(Some(ctx.player), ctx.clicker.feet, fill, 1.0, 1.0);
            crate::game_event(
                level,
                crate::GameEvent::FluidPickup,
                pos,
                Some(ctx.player),
                None,
            );
            let honey = stack("minecraft:honey_bottle", 1);
            // Creative players lose the bottle as well.
            ctx.item.count -= 1;
            if ctx.item.count <= 0 {
                ctx.item = honey;
            } else {
                ctx.actions.push(UseAction::Give(honey));
            }
        } else {
            return UseResult::TryEmptyHand;
        }
        crate::update::set_block(level, pos, reset, crate::level::flags::ALL);
        level.release_bees(pos, BeesOut::Harvest(ctx.player));
        UseResult::Success
    }
    fn player_will_destroy(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        _player: i32,
        creative: bool,
    ) {
        if !creative || level.rule("block_drops") == 0 {
            return;
        }
        let bees = level
            .block_entity(pos)
            .and_then(|be| be.data.get("bees"))
            .is_some_and(|b| matches!(b, Tag::List(l) if !l.is_empty()));
        if bees || int(state, "honey_level") > 0 {
            drop_whole(level, state, pos, pos.map(f64::from));
        }
    }
    fn new_block_entity(&self, state: u32) -> Option<BlockEntity> {
        default_entity(state)
    }
}

/// Blocks with a block entity but no other behaviour here.
pub struct EntityOnly;

impl Behaviour for EntityOnly {
    fn new_block_entity(&self, state: u32) -> Option<BlockEntity> {
        default_entity(state)
    }
    fn pre_remove(&self, level: &mut dyn Level, _state: u32, pos: Pos) {
        crate::container_loot::unpack(level, pos, None);
        let items = Container::items(level, pos);
        drop_items(level, pos, items);
    }
}

#[cfg(test)]
#[path = "jukebox_tests.rs"]
mod jukebox_tests;
