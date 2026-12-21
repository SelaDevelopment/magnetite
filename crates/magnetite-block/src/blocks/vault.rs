// Vaults that show and give trial loot.

use super::attached::default_entity;
use super::trial::{detect, num, uuid_list, uuid_tag};
use super::util::with_dir;
use crate::behaviour::{Behaviour, PlaceContext, UseContext, UseResult};
use crate::level::{Dir, Level, Pos, center, flags};
use crate::state;
use magnetite_entity::loot::{LootExtra, roll_loot_with};
use magnetite_entity::{LootContext, Rng, item_from_nbt, item_to_nbt};
use magnetite_inventory::stack::{make, same_stack};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::ItemStack;
use magnetite_world::BlockEntity;
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

/// Ticks between two looks at the players and between two items.
const PAUSE: i64 = 20;
/// Ticks a key takes to turn.
const UNLOCK_TICKS: i64 = 14;
/// Ticks between two sounds of a refused key.
const REFUSE_TICKS: i64 = 15;
/// Players a vault remembers at most.
const MAX_REWARDED: usize = 128;
/// How far a vault sees when its config says nothing.
const NEAR: f64 = 4.0;
/// How far a player may go before the vault closes when its config says nothing.
const FAR: f64 = 4.5;

const INACTIVE: &str = "inactive";
const ACTIVE: &str = "active";
const UNLOCKING: &str = "unlocking";
const EJECTING: &str = "ejecting";

// Rolls a table for nobody or for a player with a key.
fn roll(
    level: &mut dyn Level,
    pos: Pos,
    table: &str,
    by: Option<(i32, &ItemStack)>,
) -> Vec<ItemStack> {
    let who = by.and_then(|(player, _)| level.loot_party(player));
    let ctx = LootContext {
        this: who.as_ref().map(|w| &w.entity),
        origin: Some(center(pos)),
        tool: by.map(|b| b.1),
        ..Default::default()
    };
    let extra = LootExtra {
        luck: who.as_ref().map_or(0.0, |w| w.luck),
        ..Default::default()
    };
    let seed = level.next_int(i32::MAX) as u64;
    roll_loot_with(table, &ctx, &extra, &mut Rng::new(seed))
}

/// Vaults give loot once per player for a trial key.
pub struct Vault;

// The settings and the memory of one vault.
struct Data {
    near: f64,
    far: f64,
    key: ItemStack,
    table: String,
    shown_table: String,
    rewarded: Vec<u128>,
    resumes: i64,
    eject: Vec<ItemStack>,
    total: i32,
    display: ItemStack,
    connected: Vec<u128>,
}

fn part<'a>(be: &'a BlockEntity, key: &str) -> Option<&'a Compound> {
    be.data.get(key).and_then(Tag::as_compound)
}

fn resumes_at(be: &BlockEntity) -> i64 {
    part(be, "server_data")
        .and_then(|c| c.get("state_updating_resumes_at"))
        .and_then(Tag::as_i64)
        .unwrap_or(0)
}

fn item(tag: Option<&Tag>) -> Option<ItemStack> {
    tag.and_then(Tag::as_compound).and_then(item_from_nbt)
}

fn sound(level: &mut dyn Level, pos: Pos, name: &str, pitch: f32) {
    let name = format!("minecraft:block.vault.{name}");
    level.sound(center(pos), &name, 1.0, pitch);
}

impl Data {
    fn load(be: &BlockEntity) -> Data {
        let config = part(be, "config");
        let server = part(be, "server_data");
        let shared = part(be, "shared_data");
        let text = |key: &str| config.and_then(|c| c.get(key)).and_then(Tag::as_str);
        let range = |key: &str| num(config.and_then(|c| c.get(key)));
        let table = text("loot_table").unwrap_or("minecraft:chests/trial_chambers/reward");
        let eject = match server.and_then(|c| c.get("items_to_eject")) {
            Some(Tag::List(list)) => list.iter().filter_map(|t| item(Some(t))).collect(),
            _ => Vec::new(),
        };
        Data {
            near: range("activation_range").unwrap_or(NEAR),
            far: range("deactivation_range").unwrap_or(FAR),
            key: match config.and_then(|c| c.get("key_item")) {
                Some(key) => item(Some(key)).unwrap_or_else(ItemStack::empty),
                None => make("minecraft:trial_key", 1),
            },
            table: table.to_owned(),
            shown_table: text("override_loot_table_to_display")
                .unwrap_or(table)
                .to_owned(),
            rewarded: uuid_list(server.and_then(|c| c.get("rewarded_players"))),
            resumes: resumes_at(be),
            eject,
            total: num(server.and_then(|c| c.get("total_ejections_needed"))).unwrap_or(0.0) as i32,
            display: item(shared.and_then(|c| c.get("display_item")))
                .unwrap_or_else(ItemStack::empty),
            connected: uuid_list(shared.and_then(|c| c.get("connected_players"))),
        }
    }

    // Writes what the clients do not see.
    fn save_server(&self, be: &mut BlockEntity) {
        let mut c = part(be, "server_data").cloned().unwrap_or_default();
        let list = |uuids: &[u128]| Tag::List(uuids.iter().copied().map(uuid_tag).collect());
        c.insert("rewarded_players".into(), list(&self.rewarded));
        c.insert("state_updating_resumes_at".into(), Tag::Long(self.resumes));
        let eject = self.eject.iter().map(|s| Tag::Compound(item_to_nbt(s)));
        c.insert("items_to_eject".into(), Tag::List(eject.collect()));
        c.insert("total_ejections_needed".into(), Tag::Int(self.total));
        be.data.insert("server_data".into(), Tag::Compound(c));
    }

    // Writes what the clients see.
    fn save_shared(&self, be: &mut BlockEntity) {
        let mut c = part(be, "shared_data").cloned().unwrap_or_default();
        c.shift_remove("display_item");
        if !self.display.is_empty() {
            let shown = Tag::Compound(item_to_nbt(&self.display));
            c.insert("display_item".into(), shown);
        }
        let players = self.connected.iter().copied().map(uuid_tag).collect();
        c.insert("connected_players".into(), Tag::List(players));
        be.data.insert("shared_data".into(), Tag::Compound(c));
    }

    // Looks for players that did not get their loot yet.
    fn connect(&mut self, level: &dyn Level, pos: Pos, range: f64) {
        let mut seen: Vec<u128> = detect(level, pos, range, false, true)
            .into_iter()
            .map(|(_, f)| f.uuid)
            .filter(|u| !self.rewarded.contains(u))
            .collect();
        seen.sort_unstable();
        self.connected.sort_unstable();
        if seen != self.connected {
            self.connected = seen;
        }
    }

    // Shows another item of the loot.
    fn cycle(&mut self, level: &mut dyn Level, pos: Pos) {
        if self.key.is_empty() {
            self.display = ItemStack::empty();
            return;
        }
        let mut loot = roll(level, pos, &self.shown_table, None);
        let next = if loot.is_empty() {
            ItemStack::empty()
        } else {
            let i = level.next_int(loot.len() as i32) as usize;
            loot.swap_remove(i)
        };
        if let Some(next) = crate::asks::vault_item(pos, next) {
            self.display = next;
        }
    }

    // The state after this one.
    fn next(&mut self, level: &mut dyn Level, pos: Pos, now: &str) -> &'static str {
        let time = level.game_time();
        self.resumes = time + PAUSE;
        match now {
            UNLOCKING => return EJECTING,
            EJECTING => {
                if let Some(stack) = self.eject.pop() {
                    self.give(level, pos, stack);
                    self.display = self.eject.last().cloned().unwrap_or_else(ItemStack::empty);
                    return EJECTING;
                }
                self.total = 0;
                self.connect(level, pos, self.far);
            }
            ACTIVE => self.connect(level, pos, self.far),
            _ => self.connect(level, pos, self.near),
        }
        if self.connected.is_empty() {
            INACTIVE
        } else {
            ACTIVE
        }
    }

    // Throws one item out of the top. The sound gets higher with every item.
    fn give(&self, level: &mut dyn Level, pos: Pos, stack: ItemStack) {
        let left = self.eject.len() as f32 + 1.0;
        let progress = if self.total <= 1 {
            1.0
        } else {
            1.0 - (left - 1.0) / (self.total as f32 - 1.0)
        };
        let [x, y, z] = pos.map(f64::from);
        let at = [x + 0.5, y + 1.2, z + 0.5];
        crate::redstone::spawn_item_at(level, stack, 2, Dir::Up, at);
        level.level_event(3017, pos, 0);
        sound(level, pos, "eject_item", 0.8 + 0.4 * progress);
    }

    // Changes the state of the block. False when a plugin keeps the old one.
    fn change(&mut self, level: &mut dyn Level, pos: Pos, next: &str, by: Option<i32>) -> bool {
        let block = level.block(pos);
        let old = state::prop(block, "vault_state").unwrap_or(INACTIVE);
        if crate::asks::vault_state(pos, by, old, next) {
            return false;
        }
        let to = state::with(block, "vault_state", next);
        crate::update::set_block(level, pos, to, flags::ALL);
        if old == EJECTING {
            sound(level, pos, "close_shutter", 1.0);
        }
        let ominous = i32::from(state::flag(block, "ominous"));
        match next {
            ACTIVE => {
                if self.display.is_empty() {
                    self.cycle(level, pos);
                }
                level.level_event(3015, pos, ominous);
            }
            UNLOCKING => sound(level, pos, "insert_item", 1.0),
            EJECTING => sound(level, pos, "open_shutter", 1.0),
            _ => {
                self.display = ItemStack::empty();
                level.level_event(3016, pos, ominous);
            }
        }
        true
    }
}

// Saves a vault. Clients only hear of it when what they see changed.
fn save(level: &mut dyn Level, pos: Pos, data: &Data, told: bool) {
    let be = if told {
        level.block_entity_mut(pos)
    } else {
        level.block_entity_quiet(pos)
    };
    if let Some(be) = be {
        data.save_server(be);
        if told {
            data.save_shared(be);
        }
    }
}

/// One tick of a vault.
pub fn tick_vault(level: &mut dyn Level, pos: Pos) {
    let now = state::prop(level.block(pos), "vault_state").unwrap_or(INACTIVE);
    let time = level.game_time();
    let Some(be) = level.block_entity(pos) else {
        return;
    };
    let cycle = time % PAUSE == 0 && now == ACTIVE;
    let update = time >= resumes_at(be);
    if !cycle && !update {
        return;
    }
    let mut data = Data::load(be);
    let shown = (data.display.clone(), data.connected.clone());
    if cycle {
        data.cycle(level, pos);
    }
    if update {
        let next = data.next(level, pos, now);
        if next != now {
            data.change(level, pos, next, None);
        }
    }
    let told = shown != (data.display.clone(), data.connected.clone());
    save(level, pos, &data, told);
}

// The sound of a key that does not work.
fn refuse(level: &mut dyn Level, pos: Pos, name: &str) {
    let time = level.game_time();
    let fresh = {
        let mut all = refusals();
        all.retain(|_, at| (0..REFUSE_TICKS).contains(&(time - *at)));
        let at = (level.dimension().to_owned(), pos);
        let fresh = !all.contains_key(&at);
        if fresh {
            all.insert(at, time);
        }
        fresh
    };
    if fresh {
        sound(level, pos, name, 1.0);
    }
}

// Game time of the last refused key of every vault that still keeps quiet.
type Refusals = HashMap<(String, Pos), i64>;

fn refusals() -> MutexGuard<'static, Refusals> {
    static R: OnceLock<Mutex<Refusals>> = OnceLock::new();
    R.get_or_init(Default::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

fn insert_key(level: &mut dyn Level, pos: Pos, ctx: &mut UseContext) {
    let Some(mut data) = level.block_entity(pos).map(Data::load) else {
        return;
    };
    if data.key.is_empty() {
        return;
    }
    if !same_stack(&ctx.item, &data.key) || ctx.item.count < data.key.count {
        refuse(level, pos, "insert_item_fail");
        return;
    }
    let player = ctx.player;
    let uuid = level
        .player_facts(player)
        .map_or(player as u128, |f| f.uuid);
    if data.rewarded.contains(&uuid) {
        refuse(level, pos, "reject_rewarded_player");
        return;
    }
    let loot = roll(level, pos, &data.table, Some((player, &ctx.item)));
    let Some(loot) = crate::asks::dispense_loot(pos, Some(player), &data.table, loot) else {
        return;
    };
    if loot.is_empty() {
        return;
    }
    data.total = loot.len() as i32;
    data.display = loot.last().cloned().unwrap_or_else(ItemStack::empty);
    data.eject = loot;
    data.resumes = level.game_time() + UNLOCK_TICKS;
    if !data.change(level, pos, UNLOCKING, Some(player)) {
        return;
    }
    if !ctx.creative {
        ctx.item.count -= data.key.count;
    }
    data.rewarded.push(uuid);
    if data.rewarded.len() > MAX_REWARDED {
        data.rewarded.remove(0);
    }
    data.connect(level, pos, data.far);
    save(level, pos, &data, true);
}

impl Behaviour for Vault {
    fn placement_state(&self, _l: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let facing = ctx.horizontal_facing().opposite();
        Some(with_dir(default, "facing", facing))
    }

    fn use_item_on(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        if ctx.item.is_empty() || state::prop(state, "vault_state") != Some(ACTIVE) {
            return UseResult::TryEmptyHand;
        }
        insert_key(level, pos, ctx);
        UseResult::Success
    }

    fn new_block_entity(&self, state: u32) -> Option<BlockEntity> {
        default_entity(state)
    }
}
