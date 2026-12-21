// Armor stand equipment and the vanilla slot rules for putting items on and taking them off.

use crate::Gone;
use crate::attributes::Attributes;
use crate::enchant_fx::has_component;
use crate::entity::{DamageSource, Effect, Entity, Level};
use crate::ext::{Ext, make};
use crate::gameevent::GameEvent;
use crate::math::{Rng, Vec3};
use crate::passing::{DeathCry, Passing};
use crate::wear::{event_of, same_item};
use magnetite_data::blocks;
use magnetite_data::entity_data::{armor_stand, entity as base};
use magnetite_nbt::Tag;
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::SetEquipment;
use magnetite_protocol::types::{ComponentValue, ItemStack, MetaValue, TypedComponent};
use std::convert::Infallible;

const BREAK: &str = "minecraft:entity.armor_stand.break";

const FLAGS: u8 = 15;
const SMALL: i8 = 1;
const ARMS: i8 = 4;
const MARKER: i8 = 16;

/// Main hand slot ordinal.
pub const MAIN_HAND: usize = 0;
/// Off hand slot ordinal.
pub const OFF_HAND: usize = 1;
const FEET: usize = 2;
const LEGS: usize = 3;
const CHEST: usize = 4;
const HEAD: usize = 5;
// Filter bit of each slot in the disabled slots mask.
const FILTER: [i32; 6] = [0, 5, 1, 2, 3, 4];

/// Equipment and locks of an armor stand.
#[derive(Debug, Clone)]
pub struct StandData {
    /// Items by slot ordinal.
    pub equipment: [ItemStack; 6],
    /// Locked slots.
    pub disabled: i32,
    /// Tick of the last hit.
    pub last_hit: i32,
    /// Health.
    pub health: f32,
    /// Fire ticks left.
    pub fire: i32,
    /// False while a plugin keeps the stand in place.
    pub moves: bool,
    /// Attributes that differ from the defaults.
    pub attrs: Option<Box<Attributes>>,
    /// Equipment plugins were last told about.
    pub told: Option<Box<[ItemStack; 8]>>,
}

impl StandData {
    /// A stand with nothing on it and full health.
    pub fn new() -> Self {
        Self {
            equipment: Default::default(),
            disabled: 0,
            last_hit: -100,
            health: 20.0,
            fire: 0,
            moves: true,
            attrs: None,
            told: None,
        }
    }
}

impl Default for StandData {
    fn default() -> Self {
        Self::new()
    }
}

/// Result of a right click on a stand.
#[derive(Debug, Clone, PartialEq)]
pub enum StandUse {
    /// Nothing happened.
    Pass,
    /// Refused.
    Fail,
    /// Done.
    Done(ItemStack),
}

/// An armor stand at a position.
pub fn new_stand(id: i32, pos: Vec3, rng: Rng) -> Entity<Infallible> {
    let data = StandData::new();
    let mut e = make(
        "minecraft:armor_stand",
        id,
        pos,
        rng,
        Ext::Stand(Box::new(data)),
    );
    e.no_gravity = true;
    e
}

/// Equipment slot a stand puts an item in.
pub fn slot_for_item(item: &ItemStack) -> usize {
    match crate::item_info::equip_slot(item) {
        Some("head") => HEAD,
        Some("chest") => CHEST,
        Some("legs") => LEGS,
        Some("feet") => FEET,
        Some("offhand") => OFF_HAND,
        _ => MAIN_HAND,
    }
}

impl<P> Entity<P> {
    fn stand_flags(&self) -> i8 {
        match self.meta.get(FLAGS) {
            Some(MetaValue::Byte(b)) => *b,
            _ => 0,
        }
    }

    pub(crate) fn stand(&self) -> Option<&StandData> {
        match self.ext()? {
            Ext::Stand(s) => Some(s),
            _ => None,
        }
    }

    pub(crate) fn stand_mut(&mut self) -> Option<&mut StandData> {
        match self.ext_mut()? {
            Ext::Stand(s) => Some(s),
            _ => None,
        }
    }

    /// Boots of an armor stand.
    pub(crate) fn stand_feet(&self) -> Option<&ItemStack> {
        self.stand().map(|s| &s.equipment[FEET])
    }

    /// Stack in a stand slot by ordinal.
    pub(crate) fn stand_item(&self, slot: usize) -> Option<ItemStack> {
        self.stand()?.equipment.get(slot).cloned()
    }

    /// True when a stand slot is locked or is a hand of a stand without arms.
    pub(crate) fn stand_slot_locked(&self, slot: usize) -> bool {
        self.stand()
            .is_some_and(|s| slot < s.equipment.len() && self.slot_disabled(s, slot))
    }

    /// Equipment of a stand as packet slots.
    pub fn stand_slots(&self, all: bool) -> Vec<(u8, ItemStack)> {
        let Some(s) = self.stand() else {
            return Vec::new();
        };
        s.equipment
            .iter()
            .enumerate()
            .filter(|(_, i)| all || !i.is_empty())
            .map(|(n, i)| (n as u8, i.clone()))
            .collect()
    }

    fn stand_equipment_effect(&self) -> Option<Effect> {
        let slots = self.stand_slots(true);
        (!slots.is_empty()).then(|| Effect::Tracking {
            id: self.id,
            packet: std::sync::Arc::new(
                SetEquipment {
                    entity_id: self.id,
                    slots,
                }
                .to_bytes(),
            ),
        })
    }

    // Slot under a click height.
    fn clicked_slot(&self, s: &StandData, y: f64) -> usize {
        let small = self.stand_flags() & SMALL != 0;
        let has = |i: usize| !s.equipment[i].is_empty();
        let (lo, hi) = if small { (0.8, 1.0) } else { (0.45, 0.8) };
        let chest_lo = 0.9 + if small { 0.3 } else { 0.0 };
        let chest_hi = 0.9 + if small { 1.0 } else { 0.7 };
        if (0.1..0.1 + lo).contains(&y) && has(FEET) {
            FEET
        } else if y >= chest_lo && y < chest_hi && has(CHEST) {
            CHEST
        } else if (0.4..0.4 + hi).contains(&y) && has(LEGS) {
            LEGS
        } else if y >= 1.6 && has(HEAD) {
            HEAD
        } else if !has(MAIN_HAND) && has(OFF_HAND) {
            OFF_HAND
        } else {
            MAIN_HAND
        }
    }

    fn slot_disabled(&self, s: &StandData, slot: usize) -> bool {
        s.disabled & (1 << FILTER[slot]) != 0
            || (slot <= OFF_HAND && self.stand_flags() & ARMS == 0)
    }

    /// Right click on a stand with a held stack. The gate may stop the swap.
    pub fn stand_use(
        &mut self,
        held: &ItemStack,
        creative: bool,
        y: f64,
        gate: &mut dyn FnMut(usize, &ItemStack) -> bool,
        fx: &mut Vec<Effect>,
    ) -> StandUse {
        if self.stand_flags() & MARKER != 0 || self.removed {
            return StandUse::Pass;
        }
        let before = self.stand().map(|s| s.equipment.clone());
        let out = self.with_ext(|e, x| {
            let Ext::Stand(s) = x else {
                return StandUse::Pass;
            };
            // An item whose slot is closed goes in the hand.
            let item_slot = match slot_for_item(held) {
                own if e.slot_disabled(s, own) => MAIN_HAND,
                own => own,
            };
            if held.is_empty() {
                let clicked = e.clicked_slot(s, y);
                let target = if e.slot_disabled(s, clicked) {
                    item_slot
                } else {
                    clicked
                };
                if !s.equipment[target].is_empty() {
                    match swap(s, target, held, creative, gate) {
                        Some(Some(h)) => return StandUse::Done(h),
                        Some(None) => return StandUse::Fail,
                        None => {}
                    }
                }
            } else {
                if e.slot_disabled(s, item_slot) {
                    return StandUse::Fail;
                }
                match swap(s, item_slot, held, creative, gate) {
                    Some(Some(h)) => return StandUse::Done(h),
                    Some(None) => return StandUse::Fail,
                    None => {}
                }
            }
            StandUse::Pass
        });
        let out = out.unwrap_or(StandUse::Pass);
        if matches!(out, StandUse::Done(_)) {
            fx.extend(self.stand_equipment_effect());
            for (slot, old) in before.iter().flatten().enumerate() {
                fx.extend(self.slot_sound(slot, old));
                self.stand_heard(slot, old, fx);
            }
        }
        out
    }

    // Tells listeners that a slot of a stand took another item.
    fn stand_heard(&self, slot: usize, old: &ItemStack, fx: &mut Vec<Effect>) {
        let new = self.equipment(slot);
        if self.age > 0 && !same_item(old, &new) {
            self.game_event(event_of(&new), fx);
        }
    }

    /// Damage to a stand.
    pub(crate) fn hurt_stand(&mut self, src: &DamageSource, fx: &mut Vec<Effect>) -> bool {
        let invisible = matches!(self.meta.get(0), Some(MetaValue::Byte(b)) if *b & 0x20 != 0);
        if self.removed || Self::spared(src) {
            return false;
        }
        if src.is("minecraft:bypasses_invulnerability") {
            self.kill_stand(src, fx);
            return false;
        }
        if invisible || self.stand_ignores(src) {
            return false;
        }
        if src.is("minecraft:is_explosion") {
            self.break_stand(false, src, fx);
            return false;
        }
        let Some((fire, health, last_hit)) = self.stand().map(|s| (s.fire, s.health, s.last_hit))
        else {
            return false;
        };
        if src.is("minecraft:ignites_armor_stands") {
            if fire > 0 {
                self.stand_damage(health - 0.15, src, fx);
            } else {
                self.stand_ignite(100);
            }
            return false;
        }
        if src.is("minecraft:burns_armor_stands") && health > 0.5 {
            self.stand_damage(health - 4.0, src, fx);
            return false;
        }
        let always = src.is("minecraft:always_kills_armor_stands");
        if !src.is("minecraft:can_break_armor_stand") && !always || src.note.bound {
            return false;
        }
        if src.creative {
            self.play_sound(BREAK, 1.0, 1.0, fx);
            self.show_planks(fx);
            self.kill_stand(src, fx);
            return true;
        }
        let time = self.thing().map_or(0, |t| t.age);
        if time - last_hit > 5 && !always {
            self.broadcast_event(32, fx);
            self.game_event(GameEvent::EntityDamage, fx);
            if let Some(s) = self.stand_mut() {
                s.last_hit = time;
            }
        } else {
            self.show_planks(fx);
            self.break_stand(true, src, fx);
        }
        true
    }

    // Bits of wood fly off a broken stand.
    fn show_planks(&self, fx: &mut Vec<Effect>) {
        if let Some(planks) = blocks::by_name("minecraft:oak_planks") {
            self.fly_bits(planks.default_state, fx);
        }
    }

    /// True when a hit passes a stand by. An invulnerable one only breaks for creative players.
    pub(crate) fn stand_ignores(&self, src: &DamageSource) -> bool {
        let spared = self.marked_invulnerable() && !src.creative;
        !src.is("minecraft:bypasses_invulnerability")
            && (spared || self.stand_flags() & MARKER != 0)
    }

    // Leaves a hurt stand with some health or breaks it.
    fn stand_damage(&mut self, left: f32, src: &DamageSource, fx: &mut Vec<Effect>) {
        if left <= 0.5 {
            self.break_stand(false, src, fx);
            return;
        }
        self.set_stand_health(left);
        self.game_event(GameEvent::EntityDamage, fx);
    }

    /// Sets a stand on fire for some ticks. False for other entities.
    pub fn stand_ignite(&mut self, ticks: i32) -> bool {
        let Some(s) = self.stand_mut() else {
            return false;
        };
        s.fire = s.fire.max(ticks);
        let burning = s.fire > 0;
        self.set_shared_flag(0, burning);
        true
    }

    /// Fire ticks left of a stand.
    pub fn stand_fire(&self) -> Option<i32> {
        self.stand().map(|s| s.fire)
    }

    /// Sets the fire ticks of a stand. False for other entities.
    pub fn set_stand_fire(&mut self, ticks: i32) -> bool {
        let Some(Ext::Stand(s)) = self.ext_mut() else {
            return false;
        };
        s.fire = ticks;
        self.set_shared_flag(0, ticks > 0);
        true
    }

    /// Health of a stand.
    pub fn stand_health(&self) -> Option<f32> {
        self.stand().map(|s| s.health)
    }

    /// The most health a stand can have.
    pub fn stand_max_health(&self) -> Option<f32> {
        self.stand()?;
        self.mob_attribute("max_health").map(|(_, v)| v as f32)
    }

    // Sets the health of a stand and returns what fits.
    pub(crate) fn set_stand_health(&mut self, health: f32) -> Option<f32> {
        let health = health.clamp(0.0, self.stand_max_health()?);
        match self.ext_mut()? {
            Ext::Stand(s) => s.health = health,
            _ => return None,
        }
        Some(health)
    }

    /// True unless a plugin keeps the stand in place.
    pub fn stand_moves(&self) -> bool {
        self.stand().is_none_or(|s| s.moves)
    }

    /// Lets a stand move or keeps it in place. False for others.
    pub fn set_stand_moves(&mut self, on: bool) -> bool {
        let Some(Ext::Stand(s)) = self.ext_mut() else {
            return false;
        };
        s.moves = on;
        true
    }

    /// Sets the health and fire ticks of a stand from saved data.
    pub fn stand_load_life(&mut self, health: f32, fire: i32) {
        if let Some(Ext::Stand(s)) = self.ext_mut() {
            s.health = health;
            s.fire = fire;
        }
    }

    // Drops the stand item when asked and all it wears unless a listener saves the stand.
    fn break_stand(&mut self, with_stand: bool, src: &DamageSource, fx: &mut Vec<Effect>) {
        let mut drops = Vec::new();
        if with_stand && let Some(id) = magnetite_data::registries::ITEM.id("armor_stand") {
            let mut stack = ItemStack::new(id as i32, 1);
            if let Some(MetaValue::OptionalComponent(Some(name))) =
                self.meta.get(base::DATA_CUSTOM_NAME.index)
            {
                stack.components.added.push(TypedComponent::named(
                    "minecraft:custom_name",
                    ComponentValue::Text(name.clone()),
                ));
            }
            drops.push(stack);
        }
        let own = drops.len();
        let stays = |i: &ItemStack| i.is_empty() || has_component(i, "prevent_equipment_drop");
        if let Some(s) = self.stand() {
            drops.extend(s.equipment.iter().filter(|i| !stays(i)).cloned());
        }
        let Some(drops) = self.stand_dies(drops, true, src, fx) else {
            return;
        };
        if let Some(s) = self.stand_mut() {
            s.equipment = Default::default();
        }
        // What it wore drops a block higher.
        let at = self.pos.to_array().map(f64::floor);
        for (i, stack) in drops.into_iter().enumerate() {
            let above = if i < own { 0.0 } else { 1.0 };
            let mut rng = crate::entity::entity_rng();
            let mut near = || f64::from(rng.next_float()) * 0.5 + 0.25;
            let pos = Vec3::new(
                at[0] + near(),
                at[1] + above + near() - 0.125,
                at[2] + near(),
            );
            let item = crate::item::new_item(0, pos, stack, None, 10, rng);
            fx.push(Effect::Spawn(Box::new(item)));
        }
    }

    // Asks plugins about the end of a stand. The drops or none when a listener saves it.
    fn stand_dies(
        &mut self,
        drops: Vec<ItemStack>,
        loud: bool,
        src: &DamageSource,
        fx: &mut Vec<Effect>,
    ) -> Option<Vec<ItemStack>> {
        let mut end = Passing {
            drops,
            xp: 0,
            cry: DeathCry {
                wanted: loud,
                sound: Some(BREAK.to_owned()),
                source: magnetite_data::entity_facts::of(self.kind.id).source,
                volume: 1.0,
                pitch: 1.0,
            },
            revive: f64::from(self.stand_max_health().unwrap_or(20.0)),
            saved: false,
        };
        if let Some(hooks) = crate::entity::hurt_hooks() {
            let facts = self.hurt_facts();
            crate::lend(self, || (hooks.loot)(&facts, src, &mut end));
        }
        if end.saved {
            if self.stand_health() == Some(0.0) {
                self.set_health(end.revive as f32);
            }
            if loud {
                self.play_sound(BREAK, 1.0, 1.0, fx);
            }
            return None;
        }
        if let Some(packet) = end.cry.packet(self.pos, self.rng.next_long()) {
            fx.push(Effect::Sound {
                pos: self.pos,
                packet,
            });
        }
        self.discard(Gone::Death, fx);
        self.game_event(GameEvent::EntityDie, fx);
        Some(end.drops)
    }

    /// Ends a stand without its own drops unless a listener saves it.
    pub(crate) fn kill_stand(&mut self, src: &DamageSource, fx: &mut Vec<Effect>) {
        if let Some(drops) = self.stand_dies(Vec::new(), false, src, fx) {
            self.drop_items(&drops, fx);
        }
    }

    /// Sets the stand items from saved data.
    pub fn stand_load(&mut self, items: [ItemStack; 6], disabled: i32) {
        if let Some(Ext::Stand(s)) = self.ext_mut() {
            s.equipment = items;
            s.disabled = disabled;
        }
    }

    /// Locked slot mask of a stand.
    pub fn stand_disabled(&self) -> i32 {
        self.stand().map_or(0, |s| s.disabled)
    }

    /// Puts an item into a stand slot and tells trackers.
    pub fn stand_put(&mut self, slot: usize, item: ItemStack, fx: &mut Vec<Effect>) {
        if let Some(Ext::Stand(s)) = self.ext_mut()
            && slot < s.equipment.len()
        {
            let old = std::mem::replace(&mut s.equipment[slot], item);
            fx.extend(self.stand_equipment_effect());
            self.stand_heard(slot, &old, fx);
        }
    }

    /// False once a plugin stopped the stand from ticking.
    pub fn stand_ticks(&self) -> bool {
        self.nbt_rest
            .as_ref()
            .and_then(|r| r.get(CAN_TICK))
            .and_then(Tag::as_i64)
            != Some(0)
    }

    /// True for a marker armor stand.
    pub fn is_marker(&self) -> bool {
        self.stand().is_some() && self.stand_flags() & MARKER != 0
    }

    pub(crate) fn is_small(&self) -> bool {
        self.stand().is_some() && self.stand_flags() & SMALL != 0
    }

    /// True for an armor stand without gravity.
    pub fn is_floating_stand(&self) -> bool {
        self.stand().is_some() && !self.stand_physics()
    }

    // Markers and stands without gravity never move.
    fn stand_physics(&self) -> bool {
        let flags = match self.meta.get(armor_stand::DATA_CLIENT_FLAGS.index) {
            Some(MetaValue::Byte(b)) => *b,
            _ => 0,
        };
        let no_gravity = matches!(
            self.meta.get(base::DATA_NO_GRAVITY.index),
            Some(MetaValue::Boolean(true))
        );
        flags & MARKER == 0 && !no_gravity
    }

    /// One armor stand tick. A stand a plugin stopped does nothing.
    pub(crate) fn tick_stand(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        self.tell_equipment();
        if !self.stand_ticks() {
            return;
        }
        self.base_fluids(level);
        // Fire burns a point every second out of lava.
        let fire = self.stand().map_or(0, |s| s.fire);
        if fire > 0 {
            if fire % 20 == 0 && !self.in_lava {
                let src = DamageSource::plain("minecraft:on_fire");
                self.hurt(&src, 1.0, level.tick(), fx);
                if self.removed {
                    return;
                }
            }
            if let Some(Ext::Stand(s)) = self.ext_mut() {
                s.fire -= 1;
            }
        }
        let burning = self.stand().is_some_and(|s| s.fire > 0);
        self.set_shared_flag(0, burning);
        if self.stand_physics() && self.vehicle.is_none() {
            self.stand_travel(level, fx);
        }
        // Water and rain put the fire out.
        let top = self.bbox().max.y;
        let (x, z) = (
            crate::math::mth::floor(self.pos.x),
            crate::math::mth::floor(self.pos.z),
        );
        let rain = level.rain_at(x, crate::math::mth::floor(self.pos.y), z)
            || level.rain_at(x, crate::math::mth::floor(top), z);
        if (self.in_water || rain) && burning {
            self.set_stand_fire(0);
            self.hiss_out(fx);
        }
    }

    // The moves the Paper canMove switch may stop.
    fn stand_travel(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        // Tiny speeds stop.
        let v = self.vel;
        let small = |c: f64| if c.abs() < 0.003 { 0.0 } else { c };
        self.vel = Vec3::new(small(v.x), small(v.y), small(v.z));
        if self.in_water || self.in_lava {
            self.stand_travel_in_fluid(level, fx);
        } else {
            let below = self.on_pos(0.500001);
            let friction = if self.on_ground {
                blocks::movement(level.block(below[0], below[1], below[2])).friction
            } else {
                1.0
            };
            self.stand_move(level, fx);
            let m = self.vel;
            let air = friction * 0.91;
            self.vel = Vec3::new(
                m.x * f64::from(air),
                (m.y - GRAVITY) * f64::from(0.98f32),
                m.z * f64::from(air),
            );
        }
    }

    // Moves by the velocity.
    fn stand_move(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        if self.stand_moves() {
            let (moved, landed) = self.move_self(level, self.vel, STEP, true);
            let landed = self.end_fall(level, landed, level.tick(), fx);
            self.landing_events(level, landed, fx);
            self.movement_events(level, moved.movement, fx);
        }
    }

    // Movement in water or lava with no input.
    fn stand_travel_in_fluid(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let falling = self.vel.y <= 0.0;
        let old_y = self.pos.y;
        self.stand_move(level, fx);
        if self.in_water {
            let m = self
                .vel
                .multiply(0.800000011920929, 0.800000011920929, 0.800000011920929);
            self.vel = crate::mob::fluid_falling(GRAVITY, falling, m);
        } else {
            if self.lava_height <= self.fluid_jump_threshold() {
                self.vel = self.vel.multiply(0.5, 0.800000011920929, 0.5);
                self.vel = crate::mob::fluid_falling(GRAVITY, falling, self.vel);
            } else {
                self.vel = self.vel * 0.5;
            }
            self.vel.y -= GRAVITY / 4.0;
        }
        let v = self.vel;
        if self.horizontal_collision {
            let shifted = self.bbox().move_by(Vec3::new(
                v.x,
                v.y + 0.6000000238418579 - self.pos.y + old_y,
                v.z,
            ));
            let dry = {
                let (x0, x1) = (shifted.min.x.floor() as i32, shifted.max.x.ceil() as i32);
                let (y0, y1) = (shifted.min.y.floor() as i32, shifted.max.y.ceil() as i32);
                let (z0, z1) = (shifted.min.z.floor() as i32, shifted.max.z.ceil() as i32);
                (x0..x1).all(|x| {
                    (y0..y1).all(|y| {
                        (z0..z1).all(|z| blocks::fluid(level.block(x, y, z)) == blocks::Fluid::None)
                    })
                })
            };
            if dry && self.no_collision(level, &shifted) {
                self.vel.y = 0.30000001192092896;
            }
        }
    }
}

/// The saved field of the Paper canTick switch.
const CAN_TICK: &str = "Paper.CanTickOverride";
/// Gravity of a living entity.
const GRAVITY: f64 = 0.08;
/// Step height of a living entity.
const STEP: f32 = 0.6;

// Puts a stack on or takes one off a slot. Some of none when the gate stopped it.
fn swap(
    s: &mut StandData,
    slot: usize,
    held: &ItemStack,
    creative: bool,
    gate: &mut dyn FnMut(usize, &ItemStack) -> bool,
) -> Option<Option<ItemStack>> {
    let cur = s.equipment[slot].clone();
    if !cur.is_empty() && s.disabled & (1 << (FILTER[slot] + 8)) != 0 {
        return None;
    }
    if cur.is_empty() && s.disabled & (1 << (FILTER[slot] + 16)) != 0 {
        return None;
    }
    if gate(slot, &cur) {
        return Some(None);
    }
    if creative && cur.is_empty() && !held.is_empty() {
        let mut one = held.clone();
        one.count = 1;
        s.equipment[slot] = one;
        return Some(Some(held.clone()));
    }
    if held.is_empty() || held.count <= 1 {
        s.equipment[slot] = held.clone();
        return Some(Some(cur));
    }
    if !cur.is_empty() {
        return None;
    }
    let mut one = held.clone();
    one.count = 1;
    s.equipment[slot] = one;
    let mut rest = held.clone();
    rest.count -= 1;
    Some(Some(rest))
}

#[cfg(test)]
#[path = "stand_tests.rs"]
mod hit_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stand_takes_a_helmet_and_gives_it_back() {
        let id = magnetite_data::registries::ITEM.id("iron_helmet").unwrap() as i32;
        let helmet = ItemStack::new(id, 1);
        let mut s = StandData {
            last_hit: 0,
            ..StandData::new()
        };
        let slot = slot_for_item(&helmet);
        assert_eq!(slot, HEAD);
        let open = &mut |_: usize, _: &ItemStack| false;
        assert_eq!(
            swap(&mut s, slot, &helmet, false, open),
            Some(Some(ItemStack::empty()))
        );
        assert_eq!(s.equipment[HEAD].item, id);
        // A gate that says no keeps the helmet on the stand but still uses the click.
        let shut = &mut |_: usize, _: &ItemStack| true;
        assert_eq!(
            swap(&mut s, HEAD, &ItemStack::empty(), false, shut),
            Some(None)
        );
        assert_eq!(s.equipment[HEAD].item, id);
        let back = swap(&mut s, HEAD, &ItemStack::empty(), false, open)
            .flatten()
            .unwrap();
        assert_eq!(back.item, id);
        s.disabled = 1 << (FILTER[HEAD] + 16);
        assert_eq!(swap(&mut s, HEAD, &helmet, false, open), None);
    }
}
