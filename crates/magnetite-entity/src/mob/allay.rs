// Allays fetch the item they hold, dance to jukebox music and duplicate with an amethyst shard.

use super::equip::MAINHAND;
use super::nav;
use crate::birth::SpawnReason;
use crate::entity::{DamageSource, Effect, Entity, Level, NearPlayer, TArg};
use crate::entity_events::{Who, reason, target_who};
use crate::item_info;
use crate::math::{Vec3, mth};
use crate::mob::brain::center;
use magnetite_data::entity_data::allay;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::Packet;
use magnetite_protocol::types::{ItemStack, MetaValue};
use uuid::Uuid;

/// Ticks before an allay may duplicate again.
const DUPLICATION_COOLDOWN: i64 = 6000;
/// Ticks an allay keeps a note block it heard as its delivery point.
const NOTE_COOLDOWN: i32 = 600;
/// Range a jukebox is heard from.
const JUKEBOX_RANGE: f64 = 10.0;
/// Farthest a liked note block may be.
const NOTE_REACH: f64 = 1024.0;
/// Farthest a liked player may be.
const PLAYER_REACH: f64 = 64.0;
/// Distance at which it flies after its player.
const STRAY: f64 = 16.0;
/// Distance it stops at before its player.
const CLOSE: f64 = 4.0;
/// Ticks without a pickup after a throw.
const PICKUP_REST: i32 = 60;
/// What an allay remembers when its chunk unloads.
const MEMORIES: [&str; 4] = [
    "liked_player",
    "liked_noteblock_position",
    "liked_noteblock_cooldown_ticks",
    "item_pickup_cooldown_ticks",
];
const FETCH_SPEED: f64 = 1.75;
const DELIVER_SPEED: f64 = 2.25;
/// Pitches of the sound of a throw.
const PITCHES: [f32; 16] = [
    0.5625, 0.625, 0.75, 0.9375, 1.0, 1.0, 1.125, 1.25, 1.5, 1.875, 2.0, 2.25, 2.5, 3.0, 3.75, 4.0,
];

/// Dancing, duplication and note block memory of an allay.
#[derive(Debug, Clone, Default)]
pub struct AllayState {
    /// The dance flag clients animate.
    pub dancing: bool,
    /// Jukebox the allay dances to.
    pub jukebox: Option<[i32; 3]>,
    /// Ticks until the allay may duplicate.
    pub duplication_cooldown: i64,
    /// Note block the allay brings items to.
    pub note_block: Option<[i32; 3]>,
    /// Ticks the note block stays liked.
    pub note_cooldown: i32,
    /// The player it brings items to.
    pub(super) liked: Option<Uuid>,
    /// Ticks until it picks items up again.
    pub(super) pickup_rest: i32,
    // The item it wants.
    wish: Option<i32>,
    // It flies after its player.
    follows: bool,
}

fn block_of(p: Vec3) -> [i32; 3] {
    [p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32]
}

fn block_dist_sqr(a: [i32; 3], b: [i32; 3]) -> f64 {
    (0..3).map(|i| ((a[i] - b[i]) as f64).powi(2)).sum()
}

impl<P> Entity<P> {
    fn allay(&mut self) -> &mut AllayState {
        self.m().x.allay.get_or_insert_with(Box::default)
    }

    fn allay_state(&self) -> Option<&AllayState> {
        self.mob().and_then(|m| m.x.allay.as_deref())
    }

    /// True while the allay dances.
    pub fn allay_dancing(&self) -> bool {
        self.allay_state().is_some_and(|a| a.dancing)
    }

    fn set_dancing(&mut self, on: bool) {
        // A panicking allay does not start dancing.
        if on && self.m().hurt_time > 0 {
            return;
        }
        self.allay().dancing = on;
        self.meta
            .set(allay::DATA_DANCING.index, MetaValue::Boolean(on));
    }

    fn set_duplication_cooldown(&mut self, ticks: i64) {
        self.allay().duplication_cooldown = ticks;
        self.meta.set(
            allay::DATA_CAN_DUPLICATE.index,
            MetaValue::Boolean(ticks == 0),
        );
    }

    /// A jukebox nearby started or stopped playing.
    pub fn allay_jukebox(&mut self, jukebox: [i32; 3], playing: bool) {
        if playing {
            if !self.allay_dancing() {
                self.allay().jukebox = Some(jukebox);
                self.set_dancing(true);
            }
        } else {
            let cur = self.allay_state().and_then(|a| a.jukebox);
            if cur.is_none() || cur == Some(jukebox) {
                self.allay().jukebox = None;
                self.set_dancing(false);
            }
        }
    }

    /// True when the allay listens to a note block at a position.
    pub fn allay_listens(&self, note: [i32; 3]) -> bool {
        if self.mob().is_none_or(|m| m.x.no_ai) {
            return false;
        }
        match self.allay_state().and_then(|a| a.note_block) {
            None => true,
            Some(liked) => {
                block_dist_sqr(liked, block_of(self.pos)) < NOTE_REACH * NOTE_REACH && liked == note
            }
        }
    }

    /// The allay heard a note block.
    pub fn allay_hears_note(&mut self, note: [i32; 3]) {
        let a = self.allay();
        match a.note_block {
            None => {
                a.note_block = Some(note);
                a.note_cooldown = NOTE_COOLDOWN;
            }
            Some(liked) if liked == note => a.note_cooldown = NOTE_COOLDOWN,
            Some(_) => {}
        }
    }

    /// A player gives a dancing allay an amethyst shard.
    pub fn allay_duplicate(&mut self, item: &ItemStack, fx: &mut Vec<Effect>) -> bool {
        let can = self
            .allay_state()
            .is_none_or(|a| a.duplication_cooldown == 0);
        let shard = !item.is_empty()
            && magnetite_data::network::tags()
                .get("minecraft:item")
                .and_then(|t| t.get("minecraft:duplicates_allays"))
                .is_some_and(|ids| ids.contains(&item.item));
        if !self.allay_dancing() || !shard || !can {
            return false;
        }
        if let Some(twin) = self.duplicate_allay() {
            fx.push(Effect::Spawn(Box::new(twin)));
        }
        self.broadcast_event(18, fx);
        self.play_sound("minecraft:block.amethyst_block.chime", 2.0, 1.0, fx);
        true
    }

    /// A twin of the allay for the world. None for other mobs.
    pub fn duplicate_allay(&mut self) -> Option<Entity<std::convert::Infallible>> {
        if self.kind.name != "minecraft:allay" {
            return None;
        }
        let mut twin = super::new_mob(0, self.kind, self.pos, crate::entity::entity_rng())?;
        twin.yaw = self.yaw;
        twin.pitch = self.pitch;
        twin.m().x.persistent = true;
        twin.birth.reason = SpawnReason::Duplication;
        twin.set_duplication_cooldown(DUPLICATION_COOLDOWN);
        self.set_duplication_cooldown(DUPLICATION_COOLDOWN);
        Some(twin)
    }

    /// An allay takes the item a player gives it.
    pub fn allay_accept(
        &mut self,
        (player, uuid): (i32, Uuid),
        item: &ItemStack,
        fx: &mut Vec<Effect>,
    ) -> bool {
        if !self.equipment(MAINHAND).is_empty() {
            return false;
        }
        let mut one = item.clone();
        one.count = 1;
        self.set_equipment(MAINHAND, one);
        self.like_player(Some(uuid));
        self.m().x.owner = Some(player);
        self.play_sound("minecraft:entity.allay.item_given", 2.0, 1.0, fx);
        true
    }

    /// Healing, dance end and cooldowns of an allay.
    pub(crate) fn tick_allay(&mut self, level: &impl Level) {
        if self.age.is_multiple_of(10) {
            self.heal_naturally(1.0, crate::entity_events::regain::REGEN);
        }
        let Some(a) = self.allay_state().cloned() else {
            return;
        };
        if a.dancing && self.age.is_multiple_of(20) {
            let gone = match a.jukebox {
                None => true,
                Some(j) => {
                    center(j).distance_sqr(self.pos) >= JUKEBOX_RANGE * JUKEBOX_RANGE
                        || magnetite_data::blocks::block_of_state(level.block(j[0], j[1], j[2]))
                            .is_none_or(|b| b.name != "minecraft:jukebox")
                }
            };
            if gone {
                self.set_dancing(false);
                self.allay().jukebox = None;
            }
        }
        if a.dancing && self.m().hurt_time > 0 {
            self.set_dancing(false);
        }
        if a.duplication_cooldown > 0 {
            self.set_duplication_cooldown(a.duplication_cooldown - 1);
        }
        if a.note_cooldown > 0 {
            self.allay().note_cooldown = a.note_cooldown - 1;
        }
        if a.pickup_rest > 0 {
            self.allay().pickup_rest = a.pickup_rest - 1;
        }
    }

    // The player it likes when that player is close enough.
    fn liked_nearby(&mut self, level: &impl Level) -> Option<NearPlayer> {
        let uuid = self.allay_state()?.liked?;
        let known = self.m().x.owner;
        let mut id = known.filter(|o| level.uuid_of(*o) == Some(uuid));
        if id.is_none() && self.age.is_multiple_of(10) {
            id = level.find_uuid(self.pos, uuid);
        }
        self.m().x.owner = id;
        let found = level.player(id?).filter(|p| !level.spectator(p.id))?;
        (found.pos.distance_sqr(self.pos) < PLAYER_REACH * PLAYER_REACH).then_some(found)
    }

    // Where items go.
    fn allay_deposit(&mut self, level: &impl Level) -> Option<Vec3> {
        let liked = self.liked_nearby(level);
        if let Some(note) = self.allay_state().and_then(|a| a.note_block) {
            let fresh = self.allay_state().is_some_and(|a| a.note_cooldown > 0);
            let is_note =
                magnetite_data::blocks::block_of_state(level.block(note[0], note[1], note[2]))
                    .is_some_and(|b| b.name == "minecraft:note_block");
            let near = block_dist_sqr(note, block_of(self.pos)) < NOTE_REACH * NOTE_REACH;
            if fresh && is_note && near {
                return Some(center([note[0], note[1] + 1, note[2]]));
            }
            self.allay().note_block = None;
        }
        liked.map(|p| p.pos + Vec3::new(0.0, p.eye_height, 0.0))
    }

    /// How many items of a stack the allay would take.
    pub(super) fn allay_room(&self, stack: &ItemStack) -> i32 {
        let held = self.equipment(MAINHAND);
        let rests = self.allay_state().is_some_and(|a| a.pickup_rest > 0);
        let potion = |s: &ItemStack| item_info::patched(s, "potion_contents").cloned();
        if held.is_empty() || rests || held.item != stack.item || potion(&held) != potion(stack) {
            return 0;
        }
        let max = item_info::max_stack(stack);
        let room = match self.carried_items().and_then(|v| v.into_iter().next()) {
            Some(s) if s.is_empty() => max,
            Some(s) if s.item == stack.item && s.components == stack.components => max - s.count,
            _ => 0,
        };
        mth::clamp(room, 0, stack.count)
    }

    // The item plugins let it fly to.
    fn allay_may_fetch(&self, id: i32, level: &impl Level) -> Option<i32> {
        let item = level.seen_item(id)?;
        if self.allay_state().is_some_and(|a| a.pickup_rest > 0) {
            return Some(id);
        }
        let item = Who {
            id,
            kind: "minecraft:item",
            pos: item.pos.to_array(),
        };
        target_who(Who::of(self), Some(item), reason::CLOSEST_ENTITY)?
            .filter(|&to| level.seen_item(to).is_some())
    }

    // The nearest item in sight it wants.
    fn allay_wish(&self, level: &impl Level) -> Option<i32> {
        let held = self.equipment(MAINHAND);
        if held.is_empty() || !level.mob_griefing() {
            return None;
        }
        let mut items = Vec::new();
        level.items_near(&self.bbox().inflate(32.0, 16.0, 32.0), &mut items);
        items.retain(|i| i.2 == held.item && i.1.distance_sqr(self.pos) < 1024.0);
        items.sort_by(|a, b| {
            let far = |p: &Vec3| p.distance_sqr(self.pos);
            far(&a.1).total_cmp(&far(&b.1))
        });
        let eyes = self.pos + Vec3::new(0.0, self.eye_height(), 0.0);
        let wanted = |id: i32| {
            level
                .seen_item(id)
                .is_some_and(|i| self.allay_room(&i.stack) > 0)
        };
        let mut near = items.into_iter().filter(|i| wanted(i.0));
        near.find(|i| self.clip(level, eyes, i.1).is_none())
            .map(|i| i.0)
    }

    /// One tick of allay behaviour.
    pub(crate) fn allay_ai(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        if self.age.is_multiple_of(20) {
            let wish = self.allay_wish(level);
            self.allay().wish = wish.and_then(|id| self.allay_may_fetch(id, level));
        }
        let deposit = self.allay_deposit(level);
        let eyes = self.pos + Vec3::new(0.0, self.eye_height(), 0.0);
        let full = self
            .carried_items()
            .is_some_and(|v| v.iter().any(|s| !s.is_empty()));
        if full
            && let Some(to) = deposit
            && to.distance_sqr(eyes) < 9.0
        {
            self.allay_throw(to, level, fx);
        }
        let wish = self.allay().wish.and_then(|id| level.seen_item(id));
        let rests = self.allay().pickup_rest > 0;
        let wish = wish.filter(|_| !self.equipment(MAINHAND).is_empty());
        let inside = |at: Vec3| level.within_border(mth::floor(at.x), mth::floor(at.z));
        if let Some(i) = wish.as_ref().filter(|i| !rests && inside(i.pos)) {
            self.m().look.set_look_at(i.pos);
            nav::keep_to(self, level, i.pos, None, FETCH_SPEED);
            return;
        }
        if let Some(to) = deposit {
            let far = to.distance_sqr(self.pos);
            let strays = wish.is_none() && far >= STRAY * STRAY;
            let follows = self.allay().follows && far > CLOSE * CLOSE;
            let brings = full && far > 9.0;
            self.allay().follows = strays || follows;
            if brings || strays || follows {
                self.m().look.set_look_at(to);
                nav::keep_to(self, level, to, None, DELIVER_SPEED);
            }
        }
    }

    // Throws one carried item at a place.
    fn allay_throw(&mut self, to: Vec3, level: &impl Level, fx: &mut Vec<Effect>) {
        let Some(mut stack) = self.carried_items().and_then(|v| v.into_iter().next()) else {
            return;
        };
        let mut one = stack.clone();
        one.count = 1;
        stack.count -= 1;
        if stack.count <= 0 {
            stack = ItemStack::empty();
        }
        self.set_carried_item(0, stack);
        self.allay().pickup_rest = PICKUP_REST;
        let way = (to + Vec3::new(0.0, 1.0, 0.0) - self.pos).normalize();
        let speed = way.multiply(
            0.20000000298023224,
            0.30000001192092896,
            0.20000000298023224,
        );
        self.toss(one.clone(), 0.2, speed, fx);
        let below = block_of(to - Vec3::new(0.0, 1.0, 0.0));
        if let Some(p) = self.liked_nearby(level) {
            let state = level.block(below[0], below[1], below[2]);
            fx.push(Effect::Trigger {
                player: p.id,
                trigger: "minecraft:allay_drop_item_on_block",
                args: vec![("location", TArg::Tool(below, state, one))],
            });
        }
        if level.game_time() % 7 == 0 && self.rng.next_double() < 0.9 {
            let pitch = PITCHES[self.rng.next_int(PITCHES.len() as i32) as usize];
            self.play_sound("minecraft:entity.allay.item_thrown", 1.0, pitch, fx);
        }
    }

    // Throws a stack from its hands.
    fn toss(&mut self, stack: ItemStack, below_eyes: f64, speed: Vec3, fx: &mut Vec<Effect>) {
        let at = self.pos + Vec3::new(0.0, self.eye_height() - below_eyes, 0.0);
        let rng = crate::entity::entity_rng();
        let mut it = crate::item::new_item(0, at, stack, Some(speed), 10, rng);
        if let Some(d) = it.item_mut() {
            d.thrower = Some(self.uuid);
        }
        self.drop_by(it, fx);
    }

    /// An allay leaves everything it has behind.
    pub(super) fn allay_loot(&self, out: &mut Vec<ItemStack>, worn: &mut Vec<usize>) {
        if self.kind.name != "minecraft:allay" {
            return;
        }
        let carried = self.carried_items().unwrap_or_default();
        out.extend(carried.into_iter().filter(|s| !s.is_empty()));
        let held = self.equipment(MAINHAND);
        let vanishes = crate::enchant_fx::has_component(&held, "prevent_equipment_drop");
        if !held.is_empty() && !vanishes && !worn.contains(&MAINHAND) {
            out.push(held);
            worn.push(MAINHAND);
        }
    }

    /// The player an allay likes does not hurt it.
    pub(super) fn allay_spares(&self, src: &DamageSource) -> bool {
        let liked = self.allay_state().is_some_and(|a| a.liked.is_some());
        liked && src.attacker.is_some() && src.attacker == self.mob().and_then(|m| m.x.owner)
    }

    /// Hands back what the allay holds and drops the rest.
    pub fn allay_return(&mut self, fx: &mut Vec<Effect>) -> Option<ItemStack> {
        let held = self.equipment(MAINHAND);
        if self.kind.name != "minecraft:allay" || held.is_empty() {
            return None;
        }
        self.set_equipment(MAINHAND, ItemStack::empty());
        self.play_sound("minecraft:entity.allay.item_taken", 2.0, 1.0, fx);
        let swing = item_info::swing_packet(self.id, 0, &held, false);
        fx.push(Effect::Tracking {
            id: self.id,
            packet: std::sync::Arc::new(swing.to_bytes()),
        });
        for stack in self.carried_items().unwrap_or_default() {
            if !stack.is_empty() {
                self.toss(stack, 0.30000001192092896, Vec3::ZERO, fx);
            }
        }
        self.set_carried_item(0, ItemStack::empty());
        self.like_player(None);
        Some(held)
    }

    /// The player the allay brings items to.
    pub fn liked_player(&self) -> Option<Uuid> {
        self.allay_state()?.liked
    }

    /// Sets the player the allay brings items to.
    pub fn like_player(&mut self, player: Option<Uuid>) {
        self.m().x.owner = None;
        self.allay().liked = player;
    }

    /// Saves the allay fields.
    pub(crate) fn save_allay(&self, tag: &mut Compound) {
        let a = self.allay_state().cloned().unwrap_or_default();
        tag.insert(
            "DuplicationCooldown".into(),
            Tag::Long(a.duplication_cooldown),
        );
        self.save_memories(&MEMORIES, tag);
    }

    /// Loads the allay fields and their synched data.
    pub(crate) fn load_allay(&mut self, tag: &Compound) {
        let cd = tag
            .get("DuplicationCooldown")
            .and_then(Tag::as_i64)
            .unwrap_or(0);
        self.set_duplication_cooldown(cd.max(0));
        self.load_memories(&MEMORIES, tag);
    }
}

#[cfg(test)]
#[path = "allay_tests.rs"]
mod tests;
