use crate::Gone;
use crate::entity::{Body, Effect, Entity, Level};
use crate::item_info::max_stack;
use crate::math::{Aabb, Rng, Vec3, mth};
use crate::plugin_hooks::{self as hooks, ids};
use magnetite_data::entities::{self, EntityTypeInfo};
use magnetite_data::entity_data::item_entity::DATA_ITEM;
use magnetite_protocol::types::{ComponentValue, ItemStack, ItemStackTemplate, MetaValue};
use std::convert::Infallible;
use std::sync::OnceLock;
use uuid::Uuid;

/// Ticks before an item despawns.
pub const LIFETIME: i32 = 6000;
/// Pickup delay meaning never.
pub const NEVER_PICKUP: i32 = 32767;
/// Item age meaning never despawn.
pub const INFINITE_LIFETIME: i32 = -32768;

/// State of a dropped item.
#[derive(Debug, Clone)]
pub struct ItemData {
    pub stack: ItemStack,
    /// Ticks before players may pick it up.
    pub pickup_delay: i32,
    /// Ticks lived.
    pub age: i32,
    /// Hit points.
    pub health: i32,
    /// Only this player may pick it up.
    pub owner: Option<Uuid>,
    /// Player that threw it.
    pub thrower: Option<Uuid>,
    /// Mobs may pick it up.
    pub mob_pickup: bool,
}

fn item_type() -> &'static EntityTypeInfo {
    static T: OnceLock<&'static EntityTypeInfo> = OnceLock::new();
    T.get_or_init(|| entities::by_name("minecraft:item").expect("item type"))
}

/// New item entity.
pub fn new_item(
    id: i32,
    pos: Vec3,
    stack: ItemStack,
    vel: Option<Vec3>,
    pickup_delay: i32,
    mut rng: Rng,
) -> Entity<Infallible> {
    let yaw = rng.next_float() * 360.0;
    let vel = vel.unwrap_or_else(|| {
        Vec3::new(
            rng.next_double() * 0.2 - 0.1,
            0.2,
            rng.next_double() * 0.2 - 0.1,
        )
    });
    let mut e = Entity::new(
        item_type(),
        id,
        pos,
        rng,
        Body::Item(ItemData {
            stack: stack.clone(),
            pickup_delay,
            age: 0,
            health: 5,
            owner: None,
            thrower: None,
            mob_pickup: true,
        }),
    );
    e.yaw = yaw;
    e.vel = vel;
    e.meta.init(DATA_ITEM.index, MetaValue::ItemStack(stack));
    e
}

/// Area around a player that collects items.
pub fn pickup_area(player: Aabb) -> Aabb {
    player.inflate(1.0, 0.5, 1.0)
}

/// Sub kind of the mob item event for a pickup.
const PICKUP: i32 = 0;
/// Sub kind of the mob item event for a drop.
const DROP: i32 = 1;
// A piglin trades gold.
const BARTER: i32 = 2;

// Id of an entity for an event.
fn named_id<P>(e: &Entity<P>) -> i32 {
    if e.id > 0 { e.id } else { -1 }
}

// Writes an item entity and its stack.
fn write_item<P>(p: &mut hooks::Payload, e: &Entity<P>) {
    p.entity(named_id(e), e.kind.name, e.pos.to_array());
    match e.item() {
        Some(i) => p.item(&i.stack),
        None => p.int(0),
    };
}

fn same_item(a: &ItemStack, b: &ItemStack) -> bool {
    a.item == b.item && a.components == b.components
}

impl ItemData {
    /// Makes an item that nobody can take and that goes away at once.
    pub fn only_show(&mut self) {
        self.pickup_delay = NEVER_PICKUP;
        self.age = LIFETIME - 1;
    }

    /// True if this item may merge with others now.
    pub fn mergeable(&self) -> bool {
        self.pickup_delay != NEVER_PICKUP
            && self.age != INFINITE_LIFETIME
            && self.age < LIFETIME
            && self.stack.count < max_stack(&self.stack)
    }
}

impl<P> Entity<P> {
    /// Item data.
    pub fn item(&self) -> Option<&ItemData> {
        match &self.body {
            Body::Item(i) => Some(i),
            _ => None,
        }
    }

    /// Mutable item data.
    pub fn item_mut(&mut self) -> Option<&mut ItemData> {
        match &mut self.body {
            Body::Item(i) => Some(i),
            _ => None,
        }
    }

    /// Replaces the item stack and syncs it.
    pub fn set_item_stack(&mut self, stack: ItemStack) {
        if let Body::Item(i) = &mut self.body {
            i.stack = stack.clone();
            self.meta.set(DATA_ITEM.index, MetaValue::ItemStack(stack));
        }
    }

    /// One item tick. Returns true when a merge check is due.
    pub fn tick_item(&mut self, level: &impl Level, fx: &mut Vec<Effect>) -> bool {
        let empty = self.item().is_none_or(|i| i.stack.is_empty());
        if empty {
            self.remove(Gone::Despawn, fx);
            return false;
        }
        self.age += 1;
        self.tick_burn(level, fx);
        if self.removed {
            return false;
        }
        self.base_fluids(level);
        if let Some(i) = self.item_mut()
            && i.pickup_delay > 0
            && i.pickup_delay != NEVER_PICKUP
        {
            i.pickup_delay -= 1;
        }
        self.start_way();
        let old_vel = self.vel;
        if self.in_water && self.water_height > 0.1f32 as f64 {
            self.fluid_movement(0.9900000095367432);
        } else if self.in_lava && self.lava_height > 0.1f32 as f64 {
            self.fluid_movement(0.949999988079071);
        } else {
            self.apply_gravity();
        }
        let b = self.bbox();
        let stuck = !self.no_collision(level, &b.deflate(1.0e-7));
        if stuck {
            let mid = (b.min.y + b.max.y) / 2.0;
            self.move_towards_closest_space(level, self.pos.x, mid, self.pos.z);
        }
        let resting = self.on_ground
            && self.vel.horizontal_distance_sqr() <= 9.999999747378752e-6
            && (self.age as i64 + self.id as i64) % 4 != 0;
        if !resting {
            if stuck {
                self.pos = self.pos + self.vel;
                self.horizontal_collision = false;
                self.vertical_collision = false;
            } else {
                let (_, landed) = self.move_self(level, self.vel, 0.0, false);
                let landed = self.count_landing(landed, level.tick());
                self.touch_events(level, landed, fx);
            }
            self.splash_events(fx);
            let drag = 0.98f32;
            let mut ground = drag;
            if self.discards_friction() {
                ground = 1.0;
            } else if self.on_ground {
                let p = self.on_pos(0.999999);
                ground *= magnetite_data::blocks::movement(level.block(p[0], p[1], p[2])).friction;
            }
            self.vel = self.vel.multiply(ground as f64, drag as f64, ground as f64);
            if self.on_ground && self.vel.y < 0.0 {
                self.vel.y *= -0.5;
            }
        }
        let moved = mth::floor(self.old_pos.x) != mth::floor(self.pos.x)
            || mth::floor(self.old_pos.y) != mth::floor(self.pos.y)
            || mth::floor(self.old_pos.z) != mth::floor(self.pos.z);
        let rate = if moved { 2 } else { 40 };
        let merge_due =
            self.age.is_multiple_of(rate) && self.item().is_some_and(ItemData::mergeable);
        let expired = match self.item_mut() {
            Some(i) => {
                if i.age != INFINITE_LIFETIME {
                    i.age += 1;
                }
                i.age >= LIFETIME
            }
            None => false,
        };
        // Currents push an item a second time after it moved.
        if self.in_water || self.in_lava || self.pos != self.old_pos {
            self.base_fluids(level);
            self.needs_sync |= self.in_water || self.in_lava;
        }
        if (self.vel - old_vel).length_sqr() > 0.01 {
            self.needs_sync = true;
        }
        if crate::void_damage::below_world(self.dim, self.pos.y) {
            self.remove(Gone::OutOfWorld, fx);
            return false;
        }
        if expired {
            // A cancelled despawn starts the item life over.
            if self.item_event::<P>(ids::ITEM_DESPAWN, None) {
                if let Some(i) = self.item_mut() {
                    i.age = 0;
                }
            } else {
                self.remove(Gone::Despawn, fx);
            }
            return false;
        }
        merge_due
    }

    // Fires an item event with this item and the other if given. True when cancelled.
    fn item_event<Q>(&self, kind: u16, other: Option<&Entity<Q>>) -> bool {
        hooks::cancelled(kind, |p| {
            write_item(p, self);
            if let Some(o) = other {
                write_item(p, o);
            }
        })
    }

    /// Drops what a destroyed container item held.
    pub(crate) fn spill(&self, fx: &mut Vec<Effect>) {
        let Some(stack) = self.item().map(|i| &i.stack) else {
            return;
        };
        let mut held: Vec<ItemStackTemplate> = Vec::new();
        if let Some(ComponentValue::Container(slots)) =
            crate::item_info::patched(stack, "container")
        {
            held.extend(slots.iter().flatten().cloned());
        }
        if let Some(ComponentValue::TemplateList(list)) =
            crate::item_info::patched(stack, "bundle_contents")
        {
            held.extend(list.iter().cloned());
        }
        for t in held.into_iter().filter(|t| t.count > 0) {
            let one = ItemStack {
                item: t.item,
                count: t.count,
                components: t.components,
            };
            self.drop_by(
                new_item(0, self.pos, one, None, 0, crate::entity::entity_rng()),
                fx,
            );
        }
    }

    /// Spawns an item this entity drops unless a plugin cancels.
    pub fn drop_by(&self, item: Entity<Infallible>, fx: &mut Vec<Effect>) {
        if !hooks::listening(ids::MOB_ITEM) {
            fx.push(Effect::Spawn(Box::new(item)));
            return;
        }
        let Some(stack) = item.item().map(|i| i.stack.clone()) else {
            return;
        };
        let asked = crate::fresh::show(None, item, |drop| {
            hooks::fire(ids::MOB_ITEM, |p| {
                p.int(DROP);
                p.entity(named_id(self), self.kind.name, self.pos.to_array());
                p.entity(drop.id, drop.kind, drop.pos.to_array());
                p.item(&stack);
            })
        });
        let Some((mut item, answer)) = asked else {
            return;
        };
        if let Some(mut a) = answer {
            if a.cancelled() {
                return;
            }
            if let Some(changed) = a.item().filter(|s| *s != stack) {
                item.set_item_stack(changed);
            }
        }
        fx.push(Effect::Spawn(Box::new(item)));
    }

    /// A mob about to pick up an item entity. True when a listener cancelled it.
    pub fn pickup_cancelled<Q>(&self, item: &Entity<Q>, remaining: i32) -> bool {
        hooks::cancelled(ids::MOB_ITEM, |p| {
            p.int(PICKUP);
            p.entity(named_id(self), self.kind.name, self.pos.to_array());
            write_item(p, item);
            p.int(remaining);
        })
    }

    /// The pickup event for an item entity known by id. True if cancelled.
    pub fn pickup_cancelled_of(
        &self,
        item: (i32, Vec3),
        stack: &ItemStack,
        remaining: i32,
    ) -> bool {
        hooks::cancelled(ids::MOB_ITEM, |p| {
            p.int(PICKUP);
            p.entity(named_id(self), self.kind.name, self.pos.to_array());
            p.entity(item.0, "minecraft:item", item.1.to_array());
            p.item(stack).int(remaining);
        })
    }

    /// The goods a piglin throws for gold after plugins saw them.
    pub(crate) fn barter_outcome(
        &self,
        gold: &ItemStack,
        goods: Vec<ItemStack>,
    ) -> Option<Vec<ItemStack>> {
        if !hooks::listening(ids::MOB_ITEM) {
            return Some(goods);
        }
        let Some(mut a) = hooks::fire(ids::MOB_ITEM, |p| {
            p.int(BARTER);
            p.entity(named_id(self), self.kind.name, self.pos.to_array());
            p.item(gold).int(goods.len() as i32);
            for g in &goods {
                p.item(g);
            }
        }) else {
            return Some(goods);
        };
        if a.cancelled() {
            return None;
        }
        let Some(n) = a.int() else {
            return Some(goods);
        };
        Some((0..n.clamp(0, 1 << 12)).map_while(|_| a.item()).collect())
    }

    fn fluid_movement(&mut self, k: f64) {
        let v = self.vel;
        let lift = if v.y < 0.05999999865889549 {
            5.0e-4f32 as f64
        } else {
            0.0
        };
        self.vel = Vec3::new(v.x * k, v.y + lift, v.z * k);
    }

    /// Area searched for merge partners.
    pub fn merge_area(&self) -> Aabb {
        self.bbox().inflate(0.5, 0.0, 0.5)
    }

    /// Marks the entity removed and queues its removal.
    pub fn remove(&mut self, why: Gone, fx: &mut Vec<Effect>) {
        if !self.removed {
            self.removed = true;
            fx.push(Effect::Remove(self.id, why));
        }
    }
}

/// Merges two item entities. Returns true if either changed.
pub fn try_merge<P>(a: &mut Entity<P>, b: &mut Entity<P>, fx: &mut Vec<Effect>) -> bool {
    let (Some(ia), Some(ib)) = (a.item(), b.item()) else {
        return false;
    };
    if a.removed || b.removed || !ia.mergeable() || !ib.mergeable() || ia.owner != ib.owner {
        return false;
    }
    let (sa, sb) = (&ia.stack, &ib.stack);
    if sa.count + sb.count > max_stack(sb) || !same_item(sa, sb) {
        return false;
    }
    let (to, from) = if sb.count < sa.count { (a, b) } else { (b, a) };
    // The item that moves is the source of the merge event.
    if from.item_event(ids::ITEM_MERGE, Some(&*to)) {
        return false;
    }
    merge_into(to, from, fx);
    true
}

fn merge_into<P>(to: &mut Entity<P>, from: &mut Entity<P>, fx: &mut Vec<Effect>) {
    let (Some(ti), Some(fi)) = (to.item().cloned(), from.item().cloned()) else {
        return;
    };
    let max = max_stack(&ti.stack).min(64);
    let delta = (max - ti.stack.count).min(fi.stack.count);
    let mut to_stack = ti.stack.clone();
    to_stack.count += delta;
    let mut from_stack = fi.stack.clone();
    from_stack.count -= delta;
    to.set_item_stack(to_stack);
    if let Some(t) = to.item_mut() {
        t.pickup_delay = t.pickup_delay.max(fi.pickup_delay);
        t.age = t.age.min(fi.age);
    }
    let empty = from_stack.count <= 0;
    from.set_item_stack(from_stack);
    if empty {
        from.remove(Gone::Merge, fx);
    }
}

/// Player inventory with the main slots and the off hand.
#[derive(Debug, Clone)]
pub struct Inventory {
    /// Slots by inventory index.
    pub slots: Vec<ItemStack>,
    /// Selected hotbar slot.
    pub selected: usize,
}

/// Inventory index of the off hand.
const OFFHAND: usize = 40;

impl Default for Inventory {
    fn default() -> Self {
        Self {
            slots: vec![ItemStack::empty(); 41],
            selected: 0,
        }
    }
}

impl Inventory {
    fn max_for(stack: &ItemStack) -> i32 {
        max_stack(stack)
    }

    fn has_space_for(dest: &ItemStack, item: &ItemStack) -> bool {
        !dest.is_empty()
            && same_item(dest, item)
            && Self::max_for(dest) > 1
            && dest.count < Self::max_for(dest)
    }

    fn slot_with_space(&self, item: &ItemStack) -> Option<usize> {
        if Self::has_space_for(&self.slots[self.selected], item) {
            return Some(self.selected);
        }
        if Self::has_space_for(&self.slots[OFFHAND], item) {
            return Some(OFFHAND);
        }
        (0..36).find(|&i| Self::has_space_for(&self.slots[i], item))
    }

    fn free_slot(&self) -> Option<usize> {
        (0..36).find(|&i| self.slots[i].is_empty())
    }

    /// Adds as much of a stack as fits. Returns the slots changed.
    pub fn add(&mut self, stack: &mut ItemStack, creative: bool) -> Vec<usize> {
        let mut changed = Vec::new();
        if stack.is_empty() {
            return changed;
        }
        let original = stack.count;
        loop {
            let before = stack.count;
            let Some(slot) = self.slot_with_space(stack).or_else(|| self.free_slot()) else {
                break;
            };
            let existing = &mut self.slots[slot];
            if existing.is_empty() {
                *existing = ItemStack {
                    count: 0,
                    ..stack.clone()
                };
            }
            let room = Self::max_for(existing) - existing.count;
            let n = before.min(room);
            if n > 0 {
                existing.count += n;
                stack.count -= n;
                if !changed.contains(&slot) {
                    changed.push(slot);
                }
            }
            if stack.count <= 0 || stack.count >= before {
                break;
            }
        }
        if stack.count == original && creative {
            stack.count = 0;
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gameevent::GameEvent;
    use crate::physics::tests::TestWorld;

    fn beef(n: i32) -> ItemStack {
        ItemStack::new(
            magnetite_data::registries::ITEM.id("beef").unwrap() as i32,
            n,
        )
    }

    #[test]
    fn items_merge_like_vanilla() {
        let mut fx = Vec::new();
        let mut a: Entity<()> =
            crate::entity::spawned(new_item(1, Vec3::ZERO, beef(3), None, 10, Rng::new(1)));
        let mut b: Entity<()> =
            crate::entity::spawned(new_item(2, Vec3::ZERO, beef(5), None, 0, Rng::new(2)));
        assert!(try_merge(&mut a, &mut b, &mut fx));
        // The smaller stack moves into the larger one.
        assert_eq!(b.item().unwrap().stack.count, 8);
        assert!(a.removed);
        assert_eq!(b.item().unwrap().pickup_delay, 10);
        assert!(matches!(fx.as_slice(), [Effect::Remove(1, Gone::Merge)]));
        let mut c: Entity<()> =
            crate::entity::spawned(new_item(3, Vec3::ZERO, beef(60), None, 0, Rng::new(3)));
        assert!(!try_merge(&mut b, &mut c, &mut fx), "would exceed a stack");
        let egg = ItemStack::new(
            magnetite_data::registries::ITEM.id("egg").unwrap() as i32,
            1,
        );
        let mut d: Entity<()> =
            crate::entity::spawned(new_item(4, Vec3::ZERO, egg, None, 0, Rng::new(4)));
        assert!(!try_merge(&mut c, &mut d, &mut fx), "different items");
    }

    #[test]
    fn a_stack_keeps_its_own_limit_on_the_ground() {
        use magnetite_protocol::types::ComponentValue;
        let kind = |name: &str| {
            let id = magnetite_data::registries::DATA_COMPONENT_TYPE.id(name);
            id.expect("a component") as i32
        };
        let limited = |id: i32, n: i32, limit: i32, first: bool| {
            let mut s = beef(n);
            let limit = (kind("max_stack_size"), ComponentValue::VarInt(limit));
            let cost = (kind("repair_cost"), ComponentValue::VarInt(3));
            let order = if first { [limit, cost] } else { [cost, limit] };
            for (kind, value) in order {
                crate::put_component(&mut s, kind, value);
            }
            let e = new_item(id, Vec3::ZERO, s, None, 0, Rng::new(id as u64));
            crate::entity::spawned::<()>(e)
        };
        let mut fx = Vec::new();
        let (mut a, mut b) = (limited(1, 5, 8, true), limited(2, 5, 8, true));
        assert!(!try_merge(&mut a, &mut b, &mut fx), "ten do not fit");
        let mut c = limited(3, 3, 8, false);
        assert!(try_merge(&mut a, &mut c, &mut fx), "the order says nothing");
        assert_eq!(a.item().unwrap().stack.count, 8);
        let mut plain = beef(1);
        plain.components.removed.push(kind("max_stack_size"));
        assert_eq!(max_stack(&plain), 1);
    }

    #[test]
    fn item_falls_and_rests() {
        let w = TestWorld::default();
        let mut fx = Vec::new();
        let mut e: Entity<()> = crate::entity::spawned(new_item(
            1,
            Vec3::new(0.5, 3.0, 0.5),
            beef(1),
            Some(Vec3::ZERO),
            10,
            Rng::new(1),
        ));
        for _ in 0..60 {
            e.tick_item(&w, &mut fx);
        }
        assert_eq!(e.pos.y, 0.0);
        assert!(e.on_ground);
        assert_eq!(e.item().unwrap().pickup_delay, 0);
        let landed =
            |f: &Effect| matches!(f, Effect::GameEvent(g) if g.event == GameEvent::HitGround);
        assert!(fx.len() == 1 && landed(&fx[0]));
    }

    #[test]
    fn an_item_without_friction_keeps_sliding() {
        let w = TestWorld::default();
        let mut fx = Vec::new();
        let mut slide = |friction: i8| {
            let at = Vec3::new(0.5, 0.0, 0.5);
            let push = Vec3::new(0.2, 0.0, 0.0);
            let mut e: Entity<()> =
                crate::entity::spawned(new_item(1, at, beef(1), Some(push), 10, Rng::new(1)));
            e.plugin_state_mut().friction = friction;
            for _ in 0..20 {
                e.tick_item(&w, &mut fx);
            }
            e.vel.x
        };
        assert!(slide(-1) < 0.01);
        assert!((slide(0) - 0.2).abs() < 1e-9);
        assert_eq!(slide(1), slide(-1));
    }

    #[test]
    fn item_despawns_after_lifetime() {
        let w = TestWorld::default();
        let mut fx = Vec::new();
        let mut e: Entity<()> = crate::entity::spawned(new_item(
            1,
            Vec3::new(0.5, 0.0, 0.5),
            beef(1),
            Some(Vec3::ZERO),
            0,
            Rng::new(1),
        ));
        for _ in 0..LIFETIME - 1 {
            e.tick_item(&w, &mut fx);
        }
        assert!(!e.removed);
        e.tick_item(&w, &mut fx);
        assert!(e.removed);
    }

    #[test]
    fn a_cancelled_merge_keeps_both_items() {
        use crate::plugin_hooks::{CANCELLED, fake};
        fake::listen();
        fake::answer(ids::ITEM_MERGE, vec![CANCELLED]);
        let mut fx = Vec::new();
        let mut a: Entity<()> =
            crate::entity::spawned(new_item(1, Vec3::ZERO, beef(3), None, 0, Rng::new(1)));
        let mut b: Entity<()> =
            crate::entity::spawned(new_item(2, Vec3::ZERO, beef(5), None, 0, Rng::new(2)));
        assert!(!try_merge(&mut a, &mut b, &mut fx));
        assert_eq!(a.item().unwrap().stack.count, 3);
        assert_eq!(b.item().unwrap().stack.count, 5);
        assert!(fx.is_empty() && !a.removed);
        // The smaller stack is the source and the larger one the target.
        let fired = fake::fired();
        let mut r = fake::read(&fired[0].1);
        assert_eq!(r.int(), Some(1));
        assert_eq!(r.str().as_deref(), Some("minecraft:item"));
        let _ = (r.double(), r.double(), r.double());
        assert_eq!(r.item().map(|s| s.count), Some(3));
        assert_eq!(r.int(), Some(2));
        fake::clear_answers();
        assert!(try_merge(&mut a, &mut b, &mut fx));
        assert_eq!(b.item().unwrap().stack.count, 8);
        fake::fired();
    }

    #[test]
    fn a_cancelled_despawn_starts_the_item_life_over() {
        use crate::plugin_hooks::{CANCELLED, fake};
        fake::listen();
        fake::answer(ids::ITEM_DESPAWN, vec![CANCELLED]);
        let w = TestWorld::default();
        let mut fx = Vec::new();
        let mut e: Entity<()> = crate::entity::spawned(new_item(
            4,
            Vec3::new(0.5, 0.0, 0.5),
            beef(2),
            Some(Vec3::ZERO),
            0,
            Rng::new(1),
        ));
        e.item_mut().unwrap().age = LIFETIME - 1;
        e.tick_item(&w, &mut fx);
        assert!(!e.removed);
        assert_eq!(e.item().unwrap().age, 0);
        let fired = fake::fired();
        assert_eq!(fired.len(), 1);
        assert_eq!(fired[0].0, ids::ITEM_DESPAWN);
        let mut r = fake::read(&fired[0].1);
        assert_eq!(r.int(), Some(4));
        fake::clear_answers();
        e.item_mut().unwrap().age = LIFETIME - 1;
        e.tick_item(&w, &mut fx);
        assert!(e.removed);
        fake::fired();
    }

    #[test]
    fn a_cancelled_mob_drop_spawns_nothing() {
        use crate::plugin_hooks::{CANCELLED, fake};
        fake::listen();
        fake::answer(ids::MOB_ITEM, vec![CANCELLED]);
        let chicken = entities::by_name("minecraft:chicken").unwrap();
        let hen: Entity<()> = crate::entity::spawned(
            crate::mob::new_mob(9, chicken, Vec3::ZERO, Rng::new(1)).unwrap(),
        );
        let mut fx = Vec::new();
        hen.drop_by(
            new_item(0, Vec3::ZERO, beef(1), None, 10, Rng::new(2)),
            &mut fx,
        );
        assert!(fx.is_empty());
        let fired = fake::fired();
        let mut r = fake::read(&fired[0].1);
        assert_eq!(r.int(), Some(DROP));
        assert_eq!(r.int(), Some(9));
        fake::clear_answers();
        hen.drop_by(
            new_item(0, Vec3::ZERO, beef(1), None, 10, Rng::new(2)),
            &mut fx,
        );
        assert!(matches!(fx.as_slice(), [Effect::Spawn(_)]));
        fake::fired();
    }

    #[test]
    fn inventory_fills_stacks_then_free_slots() {
        let mut inv = Inventory::default();
        inv.slots[3] = beef(60);
        let mut s = beef(10);
        let changed = inv.add(&mut s, false);
        assert_eq!(s.count, 0);
        assert_eq!(inv.slots[3].count, 64);
        assert_eq!(inv.slots[0].count, 6);
        assert_eq!(changed, vec![3, 0]);
        for i in 0..36 {
            inv.slots[i] = beef(64);
        }
        let mut s = beef(1);
        assert!(inv.add(&mut s, false).is_empty());
        assert_eq!(s.count, 1);
        inv.add(&mut s, true);
        assert_eq!(s.count, 0, "creative consumes items that do not fit");
    }
}
