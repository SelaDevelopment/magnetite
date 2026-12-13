// Chests, barrels, furnaces, shulker boxes, workbenches and other blocks that hold items or open menus.

use super::attached::default_entity;
use super::util::*;
use crate::behaviour::{Behaviour, PlaceContext, UseAction, UseContext, UseResult};
use crate::level::{Dir, Level, Pos, offset};
use crate::state::{self, flag, int, prop, with};
use magnetite_nbt::Tag;
use magnetite_protocol::types::ItemStack;
use magnetite_world::BlockEntity;

/// Spawns the items of a list tag the way vanilla Containers.dropItemStack does.
pub fn drop_items(level: &mut dyn Level, pos: Pos, items: Vec<ItemStack>) {
    for mut stack in items {
        let (x, y, z) = (
            pos[0] as f64 + level.next_double() * 0.75 + 0.125,
            pos[1] as f64 + level.next_double() * 0.75,
            pos[2] as f64 + level.next_double() * 0.75 + 0.125,
        );
        while stack.count > 0 {
            let n = (level.next_int(21) + 10).min(stack.count);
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

// A double copper chest takes the less oxidized block of its two halves, like vanilla placement.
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

/// Tells a container block that its number of viewers changed, for lids, barrels and trapped chests.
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

// Chests that join into a double chest, like chestCanConnectTo, with any two copper chests.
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

/// The state a chest takes when set facing a way, like CopperChestBlock getFromCopperBlock.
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
        // A joined copper chest takes the block of its other half, like CopperChestBlock.
        if joins
            && short(out).ends_with("copper_chest")
            && prop(out, "type") != Some("single")
            && chest_connected(out) == dir
        {
            return state::copy_props(out, state::default_state(n));
        }
        out
    }
    fn pre_remove(&self, level: &mut dyn Level, _state: u32, pos: Pos) {
        if matches!(self.0, Kind::Shulker | Kind::EnderChest | Kind::Beacon) {
            return;
        }
        crate::container_loot::unpack(level, pos, 0.0);
        let items = Self::items(level, pos);
        drop_items(level, pos, items);
    }
    fn use_without_item(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        match self.0 {
            Kind::Chest | Kind::EnderChest => {
                if blocked_above(level, pos) {
                    return UseResult::Success;
                }
                if self.0 == Kind::Chest
                    && prop(state, "type") != Some("single")
                    && blocked_above(level, offset(pos, chest_connected(state)))
                {
                    return UseResult::Success;
                }
            }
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

/// Blocks that only open a menu, with an optional placement rule.
pub struct Workbench(pub Bench);

/// Placement rule of a workbench.
#[derive(Clone, Copy)]
pub enum Bench {
    /// No facing.
    Plain,
    /// Facing opposite of the look direction.
    Opposite,
    /// Face attached like a grindstone.
    FaceAttached,
}

impl Behaviour for Workbench {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        match self.0 {
            Bench::Plain => Some(default),
            Bench::Opposite => Some(with_dir(
                default,
                "facing",
                ctx.horizontal_facing().opposite(),
            )),
            Bench::FaceAttached => {
                super::attached::FaceAttached.placement_state(level, ctx, default)
            }
        }
    }
    fn can_survive(&self, level: &dyn Level, state: u32, pos: Pos) -> bool {
        match self.0 {
            Bench::FaceAttached => super::attached::FaceAttached.can_survive(level, state, pos),
            _ => true,
        }
    }
    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        dir: Dir,
        npos: Pos,
        n: u32,
    ) -> u32 {
        match self.0 {
            Bench::FaceAttached => {
                super::attached::FaceAttached.update_shape(level, state, pos, dir, npos, n)
            }
            _ => state,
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

/// Jukeboxes hold one music disc.
pub struct Jukebox;

impl Behaviour for Jukebox {
    fn analog_output(&self, level: &dyn Level, _state: u32, pos: Pos) -> Option<i32> {
        let has = level
            .block_entity(pos)
            .is_some_and(|b| b.data.contains_key("RecordItem"));
        Some(if has { 15 } else { 0 })
    }
    fn pre_remove(&self, level: &mut dyn Level, _state: u32, pos: Pos) {
        stop_song(level, pos);
        pop_record(level, pos);
    }
    fn use_item_on(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        let has = flag(state, "has_record");
        // Anything with a jukebox song goes in, like vanilla tryInsertIntoJukebox.
        if !has && song_of(&ctx.item).is_some() {
            let mut disc = ctx.item.clone();
            disc.count = 1;
            if let Some(be) = level.block_entity_mut(pos) {
                be.data.insert(
                    "RecordItem".into(),
                    Tag::Compound(magnetite_entity::item_to_nbt(&disc)),
                );
            }
            if !ctx.creative {
                ctx.item.count -= 1;
            }
            set(level, pos, with_flag_(state, true));
            play_song(level, pos, &disc);
            return UseResult::Success;
        }
        UseResult::TryEmptyHand
    }
    fn use_without_item(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        _ctx: &mut UseContext,
    ) -> UseResult {
        if flag(state, "has_record") {
            stop_song(level, pos);
            pop_record(level, pos);
            set(level, pos, with_flag_(state, false));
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

/// Saved ticks of the song a jukebox plays, like vanilla JukeboxBlockEntity.
const SONG_TICKS: &str = "ticks_since_song_started";

// Song a disc plays, from its jukebox playable component.
fn song_of(disc: &ItemStack) -> Option<String> {
    if let Some(magnetite_protocol::types::ComponentValue::Jukebox(h)) =
        crate::items::stack::patched(disc, "minecraft:jukebox_playable")
        && let magnetite_protocol::types::Holder::Reference(id) = h
    {
        let reg = magnetite_data::network::registry("minecraft:jukebox_song")?;
        return reg.entries.get(*id as usize).map(|e| e.id.clone());
    }
    crate::items::stack::default_component(disc, "minecraft:jukebox_playable")
        .and_then(|v| v.as_str())
        .map(str::to_owned)
}

// Song length in ticks, like vanilla JukeboxSong lengthInTicks.
fn song_ticks(song: &str) -> i64 {
    let short = song.strip_prefix("minecraft:").unwrap_or(song);
    let secs = magnetite_data::files::data_json(&format!("jukebox_song/{short}.json"))
        .and_then(|j| j["length_in_seconds"].as_f64())
        .unwrap_or(0.0);
    (secs as f32 * 20.0).ceil() as i64
}

fn record_of(level: &dyn Level, pos: Pos) -> Option<ItemStack> {
    match level.block_entity(pos)?.data.get("RecordItem") {
        Some(Tag::Compound(c)) => magnetite_entity::item_from_nbt(c),
        _ => None,
    }
}

// Starts the song of a disc, like vanilla JukeboxSongPlayer play.
fn play_song(level: &mut dyn Level, pos: Pos, disc: &ItemStack) {
    let Some(song) = song_of(disc) else {
        return;
    };
    let id = magnetite_data::network::registry("minecraft:jukebox_song")
        .and_then(|r| r.id_of(&song))
        .unwrap_or(0) as i32;
    if let Some(be) = level.block_entity_mut(pos) {
        be.data.insert(SONG_TICKS.into(), Tag::Long(0));
    }
    level.level_event(1010, pos, id);
}

// Stops a playing song, like vanilla JukeboxSongPlayer stop.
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
    }
}

/// One tick of a jukebox, the song runs out and allays hear it, like JukeboxSongPlayer tick.
pub fn tick_jukebox(level: &mut dyn Level, pos: Pos) {
    let Some(ticks) = level
        .block_entity(pos)
        .and_then(|b| b.data.get(SONG_TICKS))
        .and_then(Tag::as_i64)
    else {
        return;
    };
    let length = record_of(level, pos)
        .and_then(|d| song_of(&d))
        .map_or(0, |s| song_ticks(&s));
    if ticks >= length + 20 {
        stop_song(level, pos);
        return;
    }
    if ticks % 20 == 0 {
        let state = level.block(pos);
        level.game_event(
            magnetite_entity::gameevent::Emission::at_block(
                magnetite_entity::gameevent::GameEvent::JukeboxPlay,
                pos,
            )
            .with_state(Some(state)),
        );
        let at = [
            pos[0] as f64 + 0.5,
            pos[1] as f64 + 1.2000000476837158,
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
    if let Some(be) = level.block_entity_mut(pos) {
        be.data.insert(SONG_TICKS.into(), Tag::Long(ticks + 1));
    }
}

fn pop_record(level: &mut dyn Level, pos: Pos) {
    let rec = level
        .block_entity_mut(pos)
        .and_then(|b| b.data.shift_remove("RecordItem"));
    if let Some(Tag::Compound(c)) = rec
        && let Some(item) = magnetite_entity::item_from_nbt(&c)
    {
        let x = pos[0] as f64 + 0.5 + (level.next_float() * 0.7 - 0.35) as f64;
        let y = pos[1] as f64 + 1.01;
        let z = pos[2] as f64 + 0.5 + (level.next_float() * 0.7 - 0.35) as f64;
        level.spawn_item([x, y, z], item);
    }
}

/// Beehives and bee nests give honey comb and bottles.
pub struct Beehive;

impl Behaviour for Beehive {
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
            play(level, pos, "minecraft:block.beehive.shear", 1.0, 1.0);
            crate::game_event(level, crate::GameEvent::Shear, pos, Some(ctx.player), None);
            crate::registry::pop_resource(level, pos, stack("minecraft:honeycomb", 3));
            crate::items::hurt_held(level, ctx, 1);
        } else if name == "minecraft:glass_bottle" {
            play(level, pos, "minecraft:item.bottle.fill", 1.0, 1.0);
            crate::game_event(
                level,
                crate::GameEvent::FluidPickup,
                pos,
                Some(ctx.player),
                None,
            );
            let honey = stack("minecraft:honey_bottle", 1);
            if !ctx.creative {
                ctx.item.count -= 1;
                if ctx.item.count <= 0 {
                    ctx.item = honey;
                } else {
                    ctx.actions.push(UseAction::Give(honey));
                }
            }
        } else {
            return UseResult::TryEmptyHand;
        }
        crate::update::set_block(level, pos, reset, crate::level::flags::ALL);
        level.release_bees(pos, Some(ctx.player));
        UseResult::Success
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
        crate::container_loot::unpack(level, pos, 0.0);
        let items = Container::items(level, pos);
        drop_items(level, pos, items);
    }
}
