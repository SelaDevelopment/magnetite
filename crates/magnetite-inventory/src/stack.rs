// Item stack helpers over the wire stack type.

use magnetite_data::registries::{DATA_COMPONENT_TYPE, ITEM};
use magnetite_protocol::types::{
    ComponentValue, EnchantmentLevel, HashedStack, ItemStack, TypedComponent,
};
use magnetite_text::Component;
use std::collections::HashMap;
use std::sync::{PoisonError, RwLock};

/// Registry id of an item by name.
pub fn item_id(name: &str) -> i32 {
    ITEM.id(name).map_or(0, |i| i as i32)
}

/// Registry name of an item.
pub fn item_name(item: i32) -> &'static str {
    ITEM.name(item.max(0) as u32).unwrap_or("minecraft:air")
}

/// Stack of an item by name.
pub fn make(name: &str, count: i32) -> ItemStack {
    ItemStack::new(item_id(name), count)
}

/// True when the stack is this item.
pub fn is(stack: &ItemStack, name: &str) -> bool {
    !stack.is_empty() && item_name(stack.item) == name
}

/// True when the item is in an item tag such as minecraft:planks.
pub fn in_tag(item: i32, tag: &str) -> bool {
    tag_ids(tag).binary_search(&item).is_ok()
}

/// Item ids of an item tag in the order the tag lists them.
pub fn tag_items(tag: &str) -> &'static [i32] {
    let key = tag.strip_prefix('#').unwrap_or(tag);
    let items = magnetite_data::network::tags().get("minecraft:item");
    items
        .and_then(|all| all.get(key))
        .map_or(&[], Vec::as_slice)
}

type Sorted = &'static HashMap<String, Vec<i32>>;

/// Sorted item ids of an item tag.
pub fn tag_ids(tag: &str) -> &'static [i32] {
    static SORTED: RwLock<Option<(u64, Sorted)>> = RwLock::new(None);
    let now = magnetite_data::network::tags_generation();
    let known = *SORTED.read().unwrap_or_else(PoisonError::into_inner);
    let map = match known {
        Some((made, map)) if made == now => map,
        _ => {
            let mut out = HashMap::new();
            let items = magnetite_data::network::tags().get("minecraft:item");
            for (k, v) in items.into_iter().flatten() {
                let mut ids = v.clone();
                ids.sort_unstable();
                out.insert(k.clone(), ids);
            }
            // Data pack reloads are rare so the old map stays.
            let map: Sorted = Box::leak(Box::new(out));
            *SORTED.write().unwrap_or_else(PoisonError::into_inner) = Some((now, map));
            map
        }
    };
    let key = tag.strip_prefix('#').unwrap_or(tag);
    map.get(key).map_or(&[], |v| v.as_slice())
}

fn kind(name: &str) -> i32 {
    DATA_COMPONENT_TYPE.id(name).map_or(-1, |i| i as i32)
}

/// Component the stack carries as a change from the item defaults.
pub fn component<'a>(stack: &'a ItemStack, name: &str) -> Option<&'a ComponentValue> {
    let k = kind(name);
    stack
        .components
        .added
        .iter()
        .find(|c| c.kind == k)
        .map(|c| &c.value)
}

/// True when the stack or its item default has a component with the same value.
pub fn holds(stack: &ItemStack, want: &TypedComponent) -> bool {
    let patch = &stack.components;
    if let Some(c) = patch.added.iter().find(|c| c.kind == want.kind) {
        return c.value == want.value;
    }
    !patch.removed.contains(&want.kind)
        && magnetite_entity::default_components(stack.item)
            .iter()
            .any(|(k, v)| *k == want.kind && *v == want.value)
}

/// True when the stack has a component.
pub fn has(stack: &ItemStack, name: &str) -> bool {
    let k = kind(name);
    if stack.components.removed.contains(&k) {
        return false;
    }
    component(stack, name).is_some()
        || magnetite_data::item_components::by_id(stack.item, &format!("minecraft:{name}"))
            .is_some()
}

/// Sets a component.
pub fn set_component(stack: &mut ItemStack, name: &str, value: ComponentValue) {
    let k = kind(name);
    if k < 0 {
        return;
    }
    magnetite_entity::put_component(stack, k, value);
}

/// Removes a patch component.
pub fn clear_component(stack: &mut ItemStack, name: &str) {
    let k = kind(name);
    stack.components.added.retain(|c| c.kind != k);
}

/// Same item.
pub fn same_item(a: &ItemStack, b: &ItemStack) -> bool {
    !a.is_empty() && !b.is_empty() && a.item == b.item
}

/// Same item and same components.
pub fn same_stack(a: &ItemStack, b: &ItemStack) -> bool {
    if a.is_empty() || b.is_empty() {
        return a.is_empty() && b.is_empty();
    }
    a.item == b.item && same_patch(a, b)
}

fn same_patch(a: &ItemStack, b: &ItemStack) -> bool {
    let (x, y) = (&a.components, &b.components);
    x.added.len() == y.added.len()
        && x.removed.len() == y.removed.len()
        && x.added.iter().all(|c| y.added.contains(c))
        && x.removed.iter().all(|c| y.removed.contains(c))
}

/// Max stack size of a stack.
pub fn max_stack(stack: &ItemStack) -> i32 {
    if stack.is_empty() {
        return 64;
    }
    if let Some(ComponentValue::VarInt(n)) = component(stack, "max_stack_size") {
        return (*n).clamp(1, 99);
    }
    magnetite_data::items::max_stack_size(stack.item).clamp(1, 99)
}

/// Max durability.
pub fn max_damage(stack: &ItemStack) -> i32 {
    if stack.is_empty() {
        return 0;
    }
    if let Some(ComponentValue::VarInt(n)) = component(stack, "max_damage") {
        return *n;
    }
    magnetite_data::item_components::max_damage(stack.item)
}

/// Current damage points.
pub fn damage(stack: &ItemStack) -> i32 {
    match component(stack, "damage") {
        Some(ComponentValue::VarInt(n)) => (*n).clamp(0, max_damage(stack).max(0)),
        _ => 0,
    }
}

/// Sets the damage points.
pub fn set_damage(stack: &mut ItemStack, d: i32) {
    let d = d.clamp(0, max_damage(stack).max(0));
    if d == 0 {
        clear_component(stack, "damage");
    } else {
        set_component(stack, "damage", ComponentValue::VarInt(d));
    }
}

/// True when the item has durability.
pub fn is_damageable(stack: &ItemStack) -> bool {
    max_damage(stack) > 0 && component(stack, "unbreakable").is_none()
}

/// True when the stack can hold more than one item right now.
pub fn is_stackable(stack: &ItemStack) -> bool {
    max_stack(stack) > 1 && (!is_damageable(stack) || damage(stack) == 0)
}

/// Copy with another count.
pub fn with_count(stack: &ItemStack, count: i32) -> ItemStack {
    let mut s = stack.clone();
    s.count = count;
    s
}

/// Takes up to n items off a stack.
pub fn split(stack: &mut ItemStack, n: i32) -> ItemStack {
    let take = n.min(stack.count).max(0);
    let out = with_count(stack, take);
    stack.count -= take;
    out
}

/// Anvil repair cost of the stack.
pub fn repair_cost(stack: &ItemStack) -> i32 {
    match component(stack, "repair_cost") {
        Some(ComponentValue::VarInt(n)) => *n,
        _ => 0,
    }
}

/// Custom name text.
pub fn custom_name(stack: &ItemStack) -> Option<&Component> {
    match component(stack, "custom_name") {
        Some(ComponentValue::Text(t)) => Some(t),
        _ => None,
    }
}

/// Enchantments of a stack.
pub fn enchantments(stack: &ItemStack, stored: bool) -> Vec<EnchantmentLevel> {
    let name = if stored {
        "stored_enchantments"
    } else {
        "enchantments"
    };
    match component(stack, name) {
        Some(ComponentValue::Enchantments(v)) => v.clone(),
        _ => Vec::new(),
    }
}

/// Writes enchantments.
pub fn set_enchantments(stack: &mut ItemStack, list: Vec<EnchantmentLevel>, stored: bool) {
    let name = if stored {
        "stored_enchantments"
    } else {
        "enchantments"
    };
    if list.is_empty() {
        clear_component(stack, name);
    } else {
        set_component(stack, name, ComponentValue::Enchantments(list));
    }
}

/// True when the stack carries any enchantment.
pub fn is_enchanted(stack: &ItemStack) -> bool {
    !enchantments(stack, false).is_empty()
}

/// Equipment slot of an item.
pub fn equip_slot(item: i32) -> Option<u8> {
    let slot = magnetite_data::item_components::by_id(item, "minecraft:equippable")?
        .get("slot")?
        .as_str()?;
    match slot {
        "feet" => Some(0),
        "legs" => Some(1),
        "chest" => Some(2),
        "head" => Some(3),
        "offhand" => Some(4),
        _ => None,
    }
}

/// True when the client hashed stack describes the server stack.
pub fn matches_hashed(h: &HashedStack, s: &ItemStack) -> bool {
    crate::hash::matches_hashed(h, s)
}

/// Dye color names in vanilla color id order.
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

/// Dye color id of a dye item.
pub fn dye_color(item: i32) -> Option<usize> {
    let n = item_name(item).strip_prefix("minecraft:")?;
    let c = n.strip_suffix("_dye")?;
    DYES.iter().position(|d| *d == c)
}

/// Firework color rgb of a dye color id.
pub fn firework_color(id: usize) -> i32 {
    const C: [i32; 16] = [
        0xF0F0F0, 0xEB8844, 0xC354CD, 0x6689D3, 0xDECF2A, 0x41CD34, 0xD88198, 0x434343, 0xABABAB,
        0x287697, 0x7B2FBE, 0x253192, 0x51301A, 0x3B511A, 0xB3312C, 0x1E1B1B,
    ];
    C[id.min(15)]
}

/// Leather dye color rgb of a dye color id.
pub fn diffuse_color(id: usize) -> i32 {
    const C: [i32; 16] = [
        0xF9FFFE, 0xF9801D, 0xC74EBD, 0x3AB3DA, 0xFED83D, 0x80C71F, 0xF38BAA, 0x474F52, 0x9D9D97,
        0x169C9C, 0x8932B8, 0x3C44AA, 0x835432, 0x5E7C16, 0xB02E26, 0x1D1D21,
    ];
    C[id.min(15)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_and_names() {
        let planks = item_id("minecraft:oak_planks");
        assert!(planks > 0);
        assert!(in_tag(planks, "minecraft:planks"));
        assert!(!in_tag(item_id("minecraft:stone"), "minecraft:planks"));
        assert_eq!(item_name(planks), "minecraft:oak_planks");
    }

    #[test]
    fn damage_and_slots() {
        let mut sword = make("minecraft:diamond_sword", 1);
        assert_eq!(max_damage(&sword), 1561);
        set_damage(&mut sword, 10);
        assert_eq!(damage(&sword), 10);
        assert!(!is_stackable(&sword));
        assert_eq!(equip_slot(item_id("minecraft:diamond_helmet")), Some(3));
        assert_eq!(equip_slot(item_id("minecraft:elytra")), Some(2));
        assert_eq!(equip_slot(item_id("minecraft:stone")), None);
    }

    #[test]
    fn a_component_equal_to_the_default_is_no_change() {
        let plain = make("minecraft:diamond_sword", 1);
        let mut sword = plain.clone();
        set_component(&mut sword, "damage", ComponentValue::VarInt(5));
        assert_ne!(sword, plain);
        set_component(&mut sword, "damage", ComponentValue::VarInt(0));
        assert_eq!(sword, plain, "a mended sword is like a new one");
    }
}
