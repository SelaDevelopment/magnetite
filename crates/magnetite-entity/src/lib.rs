mod attributes;
pub mod birth;
mod block_predicate;
mod boat;
mod bobber;
pub mod body_hooks;
mod bubbles;
mod burning;
mod cart;
mod currents;
mod damage_source;
pub mod dealers;
pub mod dispense;
mod display;
pub mod drop_rules;
mod edge;
mod effect_fx;
pub mod enchant_fx;
pub mod enchant_values;
mod entity;
pub mod entity_events;
pub mod entity_hooks;
mod entity_slots;
mod ext;
mod eye;
mod fall;
mod falling;
mod fireball;
mod firework;
pub mod fresh;
pub mod gameevent;
mod gone;
mod hanging;
mod hit;
mod honey;
mod item;
mod item_components;
mod item_entity;
pub mod item_fn;
pub mod item_info;
pub mod item_names;
mod item_nbt;
mod item_spawner;
pub mod item_sub;
mod landing;
mod leash;
pub mod life_events;
pub mod loot;
mod loot_entity;
pub mod loot_fill;
pub mod loot_refill;
mod math;
mod meta;
mod missile;
pub mod mob;
pub mod mob_hooks;
pub mod nbt;
mod orb;
pub mod own;
mod owner;
mod passing;
mod physics;
pub mod player_hooks;
pub mod plugin_hooks;
mod potion;
pub mod pre_spawn;
pub mod projectile_hooks;
pub mod push;
mod ray;
pub mod reading;
mod ride;
mod seqlock;
pub mod shift;
mod sight;
pub mod size;
pub mod slot_source;
mod sound;
mod stand;
pub mod standing;
mod strike;
mod thing;
pub mod vehicle_events;
pub mod void_damage;
mod walls;
mod way;
mod wear;
pub mod work_hooks;

pub use attributes::{
    ADD_MULTIPLIED_BASE, ADD_MULTIPLIED_TOTAL, ADD_VALUE, Attribute, Attributes, Modifier,
    attribute_id, player_default,
};
pub use boat::{BoatApi, BoatData, BoatStatus, new_boat};
pub use bobber::{Angler, BobberData, BobberState, FishingApi, Hooked, Reel, new_bobber};
pub use bubbles::Column;
pub use cart::{CartApi, CartData, CartKind, new_minecart};
pub use damage_source::{HitNote, hit_cause};
pub use display::decompose as display_decompose;
pub use edge::Edges;
pub use effect_fx::{
    added_sound, effect_color, effect_modifier_id, effect_modifiers, effect_particle,
    effect_particles, mix_effects,
};
pub use entity::ContainerFacts;
pub use entity::ExplosionInteraction;
pub use entity::HitLanded;
pub use entity::ItemHit;
pub use entity::LeashSave;
pub use entity::{
    Body, DamageSource, Deed, Effect, Entity, Explosion, Fights, GameOp, HurtFacts, HurtHooks,
    Kill, Level, NearEntity, NearPlayer, PLAYER_ATTACK_RANGE, Pilot, PoiHit, RaidFacts,
    RaiderFacts, SeenItem, Shooter, Sleeper, TArg, entity_rng, fix_entity_rng, is_living_kind,
    player_type, set_hurt_hooks, spawned, unspawned,
};
pub use entity_slots::{PartySlots, SlotSnapshot, worn_slot};
pub use ext::Ext;
pub use eye::{EyeData, new_eye};
pub use fall::Fall;
pub use fireball::hittable as fireball_hittable;
pub use hit::{HitMath, HitParts, Plating, Share};
pub use loan::{Loan, apart, lend, set_lender};
pub use passing::{DeathCry, Passing, thorns_sound};
pub mod explore;
mod loan;
pub use block_predicate::partial_name;
pub use falling::state_tag as falling_state_tag;
pub use falling::{FallStep, FallingData, new_falling};
pub use firework::{FireworkData, flight_time, new_firework};
pub use gone::Gone;
pub use hanging::{
    FrameData, PaintingData, STEPS, frame_box, hangs_on, new_frame, new_knot, new_painting,
    painting_box, pick_painting,
};
pub use honey::hangs_at;
pub use item::{Inventory, ItemData, LIFETIME, new_item, pickup_area, try_merge};
pub use item_entity::{Trust, dress};
pub use item_info::Json;
pub use item_nbt::{
    component_from_nbt, component_to_nbt, default_components, item_from_nbt, item_to_nbt,
    known_item, profile_to_nbt, put_component, tag_to_json, text_from_tag, uuid_from_tag,
};
pub use landing::{Landing, landing};
pub use leash::{Holder, link_packet, quad_leash_holder};
pub use loot::{
    LootContext, SequenceHook, pack_loot_table, roll_loot, roll_loot_seeded, roll_with_sequence,
    set_pack_loot_tables, set_sequence_hook,
};
pub use loot_entity::is_raider;
pub use math::{Aabb, Axis, Rng, Vec3, mth};
pub use meta::Meta;
pub use missile::{
    BulletData, FangsData, Missile, ShotData, WindData, cushion_color, cushion_fits, new_cushion,
    new_fangs, new_llama_spit, new_shulker_bullet, new_wind_charge, throw_wind_charge,
};
pub use mob::nbt::saved_effect;
pub use mob::villager::Trading;
pub use mob::{
    Cradle, Mob, Species, breed_child, finish_breeding, load_visual_fire, new_mob, panda_gene,
    save_visual_fire,
};
pub use orb::{Award, ORB_LIFETIME, OrbData, OrbOrigin, OrbReason, new_orb, orb_value};
pub use physics::{
    BlockView, MoveResult, Shaper, clip_blocks, clip_blocks_for, clip_box, clip_entering,
    collect_boxes, collect_boxes_for, collide_with_shapes, move_box, move_box_for, shaped_boxes,
};
pub use potion::{
    CloudData, EffectApply, EffectSpec, PotionData, SplashHit, WIDEST_CLOUD, base_potion_effects,
    effect_acts, new_cloud, set_potion_table, throw_potion,
};
pub use ray::{Meeting, clip_shape, walk_cells};
pub use ride::VehicleOp;
pub use seqlock::{EntityPub, PubState};
pub use sight::{visibility_percent, worn_visibility};
pub use size::{Size, baby_size, player_size, pose};
pub use sound::{
    AMBIENT, BLOCKS, HOSTILE, NEUTRAL, PLAYERS, RECORDS, any_sound, packet_of, sound_id,
    sound_packet,
};
pub use stand::{StandUse, new_stand, slot_for_item};
pub use strike::Strike;
pub use thing::{
    Pickup, Thing, ThingApi, ThingKind, Throwable, aim_shot, new_fireball, new_static, new_tnt,
    set_thrown_item, shoot_arrow, throw_item, throw_item_along, thrown_item,
};
pub use way::{Leg, Way};
pub use wear::same_item;

use std::cell::UnsafeCell;
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::Arc;
use std::sync::atomic::{AtomicI32, Ordering};

/// One entity slot with private data and published state.
pub struct Slot<T> {
    data: UnsafeCell<Option<T>>,
    /// State any thread may read.
    pub published: EntityPub,
}

impl<T> Slot<T> {
    fn holding(data: Option<T>) -> Box<Self> {
        Box::new(Self {
            data: UnsafeCell::new(data),
            published: EntityPub::default(),
        })
    }
}

/// An entity that left its store and still stands at the same place in memory.
pub struct Taken<T>(Box<Slot<T>>);

// Safe because shared access only reads the entity.
unsafe impl<T: Sync> Sync for Taken<T> {}

impl<T> Taken<T> {
    /// Moves the entity out.
    pub fn into_inner(self) -> T {
        match self.0.data.into_inner() {
            Some(e) => e,
            None => unreachable!("a taken slot holds its entity"),
        }
    }
}

impl<T> From<T> for Taken<T> {
    fn from(e: T) -> Self {
        Self(Slot::holding(Some(e)))
    }
}

impl<T> std::ops::Deref for Taken<T> {
    type Target = T;

    fn deref(&self) -> &T {
        // Safe because changes need the only borrow.
        match unsafe { &*self.0.data.get() } {
            Some(e) => e,
            None => unreachable!("a taken slot holds its entity"),
        }
    }
}

impl<T> std::ops::DerefMut for Taken<T> {
    fn deref_mut(&mut self) -> &mut T {
        match self.0.data.get_mut() {
            Some(e) => e,
            None => unreachable!("a taken slot holds its entity"),
        }
    }
}

/// Fast hasher for small integer keys such as entity ids and chunk positions.
#[derive(Default)]
pub struct IdHasher(u64);

const SEED: u64 = 0x517c_c1b7_2722_0a95;

impl IdHasher {
    fn add(&mut self, v: u64) {
        self.0 = (self.0.rotate_left(5) ^ v).wrapping_mul(SEED);
    }
}

impl Hasher for IdHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        let (words, rest) = bytes.as_chunks::<8>();
        for w in words {
            self.add(u64::from_le_bytes(*w));
        }
        for &b in rest {
            self.add(b as u64);
        }
    }

    fn write_i32(&mut self, v: i32) {
        self.add(v as u32 as u64);
    }

    fn write_u32(&mut self, v: u32) {
        self.add(v as u64);
    }

    fn write_u64(&mut self, v: u64) {
        self.add(v);
    }
}

/// Hasher builder for small integer keys.
pub type IdBuild = BuildHasherDefault<IdHasher>;

type IdMap = HashMap<i32, u32, IdBuild>;

/// Entity storage keyed by network id with reused slots. Changes only between stages.
pub struct Store<T> {
    // Boxed so an entity stays in place while others join.
    slots: Vec<Box<Slot<T>>>,
    free: Vec<u32>,
    index: IdMap,
    next_id: Arc<AtomicI32>,
    // Counts the entities that joined.
    joined: u64,
    // Entities others may stand on.
    solid: Vec<i32>,
}

// True for the types others may stand on.
fn may_be_solid(kind: u32) -> bool {
    let name = entity::kind_name(kind);
    let boat = name.ends_with("_boat") || name.ends_with("_raft");
    boat || matches!(name, "minecraft:shulker" | "minecraft:happy_ghast")
}

// Safe because slot data is only touched under the entity chunk lease and state is atomic.
unsafe impl<T: Send> Sync for Store<T> {}

/// Takes the next network id of a counter for an entity of a kind.
pub fn take_id(counter: &AtomicI32, kind: &str) -> i32 {
    // Clients number the parts of a dragon after the dragon.
    let parts = if kind.trim_start_matches("minecraft:") == "ender_dragon" {
        mob::PARTS as i32
    } else {
        0
    };
    counter.fetch_add(1 + parts, Ordering::Relaxed)
}

impl<T> Default for Store<T> {
    fn default() -> Self {
        Self {
            slots: Vec::new(),
            free: Vec::new(),
            index: IdMap::default(),
            next_id: Arc::new(AtomicI32::new(1)),
            joined: 0,
            solid: Vec::new(),
        }
    }
}

impl<T> Store<T> {
    /// Reserves a fresh network id.
    pub fn reserve_id(&self) -> i32 {
        self.next_id.fetch_add(1, Ordering::Relaxed)
    }

    /// Reserves the network id of a new entity of a kind.
    pub fn reserve_for(&self, kind: &str) -> i32 {
        take_id(&self.next_id, kind)
    }

    /// The id counter.
    pub fn id_source(&self) -> Arc<AtomicI32> {
        self.next_id.clone()
    }

    /// Adds an entity and returns its network id.
    pub fn insert(&mut self, value: T, state: PubState) -> i32 {
        let id = self.reserve_id();
        self.insert_with_id(id, value, state);
        id
    }

    /// Adds an entity under a reserved id.
    pub fn insert_with_id(&mut self, id: i32, value: T, state: PubState) {
        self.lodge(id, value, state);
        self.joined += 1;
    }

    /// Puts an entity under its id for a moment without counting it.
    pub fn lodge(&mut self, id: i32, value: T, state: PubState) {
        assert!(!self.index.contains_key(&id), "entity id {id} in use");
        let slot = match self.free.pop() {
            Some(s) => s,
            None => {
                self.slots.push(Slot::holding(None));
                (self.slots.len() - 1) as u32
            }
        };
        let s = &mut self.slots[slot as usize];
        *s.data.get_mut() = Some(value);
        s.published.publish(&state);
        self.index.insert(id, slot);
        if may_be_solid(state.kind) {
            self.solid.push(id);
        }
    }

    /// Boats and others that may stop a move.
    pub fn solid(&self) -> &[i32] {
        &self.solid
    }

    /// How many entities joined so far.
    pub fn joined(&self) -> u64 {
        self.joined
    }

    /// Removes an entity without moving it in memory.
    pub fn remove(&mut self, id: i32) -> Option<Taken<T>> {
        let slot = self.index.remove(&id)?;
        self.solid.retain(|s| *s != id);
        self.free.push(slot);
        let mut old = std::mem::replace(&mut self.slots[slot as usize], Slot::holding(None));
        old.data.get_mut().is_some().then(|| Taken(old))
    }

    fn slot(&self, id: i32) -> Option<&Slot<T>> {
        self.index.get(&id).map(|&s| &*self.slots[s as usize])
    }

    /// Exclusive access through a unique borrow.
    pub fn get_mut(&mut self, id: i32) -> Option<&mut T> {
        let s = *self.index.get(&id)?;
        self.slots[s as usize].data.get_mut().as_mut()
    }

    /// Exclusive access to two entities at once.
    pub fn get_pair(&mut self, a: i32, b: i32) -> Option<(&mut T, &mut T)> {
        let at = |id| self.index.get(&id).map(|s| *s as usize);
        let (a, b) = (at(a)?, at(b)?);
        let [a, b] = self.slots.get_disjoint_mut([a, b]).ok()?;
        Some((a.data.get_mut().as_mut()?, b.data.get_mut().as_mut()?))
    }

    /// # Safety
    #[allow(clippy::mut_from_ref)]
    pub unsafe fn get_unchecked(&self, id: i32) -> Option<&mut T> {
        // Exclusive access through a shared borrow.
        unsafe { (&mut *self.slot(id)?.data.get()).as_mut() }
    }

    /// # Safety
    pub unsafe fn get_shared(&self, id: i32) -> Option<&T> {
        // Shared access through a shared borrow.
        unsafe { (&*self.slot(id)?.data.get()).as_ref() }
    }

    /// Shared access while nothing mutates entities.
    pub fn get(&mut self, id: i32) -> Option<&T> {
        self.get_mut(id).map(|v| &*v)
    }

    /// Published state of an entity.
    pub fn published(&self, id: i32) -> Option<&EntityPub> {
        self.slot(id).map(|s| &s.published)
    }

    /// True if the id names a live entity.
    pub fn contains(&self, id: i32) -> bool {
        self.index.contains_key(&id)
    }

    /// Number of live entities.
    pub fn len(&self) -> usize {
        self.index.len()
    }

    /// True if no entity is stored.
    pub fn is_empty(&self) -> bool {
        self.index.is_empty()
    }

    /// Ids of live entities in ascending order.
    pub fn ids(&self) -> Vec<i32> {
        let mut ids: Vec<i32> = self.index.keys().copied().collect();
        ids.sort_unstable();
        ids
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_never_reused_and_slots_are() {
        let mut s: Store<u32> = Store::default();
        let a = s.insert(1, PubState::default());
        let b = s.insert(2, PubState::default());
        assert_eq!(s.remove(a).map(Taken::into_inner), Some(1));
        let c = s.insert(3, PubState::default());
        assert!(c > b && c != a);
        assert_eq!(s.slots.len(), 2);
        assert_eq!(s.get(c), Some(&3));
        assert!(s.get(a).is_none() && s.published(a).is_none());
        assert_eq!(s.ids(), vec![b, c]);
        let r = s.reserve_id();
        s.insert_with_id(r, 9, PubState::default());
        assert_eq!(s.len(), 3);
    }

    #[test]
    fn a_removed_entity_stays_in_place_while_others_join() {
        let mut s: Store<String> = Store::default();
        let a = s.insert("first".into(), PubState::default());
        let at = std::ptr::from_ref(s.get(a).expect("an entity"));
        let mut gone = s.remove(a).expect("an entity");
        let b = s.insert("second".into(), PubState::default());
        assert!(std::ptr::eq(&raw const *gone, at));
        gone.push('!');
        assert_eq!(
            (gone.as_str(), s.get(b)),
            ("first!", Some(&"second".to_owned()))
        );
    }
}
