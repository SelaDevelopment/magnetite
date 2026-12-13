// Armor stand equipment and the vanilla slot rules for putting items on and taking them off.

use crate::entity::{DamageSource, Effect, Entity, Level};
use crate::ext::{Ext, make};
use crate::math::{Rng, Vec3};
use magnetite_data::blocks;
use magnetite_data::entity_data::{armor_stand, entity as base};
use magnetite_nbt::Tag;
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::SetEquipment;
use magnetite_protocol::types::{ItemStack, MetaValue};
use std::convert::Infallible;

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
    /// Items by slot ordinal, main hand, off hand, feet, legs, chest, head.
    pub equipment: [ItemStack; 6],
    /// Locked slots, with taking at plus eight and putting at plus sixteen.
    pub disabled: i32,
    /// Tick of the last hit.
    pub last_hit: i32,
    /// Health, twenty for a new stand, fire burns it away at half a point.
    pub health: f32,
    /// Fire ticks left, like remainingFireTicks.
    pub fire: i32,
    /// False while a plugin keeps the stand in place, like the Paper canMove switch no save keeps.
    pub moves: bool,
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
    /// Done, the held stack becomes this one.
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

/// Equipment slot a stand puts an item in, the main hand when the item is not worn.
pub fn slot_for_item(item: &ItemStack) -> usize {
    match crate::item_info::equip_slot(item) {
        Some("head") => HEAD,
        Some("chest") => CHEST,
        Some("legs") => LEGS,
        Some("feet") => FEET,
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

    fn stand(&self) -> Option<&StandData> {
        match self.ext()? {
            Ext::Stand(s) => Some(s),
            _ => None,
        }
    }

    /// Boots of an armor stand, none for other entities.
    pub(crate) fn stand_feet(&self) -> Option<&ItemStack> {
        self.stand().map(|s| &s.equipment[FEET])
    }

    /// Stack in a stand slot by ordinal, none for other entities.
    pub(crate) fn stand_item(&self, slot: usize) -> Option<ItemStack> {
        self.stand()?.equipment.get(slot).cloned()
    }

    /// True when a stand slot is locked or is a hand of a stand without arms, like ArmorStand isDisabled.
    pub(crate) fn stand_slot_locked(&self, slot: usize) -> bool {
        self.stand()
            .is_some_and(|s| slot < s.equipment.len() && self.slot_disabled(s, slot))
    }

    /// Equipment of a stand as packet slots, empty slots left out unless asked for.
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

    // Slot under a click height, like vanilla getClickedSlot.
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
        let out = self.with_ext(|e, x| {
            let Ext::Stand(s) = x else {
                return StandUse::Pass;
            };
            let item_slot = slot_for_item(held);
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
        }
        out
    }

    /// Damage to a stand, like vanilla ArmorStand hurtServer.
    pub(crate) fn hurt_stand(
        &mut self,
        s: &mut StandData,
        src: &DamageSource,
        fx: &mut Vec<Effect>,
    ) -> bool {
        let invisible = matches!(self.meta.get(0), Some(MetaValue::Byte(b)) if *b & 0x20 != 0);
        if self.removed {
            return false;
        }
        if src.is("minecraft:bypasses_invulnerability") {
            self.discard(fx);
            return false;
        }
        // An invulnerable stand only breaks for creative players, like isInvulnerableTo.
        let invulnerable = self
            .nbt_rest
            .as_ref()
            .and_then(|r| r.get("Invulnerable"))
            .and_then(Tag::as_i64)
            .is_some_and(|v| v != 0);
        if invulnerable && !src.creative || invisible || self.stand_flags() & MARKER != 0 {
            return false;
        }
        if src.is("minecraft:is_explosion") {
            self.break_stand(s, false, fx);
            return false;
        }
        if src.is("minecraft:ignites_armor_stands") {
            if s.fire > 0 {
                self.stand_damage(s, 0.15, fx);
            } else {
                self.ignite_stand(s, 100);
            }
            return false;
        }
        if src.is("minecraft:burns_armor_stands") && s.health > 0.5 {
            self.stand_damage(s, 4.0, fx);
            return false;
        }
        let always = src.is("minecraft:always_kills_armor_stands");
        if !src.is("minecraft:can_break_armor_stand") && !always {
            return false;
        }
        let time = self.thing().map_or(0, |t| t.age);
        if time - s.last_hit > 5 && !always {
            self.broadcast_event(32, fx);
            s.last_hit = time;
        } else {
            self.break_stand(s, true, fx);
        }
        true
    }

    // Burns or hurts a stand, which breaks at half a point of health, like causeDamage.
    fn stand_damage(&mut self, s: &mut StandData, amount: f32, fx: &mut Vec<Effect>) {
        s.health -= amount;
        if s.health <= 0.5 {
            self.break_stand(s, false, fx);
        }
    }

    // Sets a stand on fire for some ticks, like igniteForTicks.
    fn ignite_stand(&mut self, s: &mut StandData, ticks: i32) {
        if s.fire < ticks {
            s.fire = ticks;
        }
        self.set_shared_flag(0, s.fire > 0);
    }

    /// Sets a stand on fire for some ticks, like igniteForTicks. False for other entities.
    pub fn stand_ignite(&mut self, ticks: i32) -> bool {
        self.with_ext(|e, x| match x {
            Ext::Stand(s) => {
                e.ignite_stand(s, ticks);
                true
            }
            _ => false,
        })
        .unwrap_or(false)
    }

    /// Fire ticks left of a stand, none for other entities.
    pub fn stand_fire(&self) -> Option<i32> {
        self.stand().map(|s| s.fire)
    }

    /// Sets the fire ticks of a stand, like setRemainingFireTicks. False for other entities.
    pub fn set_stand_fire(&mut self, ticks: i32) -> bool {
        let Some(Ext::Stand(s)) = self.ext_mut() else {
            return false;
        };
        s.fire = ticks;
        self.set_shared_flag(0, ticks > 0);
        true
    }

    /// Health of a stand, none for other entities.
    pub fn stand_health(&self) -> Option<f32> {
        self.stand().map(|s| s.health)
    }

    /// True unless a plugin keeps the stand in place, always true for other entities.
    pub fn stand_moves(&self) -> bool {
        self.stand().is_none_or(|s| s.moves)
    }

    /// Lets a stand move or keeps it in place, like the Paper setCanMove. False for others.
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

    // Drops the stand item when asked and all it wears, then removes it with the break sound.
    fn break_stand(&mut self, s: &mut StandData, with_stand: bool, fx: &mut Vec<Effect>) {
        self.play_sound("minecraft:entity.armor_stand.break", 1.0, 1.0, fx);
        if with_stand && let Some(id) = magnetite_data::registries::ITEM.id("armor_stand") {
            let stack = ItemStack::new(id as i32, 1);
            let drop =
                crate::item::new_item(0, self.pos, stack, None, 10, Rng::new(self.age as u64 + 21));
            fx.push(Effect::Spawn(Box::new(drop)));
        }
        let items: Vec<ItemStack> = s.equipment.to_vec();
        self.drop_items(&items, fx);
        s.equipment = Default::default();
        self.discard(fx);
    }

    /// Sets the stand items from saved data, with locks.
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

    /// Puts an item into a stand slot and tells trackers, like a dispenser equipping it.
    pub fn stand_put(&mut self, slot: usize, item: ItemStack, fx: &mut Vec<Effect>) {
        if let Some(Ext::Stand(s)) = self.ext_mut()
            && slot < s.equipment.len()
        {
            s.equipment[slot] = item;
            fx.extend(self.stand_equipment_effect());
        }
    }

    /// False once a plugin stopped the stand from ticking, like the Paper canTick switch.
    pub fn stand_ticks(&self) -> bool {
        self.nbt_rest
            .as_ref()
            .and_then(|r| r.get(CAN_TICK))
            .and_then(Tag::as_i64)
            != Some(0)
    }

    // Markers and stands without gravity never move, like ArmorStand hasPhysics.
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

    /// One armor stand tick like ArmorStand tick. A stand a plugin stopped does nothing.
    pub(crate) fn tick_stand(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        if !self.stand_ticks() {
            return;
        }
        self.update_fluids(level);
        // Water and lava currents push the stand, like updateFluidInteraction.
        self.stand_currents(level);
        // Fire burns a point every second out of lava, like baseTick.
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
            self.stand_travel(level);
        }
        // Water and rain put the fire out, like the water extinguish effect and isInRain.
        let top = self.bbox().max.y;
        let (x, z) = (
            crate::math::mth::floor(self.pos.x),
            crate::math::mth::floor(self.pos.z),
        );
        let rain = level.rain_at(x, crate::math::mth::floor(self.pos.y), z)
            || level.rain_at(x, crate::math::mth::floor(top), z);
        if (self.in_water || rain) && burning {
            self.set_stand_fire(0);
            let pitch = 1.6 + (self.rng.next_float() - self.rng.next_float()) * 0.4;
            self.play_sound("minecraft:entity.generic.extinguish_fire", 0.7, pitch, fx);
        }
    }

    // Like LivingEntity travel with no input, the moves the Paper canMove switch may stop.
    fn stand_travel(&mut self, level: &impl Level) {
        // Tiny speeds stop, like aiStep.
        let v = self.vel;
        let small = |c: f64| if c.abs() < 0.003 { 0.0 } else { c };
        self.vel = Vec3::new(small(v.x), small(v.y), small(v.z));
        if self.in_water || self.in_lava {
            self.stand_travel_in_fluid(level);
        } else {
            let below = self.on_pos(0.500001);
            let friction = if self.on_ground {
                blocks::movement(level.block(below[0], below[1], below[2])).friction
            } else {
                1.0
            };
            self.stand_move(level);
            let m = self.vel;
            let air = friction * 0.91;
            self.vel = Vec3::new(
                m.x * f64::from(air),
                (m.y - GRAVITY) * f64::from(0.98f32),
                m.z * f64::from(air),
            );
        }
    }

    // Moves by the velocity, unless a plugin keeps the stand in place like the Paper move override.
    fn stand_move(&mut self, level: &impl Level) {
        if self.stand_moves() {
            self.move_self(level, self.vel, STEP, true);
        }
    }

    // Adds the push of flowing water and lava, like EntityFluidInteraction applyCurrentTo.
    fn stand_currents(&mut self, level: &impl Level) {
        let lava_scale = if level.fast_lava() {
            0.007
        } else {
            0.0023333333333333335
        };
        for (kind, scale) in [
            (blocks::Fluid::Water, 0.014),
            (blocks::Fluid::Lava, lava_scale),
        ] {
            let Some(current) = current_of(level, &self.bbox(), kind) else {
                continue;
            };
            let old = self.vel;
            let mut impulse = current * scale;
            if old.x.abs() < 0.003
                && old.z.abs() < 0.003
                && impulse.length() < 0.0045000000000000005
            {
                impulse = impulse.normalize() * 0.0045000000000000005;
            }
            self.vel = self.vel + impulse;
        }
    }

    // Like LivingEntity travelInWater and travelInLava with no input.
    fn stand_travel_in_fluid(&mut self, level: &impl Level) {
        let falling = self.vel.y <= 0.0;
        let old_y = self.pos.y;
        self.stand_move(level);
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

// The summed flow of one fluid in a box made a unit push, like EntityFluidInteraction.
fn current_of(level: &impl Level, b: &crate::math::Aabb, kind: blocks::Fluid) -> Option<Vec3> {
    use crate::math::mth;
    let area = b.deflate(0.001);
    let (x0, x1) = (mth::floor(area.min.x), area.max.x.ceil() as i32 - 1);
    let (y0, y1) = (mth::floor(area.min.y), area.max.y.ceil() as i32 - 1);
    let (z0, z1) = (mth::floor(area.min.z), area.max.z.ceil() as i32 - 1);
    let (mut height, mut sum, mut count) = (0.0f64, Vec3::ZERO, 0);
    for x in x0..=x1 {
        for y in y0..=y1 {
            for z in z0..=z1 {
                let state = level.block(x, y, z);
                if blocks::fluid(state) != kind {
                    continue;
                }
                let own = if blocks::fluid(level.block(x, y + 1, z)) == kind {
                    1.0
                } else {
                    f64::from(blocks::fluid_own_height(state))
                };
                let top = f64::from(y) + own;
                if top < area.min.y {
                    continue;
                }
                height = height.max(top - b.min.y);
                let mut flow = level.fluid_flow(x, y, z);
                if height < 0.4 {
                    flow = flow * height;
                }
                sum = sum + flow;
                count += 1;
            }
        }
    }
    (count != 0 && sum.length_sqr() >= 9.999999747378752E-6).then(|| sum.normalize())
}

/// The saved field of the Paper canTick switch.
const CAN_TICK: &str = "Paper.CanTickOverride";
/// Gravity of a living entity, like the gravity attribute default.
const GRAVITY: f64 = 0.08;
/// Step height of a living entity, like the step height attribute default.
const STEP: f32 = 0.6;

// Puts a stack on or takes one off a slot like swapItem. Some of none when the gate stopped it.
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
