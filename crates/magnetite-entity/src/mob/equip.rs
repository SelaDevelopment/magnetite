// Mob equipment, spawn gear by difficulty, armor, drops and picking up items.

use crate::attributes::{ADD_MULTIPLIED_BASE, ADD_MULTIPLIED_TOTAL, ADD_VALUE, Modifier};
use crate::enchant_fx;
use crate::entity::{Effect, Entity};
use crate::gameevent::GameEvent;
use crate::item_fn::{FnEnv, apply};
use crate::item_info;
use crate::item_nbt::{item_from_nbt, item_to_nbt};
use crate::math::Rng;
use crate::plugin_hooks as hooks;
use magnetite_data::registries::ITEM;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::SetEquipment;
use magnetite_protocol::types::{
    BannerLayer, ComponentValue, Holder, ItemStack, TooltipDisplay, TypedComponent, VarInt,
};
use magnetite_text::Component;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Main hand slot.
pub const MAINHAND: usize = 0;
/// Offhand slot.
pub const OFFHAND: usize = 1;
/// Boots slot.
pub const FEET: usize = 2;
/// Leggings slot.
pub const LEGS: usize = 3;
/// Chestplate slot.
pub const CHEST: usize = 4;
/// Helmet slot.
pub const HEAD: usize = 5;
/// True on the day zombies and skeletons wear pumpkins.
static HALLOWEEN: AtomicBool = AtomicBool::new(false);

/// Tells whether today is the last day of October.
pub fn set_halloween(on: bool) {
    HALLOWEEN.store(on, Ordering::Relaxed);
}

/// Animal armor slot for horse armor, llama carpets and harnesses.
pub const BODY: usize = 6;
/// Numbered like the network.
pub const SADDLE: usize = 7;
const NAMES: [&str; 8] = [
    "mainhand", "offhand", "feet", "legs", "chest", "head", "body", "saddle",
];
const DEFAULT_DROP: f32 = 0.085;

// Name of an equipment slot in item components.
fn slot_name(slot: usize) -> &'static str {
    NAMES.get(slot).copied().unwrap_or("")
}

/// Rarity id of uncommon items.
const UNCOMMON: i32 = 1;

/// What a mob wears and holds.
#[derive(Debug, Clone)]
pub struct Equipment {
    /// Stacks by slot.
    pub slots: [ItemStack; 6],
    /// Chance of each slot to drop when killed by a player.
    pub drop: [f32; 8],
    /// Saddle of a rideable animal.
    pub saddle: ItemStack,
    /// Animal armor.
    pub body: ItemStack,
    /// The last packet carried body armor.
    sent_body: bool,
    /// The last packet carried a saddle.
    sent_saddle: bool,
    /// Picks up items it wants.
    pub pickup: bool,
    /// Spawn gear was decided.
    pub done: bool,
    /// A slot changed since the enchantment effects last looked.
    pub worn_changed: bool,
    /// A slot changed since the attributes last followed the gear.
    stale: bool,
    /// Attribute modifiers of the gear.
    mods: Vec<(String, Modifier)>,
    /// Enchantment effects of the gear.
    pub worn: Option<Box<crate::enchant_fx::MobWorn>>,
    dirty: bool,
    /// What shearing this mob gives once it has converted.
    pub shorn: Option<Vec<ItemStack>>,
    /// The gear plugins last heard of.
    told: Option<Box<[ItemStack; 8]>>,
    // Slot changes listeners have not heard of.
    unheard: Vec<GameEvent>,
    packet: Option<Arc<Vec<u8>>>,
}

impl Default for Equipment {
    fn default() -> Self {
        Self {
            slots: std::array::from_fn(|_| ItemStack::empty()),
            drop: [DEFAULT_DROP; 8],
            saddle: ItemStack::empty(),
            sent_saddle: false,
            body: ItemStack::empty(),
            sent_body: false,
            pickup: false,
            done: false,
            worn_changed: false,
            stale: false,
            mods: Vec::new(),
            worn: None,
            dirty: false,
            told: None,
            unheard: Vec::new(),
            shorn: None,
            packet: None,
        }
    }
}

impl Equipment {
    /// The empty gear of a fresh mob.
    pub(super) fn of(name: &str) -> Self {
        Self {
            pickup: super::pickup::always_picks_up(name),
            ..Self::default()
        }
    }
}

// Each piece of golden armor comes one time in ten.
fn piglin_armor(r: &mut Rng) -> Vec<(usize, ItemStack)> {
    let pieces = [
        (HEAD, "golden_helmet"),
        (CHEST, "golden_chestplate"),
        (LEGS, "golden_leggings"),
        (FEET, "golden_boots"),
    ];
    let mut out = Vec::new();
    for (slot, name) in pieces {
        if r.next_float() < 0.1 {
            out.push((slot, stack(name)));
        }
    }
    out
}

/// The ominous banner raid and patrol captains wear.
pub fn ominous_banner() -> ItemStack {
    let mut s = stack("white_banner");
    let reg = magnetite_data::network::registry("minecraft:banner_pattern");
    let (Some(reg), Some(kind)) = (
        reg,
        magnetite_data::registries::DATA_COMPONENT_TYPE.id("banner_patterns"),
    ) else {
        return s;
    };
    // Pattern name and dye color id.
    let layers: Vec<BannerLayer> = [
        ("rhombus", 9),
        ("stripe_bottom", 8),
        ("stripe_center", 7),
        ("border", 8),
        ("stripe_middle", 15),
        ("half_horizontal", 8),
        ("circle", 8),
        ("border", 15),
    ]
    .iter()
    .filter_map(|(n, c)| {
        reg.id_of(&format!("minecraft:{n}")).map(|id| BannerLayer {
            pattern: Holder::Reference(id as i32),
            color: *c,
        })
    })
    .collect();
    let mut add = |name: &str, value| {
        if let Some(id) = magnetite_data::registries::DATA_COMPONENT_TYPE.id(name) {
            s.components.added.push(TypedComponent {
                kind: id as i32,
                value,
            });
        }
    };
    add("banner_patterns", ComponentValue::BannerLayers(layers));
    let tip = TooltipDisplay {
        hidden: vec![VarInt(kind as i32)],
        ..TooltipDisplay::default()
    };
    add("tooltip_display", ComponentValue::TooltipDisplay(tip));
    let name = Component::translate("block.minecraft.ominous_banner", Vec::new());
    add("item_name", ComponentValue::Text(name));
    add("rarity", ComponentValue::VarInt(UNCOMMON));
    s
}

/// True for the ominous banner.
pub fn is_ominous_banner(s: &ItemStack) -> bool {
    let b = ominous_banner();
    let same = |a: &TypedComponent| b.components.added.contains(a);
    s.item == b.item
        && s.count == 1
        && s.components.removed.is_empty()
        && s.components.added.len() == b.components.added.len()
        && s.components.added.iter().all(same)
}

fn stack(name: &str) -> ItemStack {
    ITEM.id(name)
        .map_or_else(ItemStack::empty, |i| ItemStack::new(i as i32, 1))
}

// What a fox found before it spawned.
fn fox_find(odds: f32, foot: bool) -> &'static str {
    match odds {
        o if o < 0.05 => "emerald",
        o if o < 0.2 => "egg",
        o if o < 0.4 && foot => "rabbit_foot",
        o if o < 0.4 => "rabbit_hide",
        o if o < 0.6 => "wheat",
        o if o < 0.8 => "leather",
        _ => "feather",
    }
}

// Armor of a population type.
fn armor_item(slot: usize, kind: i32) -> Option<ItemStack> {
    let mat = [
        "leather",
        "copper",
        "golden",
        "chainmail",
        "iron",
        "diamond",
    ]
    .get(kind as usize)?;
    let piece = match slot {
        HEAD => "helmet",
        CHEST => "chestplate",
        LEGS => "leggings",
        FEET => "boots",
        _ => return None,
    };
    Some(stack(&format!("{mat}_{piece}")))
}

// Rolls numbers for item functions.
struct Rolls<'r>(&'r mut Rng);

impl FnEnv for Rolls<'_> {
    fn next_float(&mut self) -> f32 {
        self.0.next_float()
    }
    fn next_int(&mut self, bound: i32) -> i32 {
        self.0.next_int(bound.max(1))
    }
    fn number(&mut self, v: &serde_json::Value) -> f64 {
        v.as_f64().unwrap_or(0.0)
    }
    fn condition(&mut self, _c: &serde_json::Value) -> bool {
        true
    }
}

/// Enchants a piece of gear a mob spawns with.
pub fn enchant_spawn_gear(stack: &mut ItemStack, special: f32, rng: &mut Rng) {
    if stack.is_empty() {
        return;
    }
    let span = (special * 17.0) as i32;
    let cost = 5 + rng.next_int(span + 1);
    let mut tag = item_to_nbt(stack);
    if let Some(Tag::Compound(c)) = tag.get_mut("components") {
        c.shift_remove("minecraft:enchantments");
    }
    let f = serde_json::json!({
        "function": "minecraft:enchant_with_levels",
        "levels": cost,
        "options": "#minecraft:on_mob_spawn_equipment"
    });
    apply(&mut Rolls(rng), &f, &mut tag);
    if let Some(s) = item_from_nbt(&tag) {
        *stack = s;
    }
}

// Gives a crossbow piercing when it has none.
fn pierce(bow: &mut ItemStack, rng: &mut Rng) {
    if item_info::enchantment_level(bow, "piercing") > 0 {
        return;
    }
    let mut tag = item_to_nbt(bow);
    let f = serde_json::json!({
        "function": "minecraft:set_enchantments",
        "enchantments": {"minecraft:piercing": 1},
        "add": true
    });
    apply(&mut Rolls(rng), &f, &mut tag);
    if let Some(s) = item_from_nbt(&tag) {
        *bow = s;
    }
}

// True for mobs whose spawn gear may be enchanted.
fn enchants_gear(name: &str) -> bool {
    matches!(
        name,
        "zombie"
            | "husk"
            | "zombie_villager"
            | "drowned"
            | "zombified_piglin"
            | "skeleton"
            | "stray"
            | "bogged"
            | "parched"
            | "vex"
            | "vindicator"
            | "pillager"
            | "piglin"
    )
}

impl<P> Entity<P> {
    /// Sets an equipment slot and marks it for the trackers.
    pub fn set_equipment(&mut self, slot: usize, item: ItemStack) {
        let settled = self.age > 0;
        if let Some(m) = self.mob_mut() {
            let here = match slot {
                0..6 => &mut m.x.equip.slots[slot],
                SADDLE => &mut m.x.equip.saddle,
                BODY => &mut m.x.equip.body,
                _ => return,
            };
            let old = std::mem::replace(here, item);
            let same = old.is_empty() && here.is_empty() || old.item == here.item;
            if settled && !same {
                let event = crate::wear::event_of(here);
                m.x.equip.unheard.push(event);
            }
            m.x.equip.dirty = true;
            m.x.equip.worn_changed = true;
            m.x.equip.stale = true;
        }
    }

    /// Sets what is left of a stack that wore down or was used up.
    pub fn leave_equipment(&mut self, slot: usize, left: ItemStack) {
        let heard = self.mob().map_or(0, |m| m.x.equip.unheard.len());
        self.set_equipment(slot, left);
        if let Some(m) = self.mob_mut() {
            m.x.equip.unheard.truncate(heard);
        }
    }

    /// Tells listeners about the slots that changed.
    pub(crate) fn sound_out_equipment(&mut self, fx: &mut Vec<Effect>) {
        let Some(m) = self.mob_mut() else {
            return;
        };
        if m.x.equip.unheard.is_empty() {
            return;
        }
        for event in std::mem::take(&mut m.x.equip.unheard) {
            self.game_event(event, fx);
        }
    }

    /// Stack in an equipment slot.
    pub fn equipment(&self, slot: usize) -> ItemStack {
        if let Some(stack) = self.stand_item(slot) {
            return stack;
        }
        self.mob()
            .and_then(|m| {
                if slot == SADDLE {
                    Some(m.x.equip.saddle.clone())
                } else if slot == BODY {
                    Some(m.x.equip.body.clone())
                } else {
                    m.x.equip.slots.get(slot).cloned()
                }
            })
            .unwrap_or_else(ItemStack::empty)
    }

    // The equipment plugins were last told about.
    fn told_equipment(&mut self) -> Option<&mut Option<Box<[ItemStack; 8]>>> {
        if self.stand().is_some() {
            return self.stand_mut().map(|s| &mut s.told);
        }
        self.mob_mut().map(|m| &mut m.x.equip.told)
    }

    /// Tells plugins which equipment changed since the last call.
    pub(crate) fn tell_equipment(&mut self) {
        if !hooks::listening(hooks::ids::EQUIPMENT) {
            return;
        }
        let now: [ItemStack; 8] = std::array::from_fn(|slot| self.equipment(slot));
        // Gear of an entity that just appeared is new.
        let fresh = self.age <= 1;
        let (id, name, pos) = (self.id, self.kind.name, self.pos.to_array());
        let Some(told) = self.told_equipment() else {
            return;
        };
        if told.as_deref() == Some(&now) {
            return;
        }
        let old = match told.take() {
            Some(old) => Some(*old),
            None => fresh.then(|| std::array::from_fn(|_| ItemStack::empty())),
        };
        if let Some(old) = old {
            hooks::equipment_changed(id, name, pos, &old, &now);
        }
        *told = Some(Box::new(now));
    }

    /// Equipment packet for trackers and whether it changed since the last call.
    pub fn equipment_packet(&mut self) -> (Option<Arc<Vec<u8>>>, bool) {
        let id = self.id;
        let Some(m) = self.mob_mut() else {
            return (None, false);
        };
        let eq = &mut m.x.equip;
        if eq.dirty || eq.packet.is_none() {
            let any = eq.slots.iter().any(|s| !s.is_empty())
                || !eq.saddle.is_empty()
                || !eq.body.is_empty();
            eq.packet = (any || eq.dirty).then(|| {
                let mut slots: Vec<(u8, ItemStack)> = eq
                    .slots
                    .iter()
                    .enumerate()
                    .map(|(i, s)| (i as u8, s.clone()))
                    .collect();
                if !eq.body.is_empty() || eq.sent_body {
                    slots.push((BODY as u8, eq.body.clone()));
                }
                if !eq.saddle.is_empty() || eq.sent_saddle {
                    slots.push((SADDLE as u8, eq.saddle.clone()));
                }
                Arc::new(
                    SetEquipment {
                        entity_id: id,
                        slots,
                    }
                    .to_bytes(),
                )
            });
            eq.sent_saddle = !eq.saddle.is_empty();
            eq.sent_body = !eq.body.is_empty();
            let changed = std::mem::take(&mut eq.dirty);
            return (eq.packet.clone(), changed);
        }
        (eq.packet.clone(), false)
    }

    // Puts a pumpkin on a bare head now and then.
    fn wear_pumpkin(&mut self) {
        if !self.equipment(HEAD).is_empty() || self.rng.next_float() >= 0.25 {
            return;
        }
        let lit = self.rng.next_float() < 0.1;
        let pumpkin = if lit {
            "jack_o_lantern"
        } else {
            "carved_pumpkin"
        };
        self.set_equipment(HEAD, stack(pumpkin));
        if let Some(m) = self.mob_mut() {
            m.x.equip.drop[HEAD] = 0.0;
        }
    }

    /// Decides the spawn gear of a mob.
    pub fn finalize_equipment(&mut self, difficulty: u8, special: f32) {
        let baby = self.is_young();
        let Some(m) = self.mob_mut() else {
            return;
        };
        if m.x.equip.done {
            return;
        }
        m.x.equip.done = true;
        let name = m.x.name;
        let r = &mut self.rng;
        let mut put: Vec<(usize, ItemStack)> = Vec::new();
        let armored = matches!(
            name,
            "zombie" | "husk" | "zombie_villager" | "skeleton" | "stray" | "bogged" | "parched"
        );
        if armored && r.next_float() < 0.15 * special {
            let mut kind = r.next_int(3);
            for _ in 0..3 {
                if r.next_float() < 0.1087 {
                    kind += 1;
                }
            }
            let partial = if difficulty >= 3 { 0.1 } else { 0.25 };
            let mut first = true;
            for slot in [HEAD, CHEST, LEGS, FEET] {
                if !first && r.next_float() < partial {
                    break;
                }
                first = false;
                if let Some(a) = armor_item(slot, kind) {
                    put.push((slot, a));
                }
            }
        }
        match name {
            "zombie" | "husk" | "zombie_villager"
                if r.next_float() < if difficulty >= 3 { 0.05 } else { 0.01 } =>
            {
                let w = match r.next_int(6) {
                    0 => "iron_sword",
                    1 => "iron_spear",
                    _ => "iron_shovel",
                };
                put.push((MAINHAND, stack(w)));
            }
            // A frostbite skips the armor roll.
            "frostbite" if r.next_float() > 0.75 => put.push((MAINHAND, stack("ice_ball"))),
            "drowned" if r.next_float() > 0.9 => {
                let w = if r.next_int(16) < 10 {
                    "trident"
                } else {
                    "fishing_rod"
                };
                put.push((MAINHAND, stack(w)));
            }
            "skeleton" | "stray" | "bogged" | "parched" | "illusioner" => {
                put.push((MAINHAND, stack("bow")));
            }
            "wither_skeleton" => put.push((MAINHAND, stack("stone_sword"))),
            "zombified_piglin" => {
                let w = if r.next_int(20) == 0 {
                    "golden_spear"
                } else {
                    "golden_sword"
                };
                put.push((MAINHAND, stack(w)));
            }
            "piglin" if !baby => {
                put.extend(piglin_armor(r));
                let w = if r.next_float() < 0.5 {
                    "crossbow"
                } else if r.next_int(10) == 0 {
                    "golden_spear"
                } else {
                    "golden_sword"
                };
                put.push((MAINHAND, stack(w)));
            }
            "fox" if r.next_float() < 0.2 => {
                let odds = r.next_float();
                let w = fox_find(odds, r.next_int(2) == 0);
                put.push((MAINHAND, stack(w)));
            }
            "piglin_brute" => put.push((MAINHAND, stack("golden_axe"))),
            "pillager" => put.push((MAINHAND, stack("crossbow"))),
            "vindicator" => put.push((MAINHAND, stack("iron_axe"))),
            "vex" => put.push((MAINHAND, stack("iron_sword"))),
            _ => {}
        }
        let picky = armored || super::nbt::ZOMBIES.contains(&name) || name == "wither_skeleton";
        let pickup = if picky {
            self.rng.next_float() < 0.55 * special
        } else {
            super::pickup::always_picks_up(name)
        };
        for (slot, mut item) in put {
            if enchants_gear(name) {
                let odds = if slot == MAINHAND { 0.25 } else { 0.5 };
                if self.rng.next_float() < odds * special {
                    enchant_spawn_gear(&mut item, special, &mut self.rng);
                }
            }
            // A few pillagers come with a piercing crossbow.
            if name == "pillager" && self.rng.next_int(300) == 0 {
                pierce(&mut item, &mut self.rng);
            }
            self.set_equipment(slot, item);
        }
        if picky && HALLOWEEN.load(Ordering::Relaxed) {
            self.wear_pumpkin();
        }
        if super::village_walk::may_break_doors(name) && self.rng.next_float() < special * 0.1 {
            self.set_breaks_doors(true);
        }
        if let Some(m) = self.mob_mut() {
            m.x.equip.pickup = pickup;
            // The sword of a vex never drops.
            if name == "vex" {
                m.x.equip.drop[MAINHAND] = 0.0;
            }
        }
        self.finalize_raider();
        self.spawn_bonuses(special);
    }

    // Rolls what makes a mob a bit stronger than others of its type.
    fn spawn_bonuses(&mut self, special: f32) {
        let bonus = |id: &str, amount: f64, op: u8| Modifier {
            id: format!("minecraft:{id}"),
            amount,
            op,
        };
        // Cave spiders roll nothing.
        if self.kind.name != "minecraft:cave_spider" {
            let far = self.rng.triangle(0.0, 0.11485000000000001);
            let far = bonus("random_spawn_bonus", far, ADD_MULTIPLIED_BASE);
            self.add_mob_permanent_modifier("follow_range", far);
        }
        if self.kind.name == "minecraft:wither_skeleton" {
            self.set_mob_attribute_base("attack_damage", 4.0);
        }
        if !super::nbt::ZOMBIES.contains(&self.m().x.name) {
            return;
        }
        if self.kind.name != "minecraft:zombified_piglin" {
            let chance = self.rng.next_double() * 0.10000000149011612;
            self.set_mob_attribute_base("spawn_reinforcements", chance);
        }
        let firm = self.rng.next_double() * 0.05000000074505806;
        let firm = bonus("random_spawn_bonus", firm, ADD_VALUE);
        self.add_mob_permanent_modifier("knockback_resistance", firm);
        let far = self.rng.next_double() * 1.5 * f64::from(special);
        if far > 1.0 {
            let far = bonus("zombie_random_spawn_bonus", far, ADD_MULTIPLIED_TOTAL);
            self.add_mob_permanent_modifier("follow_range", far);
        }
        if self.rng.next_float() < special * 0.05 {
            let calls = self.rng.next_double() * 0.25 + 0.5;
            let calls = bonus("leader_zombie_bonus", calls, ADD_VALUE);
            self.add_mob_permanent_modifier("spawn_reinforcements", calls);
            let tough = self.rng.next_double() * 3.0 + 1.0;
            let tough = bonus("leader_zombie_bonus", tough, ADD_MULTIPLIED_TOTAL);
            self.add_mob_permanent_modifier("max_health", tough);
            let full = self.m().max_health;
            self.set_health(full);
            self.set_breaks_doors(true);
        }
    }

    /// Decides the armor of a bastion piglin and enchants what it has.
    pub fn finalize_bastion_piglin(&mut self, special: f32) {
        for (slot, item) in piglin_armor(&mut self.rng) {
            self.set_equipment(slot, item);
        }
        for slot in [MAINHAND, FEET, LEGS, CHEST, HEAD] {
            let odds = if slot == MAINHAND { 0.25 } else { 0.5 };
            let mut item = self.equipment(slot);
            if !item.is_empty() && self.rng.next_float() < odds * special {
                enchant_spawn_gear(&mut item, special, &mut self.rng);
                self.set_equipment(slot, item);
            }
        }
        if let Some(m) = self.mob_mut() {
            m.x.equip.done = true;
            m.x.equip.pickup = true;
        }
        self.spawn_bonuses(special);
    }

    /// Brings the attributes in step with what the mob wears and holds.
    pub fn sync_gear(&mut self) {
        let Some(m) = self.mob_mut() else {
            return;
        };
        if !std::mem::take(&mut m.x.equip.stale) {
            return;
        }
        let old = std::mem::take(&mut m.x.equip.mods);
        let mut now = Vec::new();
        for slot in 0..=SADDLE {
            let stack = self.equipment(slot);
            let name = slot_name(slot);
            for md in item_info::attribute_modifiers(&stack) {
                if item_info::slot_matches(&md.slot, name)
                    && self.kind.attribute(&md.attribute).is_some()
                {
                    let (id, amount, op) = (md.id, md.amount, md.op);
                    now.push((md.attribute, Modifier { id, amount, op }));
                }
            }
        }
        for (attribute, m) in old.iter().filter(|m| !now.contains(m)) {
            self.remove_mob_modifier(attribute, &m.id);
        }
        for (attribute, m) in now.iter().filter(|m| !old.contains(m)) {
            self.add_mob_modifier(attribute, m.clone());
        }
        self.m().x.equip.mods = now;
    }

    /// Armor and toughness with the worn gear.
    pub fn armor_stats(&mut self) -> (f32, f32) {
        self.sync_gear();
        let value = |name| self.mob_attribute(name).map_or(0.0, |(_, v)| v as f32);
        (value("armor").floor(), value("armor_toughness"))
    }

    /// Drops worn gear on death by chance when a player killed the mob.
    pub(crate) fn drop_equipment(
        &mut self,
        by_player: bool,
        src: &crate::entity::DamageSource,
        out: &mut Vec<ItemStack>,
    ) -> Vec<usize> {
        let mut gone = Vec::new();
        for slot in 0..NAMES.len() {
            let mut stack = self.equipment(slot);
            let chance = self.m().x.equip.drop[slot];
            if stack.is_empty() || chance == 0.0 {
                continue;
            }
            let kept = chance > 1.0;
            if !(by_player || kept) || enchant_fx::has_component(&stack, "prevent_equipment_drop") {
                continue;
            }
            let chance = self.gear_drop_chance(src, chance);
            if self.rng.next_float() >= chance {
                continue;
            }
            // Gear a mob spawned with drops worn out.
            if !kept && enchant_fx::damageable(&stack) {
                let most = item_info::max_damage(&stack);
                let left = self.rng.next_int((most - 3).max(1));
                let left = self.rng.next_int(1 + left);
                enchant_fx::set_damage(&mut stack, most - left);
            }
            out.push(stack);
            gone.push(slot);
        }
        gone
    }
}

impl super::Mob {
    /// Writes the equipment in the vanilla format.
    pub fn save_equipment(&self, tag: &mut Compound) {
        let eq = &self.x.equip;
        let mut items = Compound::new();
        let mut drops = Compound::new();
        for (i, s) in eq.slots.iter().enumerate() {
            if !s.is_empty() {
                items.insert(NAMES[i].into(), Tag::Compound(item_to_nbt(s)));
            }
        }
        for (name, chance) in NAMES.iter().zip(eq.drop) {
            if chance != DEFAULT_DROP {
                drops.insert((*name).into(), Tag::Float(chance));
            }
        }
        if !eq.saddle.is_empty() {
            items.insert("saddle".into(), Tag::Compound(item_to_nbt(&eq.saddle)));
        }
        if !eq.body.is_empty() {
            items.insert("body".into(), Tag::Compound(item_to_nbt(&eq.body)));
        }
        if !items.is_empty() {
            tag.insert("equipment".into(), Tag::Compound(items));
        }
        if !drops.is_empty() {
            tag.insert("drop_chances".into(), Tag::Compound(drops));
        }
        tag.insert("CanPickUpLoot".into(), Tag::Byte(eq.pickup as i8));
    }

    /// Reads the equipment saved in the vanilla format.
    pub fn load_equipment(&mut self, tag: &Compound) {
        let eq = &mut self.x.equip;
        if let Some(Tag::Compound(items)) = tag.get("equipment") {
            for (here, n) in eq.slots.iter_mut().zip(NAMES) {
                if let Some(Tag::Compound(c)) = items.get(n)
                    && let Some(s) = item_from_nbt(c)
                {
                    *here = s;
                }
            }
            if let Some(Tag::Compound(c)) = items.get("saddle")
                && let Some(s) = item_from_nbt(c)
            {
                eq.saddle = s;
            }
            if let Some(Tag::Compound(c)) = items.get("body")
                && let Some(s) = item_from_nbt(c)
            {
                eq.body = s;
            }
        }
        if let Some(Tag::Compound(d)) = tag.get("drop_chances") {
            for (i, n) in NAMES.iter().enumerate() {
                if let Some(f) = d.get(*n).and_then(crate::nbt::finite32) {
                    eq.drop[i] = f;
                }
            }
        }
        if let Some(p) = tag.get("CanPickUpLoot").and_then(Tag::as_i64) {
            eq.pickup = p != 0;
        }
        // Pillagers loaded from a save always pick up.
        eq.pickup |= self.x.name == "pillager";
        eq.dirty = true;
        eq.worn_changed = true;
        eq.stale = true;
        eq.done = tag.contains_key("Health") || tag.contains_key("equipment");
    }
}

#[cfg(test)]
#[path = "equip_tests.rs"]
mod tests;
