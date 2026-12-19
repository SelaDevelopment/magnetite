// Item facts read from the vanilla default components.

use magnetite_data::registries::{DATA_COMPONENT_TYPE, ITEM};
use magnetite_protocol::types::{
    ComponentValue, ConsumeEffect, Equippable, HolderIdSet, ItemStack, PotionContents,
    TypedComponent,
};
use serde_json::Value;
use std::sync::OnceLock;

/// JSON value type used for component data.
pub type Json = Value;

fn cache() -> &'static Vec<OnceLock<Option<Value>>> {
    static C: OnceLock<Vec<OnceLock<Option<Value>>>> = OnceLock::new();
    C.get_or_init(|| (0..ITEM.len()).map(|_| OnceLock::new()).collect())
}

/// Registry name of an item without the namespace.
pub fn item_name(item: i32) -> &'static str {
    let n = ITEM.name(item.max(0) as u32).unwrap_or("minecraft:air");
    n.strip_prefix("minecraft:").unwrap_or(n)
}

/// Default components of an item as JSON.
pub fn defaults(item: i32) -> &'static Value {
    static EMPTY: OnceLock<Value> = OnceLock::new();
    let empty = EMPTY.get_or_init(|| Value::Object(Default::default()));
    let Some(slot) = cache().get(item.max(0) as usize) else {
        return empty;
    };
    slot.get_or_init(|| {
        let path = format!(
            "minecraft/components/item/{}.json",
            item_name(item).replace(':', "/")
        );
        let bytes = magnetite_data::files::report(&path)?;
        let v: Value = serde_json::from_slice(&bytes).ok()?;
        v.get("components").cloned()
    })
    .as_ref()
    .unwrap_or(empty)
}

fn component_id(name: &str) -> Option<i32> {
    DATA_COMPONENT_TYPE.id(name).map(|i| i as i32)
}

/// Patched component value of a stack.
pub fn patched<'a>(stack: &'a ItemStack, name: &str) -> Option<&'a ComponentValue> {
    let id = component_id(name)?;
    stack
        .components
        .added
        .iter()
        .find(|c| c.kind == id)
        .map(|c| &c.value)
}

/// True when the use effects of an item keep its uses quiet.
pub fn uses_quietly(stack: &ItemStack) -> bool {
    matches!(
        component(stack, "use_effects"),
        Some(ComponentValue::UseEffects(u)) if !u.interact_vibrations
    )
}

/// Component value of a stack with the defaults of its item.
pub fn component<'a>(stack: &'a ItemStack, name: &str) -> Option<&'a ComponentValue> {
    if let Some(value) = patched(stack, name) {
        return Some(value);
    }
    if stack.is_empty() || removed(stack, name) {
        return None;
    }
    let id = component_id(name)?;
    let defaults = crate::item_nbt::default_components(stack.item).iter();
    defaults.into_iter().find(|(k, _)| *k == id).map(|(_, v)| v)
}

/// True when a hit on its wearer wears a stack.
pub fn worn_by(stack: &ItemStack, src: &crate::entity::DamageSource) -> bool {
    equippable(stack).is_some_and(|e| e.damage_on_hurt) && !resists(stack, src)
}

/// True when an item repairs a stack.
pub fn repairs(stack: &ItemStack, with: i32) -> bool {
    match component(stack, "repairable") {
        Some(ComponentValue::HolderSet(HolderIdSet::Ids(ids))) => ids.contains(&with),
        Some(ComponentValue::HolderSet(HolderIdSet::Tag(tag))) => {
            crate::mob::sulfur::item_in_tag(tag.trim_start_matches('#'), with)
        }
        _ => false,
    }
}

/// The effects of a stack that saves its holder from death.
pub fn death_effects(stack: &ItemStack) -> Option<&[ConsumeEffect]> {
    match component(stack, "death_protection") {
        Some(ComponentValue::DeathProtection(effects)) => Some(effects),
        _ => None,
    }
}

/// What a stack leaves behind when it is used up.
pub fn remainder(stack: &ItemStack) -> Option<ItemStack> {
    match component(stack, "use_remainder") {
        Some(ComponentValue::ItemTemplate(t)) => Some(ItemStack {
            count: t.count,
            item: t.item,
            components: t.components.clone(),
        }),
        _ => None,
    }
}

/// True when a stack takes no harm from a kind of damage.
pub fn resists(stack: &ItemStack, src: &crate::entity::DamageSource) -> bool {
    match component(stack, "damage_resistant") {
        Some(ComponentValue::HolderSet(HolderIdSet::Tag(tag))) => src.is(tag),
        Some(ComponentValue::HolderSet(HolderIdSet::Ids(ids))) => ids.contains(&src.kind),
        _ => false,
    }
}

/// The potion contents an item carries.
pub fn potion_contents(item: &ItemStack) -> PotionContents {
    match patched(item, "potion_contents") {
        Some(ComponentValue::PotionContents(pc)) => pc.clone(),
        _ => PotionContents {
            potion: None,
            custom_color: None,
            custom_effects: Vec::new(),
            custom_name: None,
        },
    }
}

/// Replaces the potion contents of an item.
pub fn set_potion_contents(item: &mut ItemStack, pc: PotionContents) {
    let Some(kind) = component_id("potion_contents") else {
        return;
    };
    item.components.added.retain(|c| c.kind != kind);
    let empty = pc.potion.is_none()
        && pc.custom_color.is_none()
        && pc.custom_effects.is_empty()
        && pc.custom_name.is_none();
    if !empty {
        item.components.added.push(TypedComponent {
            kind,
            value: ComponentValue::PotionContents(pc),
        });
    }
}

pub(crate) fn removed(stack: &ItemStack, name: &str) -> bool {
    component_id(name).is_some_and(|id| stack.components.removed.contains(&id))
}

/// Default component JSON of a stack unless removed by the stack.
pub fn default_component(stack: &ItemStack, name: &str) -> Option<&'static Value> {
    if removed(stack, name) {
        return None;
    }
    defaults(stack.item).get(format!("minecraft:{name}"))
}

/// Dye colors in the order of their ids.
pub const DYES: [&str; 16] = [
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
];

/// Dye color id of a stack.
pub fn dye(stack: &ItemStack) -> Option<u8> {
    if stack.is_empty() {
        return None;
    }
    if let Some(ComponentValue::VarInt(n)) = patched(stack, "dye") {
        return u8::try_from(*n).ok().filter(|c| *c < 16);
    }
    let name = default_component(stack, "dye")?.as_str()?;
    DYES.iter().position(|d| *d == name).map(|c| c as u8)
}

/// Ticks.
pub type KineticCondition = (i32, f32, f32);

/// Charge settings of a spear.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Kinetic {
    /// Ticks before the same entity is hit again.
    pub cooldown: i32,
    /// Ticks of raising it before it hits.
    pub delay: i32,
    /// When it throws riders off.
    pub dismount: Option<KineticCondition>,
    /// When it knocks back.
    pub knockback: Option<KineticCondition>,
    /// When it deals damage.
    pub damage: Option<KineticCondition>,
    /// Damage per block a second of relative speed.
    pub multiplier: f32,
}

impl Kinetic {
    /// Ticks a charge can deal damage for.
    pub fn damage_ticks(&self) -> i32 {
        self.delay + self.damage.map_or(0, |(max, _, _)| max)
    }
}

/// Charge settings of a stack.
pub fn kinetic_weapon(item: &ItemStack) -> Option<Kinetic> {
    if let Some(ComponentValue::KineticWeapon(k)) = patched(item, "kinetic_weapon") {
        let c = |c: &Option<magnetite_protocol::types::KineticCondition>| {
            c.as_ref()
                .map(|c| (c.max_duration_ticks, c.min_speed, c.min_relative_speed))
        };
        return Some(Kinetic {
            cooldown: k.contact_cooldown_ticks,
            delay: k.delay_ticks,
            dismount: c(&k.dismount_conditions),
            knockback: c(&k.knockback_conditions),
            damage: c(&k.damage_conditions),
            multiplier: k.damage_multiplier,
        });
    }
    let v = default_component(item, "kinetic_weapon")?;
    let c = |k: &str| {
        let o = v.get(k)?;
        let f = |key: &str| o.get(key).and_then(Value::as_f64).unwrap_or(0.0) as f32;
        Some((
            o.get("max_duration_ticks").and_then(Value::as_i64)? as i32,
            f("min_speed"),
            f("min_relative_speed"),
        ))
    };
    let i = |k: &str, d: i64| v.get(k).and_then(Value::as_i64).unwrap_or(d) as i32;
    Some(Kinetic {
        cooldown: i("contact_cooldown_ticks", 10),
        delay: i("delay_ticks", 0),
        dismount: c("dismount_conditions"),
        knockback: c("knockback_conditions"),
        damage: c("damage_conditions"),
        multiplier: v
            .get("damage_multiplier")
            .and_then(Value::as_f64)
            .unwrap_or(1.0) as f32,
    })
}

/// Food values of an item.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Food {
    /// Food points.
    pub nutrition: i32,
    /// Saturation points.
    pub saturation: f32,
    /// Can be eaten when full.
    pub can_always_eat: bool,
}

/// Food component of a stack.
pub fn food(stack: &ItemStack) -> Option<Food> {
    if let Some(ComponentValue::Food(f)) = patched(stack, "food") {
        return Some(Food {
            nutrition: f.nutrition,
            saturation: f.saturation,
            can_always_eat: f.can_always_eat,
        });
    }
    let v = default_component(stack, "food")?;
    Some(Food {
        nutrition: v.get("nutrition")?.as_i64()? as i32,
        saturation: v.get("saturation")?.as_f64()? as f32,
        can_always_eat: v
            .get("can_always_eat")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    })
}

/// Equipment slot names in vanilla EquipmentSlot order.
pub(crate) const SLOTS: [&str; 8] = [
    "mainhand", "offhand", "feet", "legs", "chest", "head", "body", "saddle",
];

// Equipment slot names by their network number.
const WIRE_SLOTS: [&str; 8] = [
    "mainhand", "feet", "legs", "chest", "head", "offhand", "body", "saddle",
];

/// How a stack is worn.
pub fn equippable(stack: &ItemStack) -> Option<&Equippable> {
    match component(stack, "equippable") {
        Some(ComponentValue::Equippable(e)) => Some(e),
        _ => None,
    }
}

/// Equipment slot name an item is worn in.
pub fn equip_slot(stack: &ItemStack) -> Option<&'static str> {
    let slot = usize::try_from(equippable(stack)?.slot).ok()?;
    WIRE_SLOTS.get(slot).copied()
}

/// True when an entity type may wear a stack.
pub fn may_wear(stack: &ItemStack, kind: u32) -> bool {
    equippable(stack).is_some_and(|e| match &e.allowed_entities {
        None => true,
        Some(HolderIdSet::Tag(t)) => crate::ext::in_entity_tag(kind, t.trim_start_matches('#')),
        Some(HolderIdSet::Ids(ids)) => ids.contains(&(kind as i32)),
    })
}

/// One attribute modifier of an item with the slot group it applies in.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemModifier {
    /// Attribute name without namespace.
    pub attribute: String,
    /// Modifier id.
    pub id: String,
    pub amount: f64,
    /// Zero add.
    pub op: u8,
    /// Slot group name such as mainhand, head or armor.
    pub slot: String,
}

fn group_name(id: i32) -> &'static str {
    [
        "any", "mainhand", "offhand", "hand", "feet", "legs", "chest", "head", "armor", "body",
        "saddle",
    ]
    .get(id as usize)
    .copied()
    .unwrap_or("any")
}

/// Attribute modifiers of a stack.
pub fn attribute_modifiers(stack: &ItemStack) -> Vec<ItemModifier> {
    if let Some(ComponentValue::AttributeModifiers(list)) = patched(stack, "attribute_modifiers") {
        return list
            .iter()
            .map(|e| ItemModifier {
                attribute: magnetite_data::registries::ATTRIBUTE
                    .name(e.attribute as u32)
                    .unwrap_or("")
                    .trim_start_matches("minecraft:")
                    .to_owned(),
                id: e.id.clone(),
                amount: e.amount,
                op: e.operation as u8,
                slot: group_name(e.slot).to_owned(),
            })
            .collect();
    }
    let Some(Value::Array(list)) = default_component(stack, "attribute_modifiers") else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|m| {
            Some(ItemModifier {
                attribute: m
                    .get("type")?
                    .as_str()?
                    .trim_start_matches("minecraft:")
                    .to_owned(),
                id: m.get("id")?.as_str()?.to_owned(),
                amount: m.get("amount")?.as_f64()?,
                op: match m.get("operation")?.as_str()? {
                    "add_value" => 0,
                    "add_multiplied_base" => 1,
                    _ => 2,
                },
                slot: m
                    .get("slot")
                    .and_then(Value::as_str)
                    .unwrap_or("any")
                    .to_owned(),
            })
        })
        .collect()
}

/// True if a modifier slot group applies to a worn or held slot.
pub fn slot_matches(group: &str, slot: &str) -> bool {
    match group {
        "any" => true,
        "armor" => matches!(slot, "head" | "chest" | "legs" | "feet" | "body"),
        "hand" => matches!(slot, "mainhand" | "offhand"),
        g => g == slot,
    }
}

/// Enchantment names and levels of a stack.
pub fn enchantments(stack: &ItemStack) -> Vec<(String, i32)> {
    let Some(ComponentValue::Enchantments(list)) = patched(stack, "enchantments") else {
        return Vec::new();
    };
    let reg = magnetite_data::network::registry("minecraft:enchantment");
    list.iter()
        .filter_map(|e| {
            let id = &reg?.entries.get(e.enchantment as usize)?.id;
            Some((
                id.trim_start_matches("minecraft:").to_owned(),
                e.level.max(0),
            ))
        })
        .collect()
}

/// Level of one enchantment on a stack.
pub fn enchantment_level(stack: &ItemStack, name: &str) -> i32 {
    enchantments(stack)
        .into_iter()
        .find(|(n, _)| n == name)
        .map_or(0, |(_, l)| l)
}

/// Maximum durability of an item.
pub fn max_damage(stack: &ItemStack) -> i32 {
    if let Some(ComponentValue::VarInt(v)) = patched(stack, "max_damage") {
        return *v;
    }
    default_component(stack, "max_damage")
        .and_then(Value::as_i64)
        .unwrap_or(0) as i32
}

/// Current damage of a stack.
pub fn damage(stack: &ItemStack) -> i32 {
    match patched(stack, "damage") {
        Some(ComponentValue::VarInt(v)) => *v,
        _ => 0,
    }
}

/// Adds wear to a stack and returns true when the item broke. Unbreaking is applied.
pub fn hurt_and_break(
    stack: &mut ItemStack,
    amount: i32,
    roll: &mut dyn FnMut(i32) -> i32,
) -> bool {
    let max = max_damage(stack);
    if max <= 0 || amount <= 0 || patched(stack, "unbreakable").is_some() {
        return false;
    }
    let unbreaking = enchantment_level(stack, "unbreaking");
    let mut wear = 0;
    for _ in 0..amount {
        // Vanilla keeps wear with a one in level plus one chance for armor and tools.
        if unbreaking <= 0 || roll(unbreaking + 1) == 0 {
            wear += 1;
        }
    }
    let total = damage(stack) + wear;
    if total >= max {
        stack.count = 0;
        return true;
    }
    if let Some(id) = component_id("damage") {
        crate::item_nbt::put_component(stack, id, ComponentValue::VarInt(total));
    }
    false
}

/// The swing of a hand with the attack or interact animation of a stack.
pub fn swing_packet(
    id: i32,
    hand: u8,
    stack: &ItemStack,
    attack: bool,
) -> magnetite_protocol::packets::play::SwingAnimation {
    let name = if attack {
        "attack_animation"
    } else {
        "interact_animation"
    };
    let (kind, duration) = match patched(stack, name) {
        Some(ComponentValue::Swing(s)) => (s.kind, s.duration),
        _ => {
            let v = default_component(stack, name).filter(|_| !stack.is_empty());
            let kind = match v.and_then(|v| v.get("type")).and_then(Value::as_str) {
                Some("none") => 0,
                Some("stab") => 2,
                _ => 1,
            };
            let duration = v
                .and_then(|v| v.get("duration"))
                .and_then(Value::as_i64)
                .unwrap_or(6) as i32;
            (kind, duration)
        }
    };
    magnetite_protocol::packets::play::SwingAnimation {
        id,
        hand: i32::from(hand.min(1)),
        kind,
        duration,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_default_components() {
        let apple = ITEM.id("golden_apple").unwrap() as i32;
        let f = food(&ItemStack::new(apple, 1)).unwrap();
        assert_eq!(f.nutrition, 4);
        assert!(f.can_always_eat);
        let plate = ItemStack::new(ITEM.id("diamond_chestplate").unwrap() as i32, 1);
        assert_eq!(equip_slot(&plate), Some("chest"));
        let m = attribute_modifiers(&plate);
        assert!(m.iter().any(|m| m.attribute == "armor" && m.amount == 8.0));
        assert_eq!(max_damage(&plate), 528);
    }
}
