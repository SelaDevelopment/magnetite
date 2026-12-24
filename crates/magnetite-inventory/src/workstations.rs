// Behaviour of the menus with computed results.

use crate::enchant::{self, JRandom};
use crate::menu::{Event, Kind, Menu};
use crate::recipe::{self, Grid, Kind as RK, Recipe, recipes};
use crate::stack::{self, is, make};
use magnetite_entity::item_info;
use magnetite_protocol::types::{BannerLayer, ComponentValue, EnchantmentLevel, Holder, ItemStack};
use magnetite_text::Component;

fn take_one(m: &mut Menu, own: usize) {
    let mut s = m.own[own].clone();
    if s.is_empty() {
        return;
    }
    s.count -= 1;
    m.own[own] = if s.count <= 0 { ItemStack::empty() } else { s };
}

// Furnace

/// Takes from the furnace result.
pub fn furnace_take(m: &mut Menu, taken: &ItemStack) {
    let used = std::mem::take(&mut m.x.recipes_used);
    m.events.push(Event::Made(taken.clone()));
    m.events.push(Event::Smelted(taken.clone(), used));
}

// Stonecutter

/// Recomputes the stonecutter recipe list and result.
pub fn stonecutter_changed(m: &mut Menu) {
    let input = m.own[0].clone();
    let options = recipes().stonecut(&input);
    let ids = |list: &[&Recipe]| list.iter().map(|r| r.id.clone()).collect::<Vec<_>>();
    let same = ids(&options) == ids(&m.x.options);
    m.x.options = options;
    if !same {
        m.x.selected = -1;
        m.data[0] = -1;
    }
    stonecutter_result(m);
}

fn stonecutter_result(m: &mut Menu) {
    // The list goes by item type like the client.
    let result = usize::try_from(m.x.selected)
        .ok()
        .and_then(|i| m.x.options.get(i))
        .filter(|r| matches!(&r.kind, RK::Stonecutting(i) if i.test(&m.own[0])))
        .map(|r| r.result.clone());
    m.own[1] = result.unwrap_or_else(ItemStack::empty);
}

/// Selects a stonecutter recipe.
pub fn stonecutter_button(m: &mut Menu, id: i32) -> bool {
    if id >= 0 && (id as usize) < m.x.options.len() {
        m.x.selected = id;
        m.data[0] = id;
        stonecutter_result(m);
        true
    } else {
        false
    }
}

/// Takes the stonecutter result.
pub fn stonecutter_take(m: &mut Menu, taken: &ItemStack) {
    if !taken.is_empty() {
        m.events.push(Event::Made(taken.clone()));
    }
    let picked = usize::try_from(m.x.selected).ok();
    if let Some(r) = picked.and_then(|i| m.x.options.get(i)) {
        let items = vec![m.own[0].clone()];
        m.events.push(Event::Crafted(r.id.clone(), items));
    }
    take_one(m, 0);
    m.events.push(Event::Sound(
        "minecraft:ui.stonecutter.take_result",
        1.0,
        1.0,
    ));
    stonecutter_changed(m);
    let sel = m.x.selected;
    if !m.own[0].is_empty() && sel >= 0 {
        stonecutter_result(m);
    }
}

// Smithing

fn smith_inputs(m: &Menu) -> (ItemStack, ItemStack, ItemStack) {
    (m.own[0].clone(), m.own[1].clone(), m.own[2].clone())
}

/// Recomputes the smithing result.
pub fn smithing_changed(m: &mut Menu) {
    let (t, b, a) = smith_inputs(m);
    let result = recipes().smith(&t, &b, &a).map(|r| match &r.kind {
        RK::SmithTransform { .. } if r.copy_components => recipe::keep_components(&r.result, &b),
        RK::SmithTransform { .. } => r.result.clone(),
        RK::SmithTrim { pattern, .. } => trim_result(&b, &a, pattern, r.copy_components),
        _ => ItemStack::empty(),
    });
    m.own[3] = result.unwrap_or_else(ItemStack::empty);
    // The client crosses out the arrow when three items make nothing.
    let full = m.own[..3].iter().all(|s| !s.is_empty());
    m.data[0] = (full && m.own[3].is_empty()).into();
}

// A recipe that does not copy components trims a plain item of the base type.
fn trim_result(base: &ItemStack, material: &ItemStack, pattern: &str, copy: bool) -> ItemStack {
    use magnetite_data::network::registry;
    // The trim material comes from the provides trim material component of the addition.
    let m_id = match stack::component(material, "provides_trim_material") {
        Some(ComponentValue::TrimMaterial(Holder::Reference(i))) => u32::try_from(*i).ok(),
        _ => magnetite_data::item_components::by_id(
            material.item,
            "minecraft:provides_trim_material",
        )
        .and_then(|v| v.as_str())
        .and_then(|n| registry("minecraft:trim_material")?.id_of(n)),
    };
    let p_id = registry("minecraft:trim_pattern").and_then(|r| r.id_of(pattern));
    let (Some(mid), Some(pid)) = (m_id, p_id) else {
        return ItemStack::empty();
    };
    let proposed = magnetite_protocol::types::ArmorTrim {
        material: Holder::Reference(mid as i32),
        pattern: Holder::Reference(pid as i32),
    };
    if matches!(stack::component(base, "trim"), Some(ComponentValue::Trim(t)) if **t == proposed) {
        return ItemStack::empty();
    }
    let mut out = if copy {
        stack::with_count(base, 1)
    } else {
        ItemStack::new(base.item, 1)
    };
    stack::set_component(&mut out, "trim", ComponentValue::Trim(Box::new(proposed)));
    out
}

/// Takes the smithing result and uses the inputs.
pub fn smithing_take(m: &mut Menu, taken: &ItemStack) {
    if !taken.is_empty() {
        m.events.push(Event::Made(taken.clone()));
    }
    let (t, b, a) = smith_inputs(m);
    if let Some(r) = recipes().smith(&t, &b, &a) {
        m.events.push(Event::Crafted(r.id.clone(), vec![t, b, a]));
    }
    for i in 0..3 {
        take_one(m, i);
    }
    m.events.push(Event::LevelEvent(1044));
    smithing_changed(m);
}

// Anvil

fn is_repair_item(input: &ItemStack, addition: &ItemStack) -> bool {
    !addition.is_empty() && item_info::repairs(input, addition.item)
}

fn can_store(s: &ItemStack) -> bool {
    stack::has(s, "enchantments") || stack::has(s, "stored_enchantments")
}

fn for_crafting(s: &ItemStack) -> (Vec<EnchantmentLevel>, bool) {
    let stored = stack::has(s, "stored_enchantments");
    (stack::enchantments(s, stored), stored)
}

// The name of a stack in English.
fn hover_name(s: &ItemStack) -> String {
    magnetite_command::lang::render(&magnetite_entity::item_names::hover_name(s))
}

/// Recomputes the anvil result and cost.
pub fn anvil_changed(m: &mut Menu) {
    let input = m.own[0].clone();
    m.x.cost = 1;
    m.x.repair_count = 0;
    m.x.only_renaming = false;
    let none = |m: &mut Menu| {
        m.own[2] = ItemStack::empty();
        m.x.cost = 0;
        m.data[0] = 0;
    };
    if input.is_empty() || !can_store(&input) {
        return none(m);
    }
    let mut result = input.clone();
    let addition = m.own[1].clone();
    let (mut enchants, stored_input) = for_crafting(&result);
    let mut price: i64 = 0;
    let tax = i64::from(stack::repair_cost(&input)) + i64::from(stack::repair_cost(&addition));
    let mut naming = 0;
    if !addition.is_empty() {
        let using_book = stack::has(&addition, "stored_enchantments");
        if stack::is_damageable(&result) && is_repair_item(&input, &addition) {
            let q = stack::max_damage(&result) / 4;
            let mut amount = stack::damage(&result).min(q);
            if amount <= 0 {
                return none(m);
            }
            let mut count = 0;
            while amount > 0 && count < addition.count {
                let d = stack::damage(&result) - amount;
                stack::set_damage(&mut result, d);
                price += 1;
                amount = stack::damage(&result).min(q);
                count += 1;
            }
            m.x.repair_count = count;
        } else {
            if !using_book && (result.item != addition.item || !stack::is_damageable(&result)) {
                return none(m);
            }
            if stack::is_damageable(&result) && !using_book {
                let r1 = stack::max_damage(&input) - stack::damage(&input);
                let r2 = stack::max_damage(&addition) - stack::damage(&addition);
                let add = r2 + stack::max_damage(&result) * 12 / 100;
                let dmg = (stack::max_damage(&result) - (r1 + add)).max(0);
                if dmg < stack::damage(&result) {
                    stack::set_damage(&mut result, dmg);
                    price += 2;
                }
            }
            let (extra, _) = for_crafting(&addition);
            let (mut any_ok, mut any_bad) = (false, false);
            for e in extra {
                let cur = enchants
                    .iter()
                    .find(|x| x.enchantment == e.enchantment)
                    .map_or(0, |x| x.level);
                let mut level = if cur == e.level {
                    e.level + 1
                } else {
                    e.level.max(cur)
                };
                let Some(def) = enchant::get(e.enchantment) else {
                    continue;
                };
                let mut ok = def.supports(input.item)
                    || m.creative
                    || is(&input, "minecraft:enchanted_book");
                for other in &enchants {
                    if other.enchantment != e.enchantment
                        && !enchant::compatible(e.enchantment, other.enchantment)
                    {
                        ok = false;
                        price += 1;
                    }
                }
                if !ok {
                    any_bad = true;
                } else {
                    any_ok = true;
                    if !m.x.bypass_levels {
                        level = level.min(def.max_level);
                    }
                    match enchants.iter_mut().find(|x| x.enchantment == e.enchantment) {
                        Some(x) => x.level = level,
                        None => enchants.push(EnchantmentLevel {
                            enchantment: e.enchantment,
                            level,
                        }),
                    }
                    let mut fee = def.anvil_cost;
                    if using_book {
                        fee = (fee / 2).max(1);
                    }
                    price += i64::from(fee * level);
                    if input.count > 1 {
                        price = 40;
                    }
                }
            }
            if any_bad && !any_ok {
                return none(m);
            }
        }
    }
    let name = m.x.text.clone().unwrap_or_default();
    if !name.trim().is_empty() {
        if name != hover_name(&input) {
            naming = 1;
            price += 1;
            stack::set_component(
                &mut result,
                "custom_name",
                ComponentValue::Text(Component::text(&name)),
            );
        }
    } else if stack::custom_name(&input).is_some() {
        naming = 1;
        price += 1;
        stack::clear_component(&mut result, "custom_name");
    }
    let mut final_price = if price <= 0 {
        0
    } else {
        (tax + price).clamp(0, i32::MAX as i64) as i32
    };
    if price <= 0 {
        result = ItemStack::empty();
    }
    let max = m.x.max_cost.unwrap_or(40);
    if naming as i64 == price && naming > 0 {
        final_price = final_price.min(max - 1);
        m.x.only_renaming = true;
    }
    if final_price >= max && !m.creative {
        result = ItemStack::empty();
    }
    if !result.is_empty() {
        let mut base = stack::repair_cost(&result).max(stack::repair_cost(&addition));
        if naming as i64 != price || naming == 0 {
            base = (i64::from(base) * 2 + 1).min(i32::MAX as i64) as i32;
        }
        stack::set_component(&mut result, "repair_cost", ComponentValue::VarInt(base));
        stack::set_enchantments(&mut result, enchants, stored_input);
    }
    m.own[2] = result;
    m.x.cost = final_price;
    m.data[0] = final_price;
}

/// Sets the anvil rename text.
pub fn anvil_rename(m: &mut Menu, name: &str) {
    let typed = |c: &char| *c >= ' ' && !matches!(c, '\u{a7}' | '\u{7f}');
    let name: String = name.chars().filter(typed).collect();
    if m.kind != Kind::Anvil || name.encode_utf16().count() > 50 {
        return;
    }
    if m.x.text.as_ref() == Some(&name) {
        return;
    }
    m.x.text = Some(name);
    anvil_changed(m);
}

/// True when the player may take the anvil result.
pub fn anvil_may_take(m: &Menu) -> bool {
    (m.creative || m.player_level >= m.x.cost) && m.x.cost > 0
}

/// Takes the anvil result.
pub fn anvil_take(m: &mut Menu) {
    if !m.creative {
        m.events.push(Event::Levels(-m.x.cost));
    }
    let n = m.x.repair_count;
    if n > 0 {
        let mut a = m.own[1].clone();
        if !a.is_empty() && a.count > n {
            a.count -= n;
            m.own[1] = a;
        } else {
            m.own[1] = ItemStack::empty();
        }
    } else if !m.x.only_renaming {
        m.own[1] = ItemStack::empty();
    }
    m.x.cost = 0;
    m.data[0] = 0;
    m.own[0] = ItemStack::empty();
    m.events.push(Event::AnvilUsed);
    anvil_changed(m);
}

// Grindstone

fn is_curse(e: &EnchantmentLevel) -> bool {
    magnetite_data::network::tags()
        .get("minecraft:enchantment")
        .and_then(|t| t.get("minecraft:curse"))
        .is_some_and(|c| c.contains(&e.enchantment))
}

// Enchanted books keep their enchantments in the stored component.
fn stores(s: &ItemStack) -> bool {
    is(s, "minecraft:enchanted_book")
}

/// True when the stack has enchantments of either kind.
pub fn has_any_enchantments(s: &ItemStack) -> bool {
    !stack::enchantments(s, false).is_empty() || !stack::enchantments(s, true).is_empty()
}

/// Grindstone input rule, damageable or enchanted.
pub fn grindstone_accepts(s: &ItemStack) -> bool {
    stack::is_damageable(s) || has_any_enchantments(s)
}

fn remove_non_curses(mut item: ItemStack) -> ItemStack {
    let stored = stores(&item);
    let kept: Vec<EnchantmentLevel> = stack::enchantments(&item, stored)
        .into_iter()
        .filter(is_curse)
        .collect();
    let left = kept.len();
    stack::set_enchantments(&mut item, kept, stored);
    if stored && left == 0 {
        item.item = stack::item_id("minecraft:book");
    }
    let mut cost = 0i32;
    for _ in 0..left {
        cost = cost.saturating_mul(2).saturating_add(1);
    }
    if cost == 0 {
        stack::clear_component(&mut item, "repair_cost");
    } else {
        stack::set_component(&mut item, "repair_cost", ComponentValue::VarInt(cost));
    }
    item
}

fn merge_enchants_from(target: &mut ItemStack, source: &ItemStack) {
    let stored = stores(target);
    let mut list = stack::enchantments(target, stored);
    for e in stack::enchantments(source, stores(source)) {
        let cur = list.iter().position(|x| x.enchantment == e.enchantment);
        if is_curse(&e) && cur.is_some() {
            continue;
        }
        match cur {
            Some(i) => list[i].level = list[i].level.max(e.level),
            None => list.push(e),
        }
    }
    stack::set_enchantments(target, list, stored);
}

fn grind_merge(a: &ItemStack, b: &ItemStack) -> ItemStack {
    if a.item != b.item {
        return ItemStack::empty();
    }
    let durability = stack::max_damage(a).max(stack::max_damage(b));
    let left_a = stack::max_damage(a) - stack::damage(a);
    let left_b = stack::max_damage(b) - stack::damage(b);
    let remaining = left_a + left_b + durability * 5 / 100;
    let mut count = 1;
    if !stack::is_damageable(a) {
        if stack::max_stack(a) < 2 || !stack::same_stack(a, b) || a.count != b.count {
            return ItemStack::empty();
        }
        count = 2;
    }
    let mut out = stack::with_count(a, count);
    if stack::is_damageable(&out) {
        if durability == magnetite_data::item_components::max_damage(out.item) {
            stack::clear_component(&mut out, "max_damage");
        } else {
            stack::set_component(&mut out, "max_damage", ComponentValue::VarInt(durability));
        }
        stack::set_damage(&mut out, (durability - remaining).max(0));
    }
    merge_enchants_from(&mut out, b);
    remove_non_curses(out)
}

// Result of the two grindstone inputs.
fn grind_result(a: &ItemStack, b: &ItemStack) -> ItemStack {
    if a.is_empty() && b.is_empty() {
        return ItemStack::empty();
    }
    if a.count > 1 || b.count > 1 {
        return ItemStack::empty();
    }
    if a.is_empty() || b.is_empty() {
        let item = if a.is_empty() { b } else { a };
        if !has_any_enchantments(item) {
            return ItemStack::empty();
        }
        return remove_non_curses(item.clone());
    }
    grind_merge(a, b)
}

fn grind_xp(m: &Menu) -> i32 {
    let mut total = 0;
    for s in &m.own[..2] {
        for e in stack::enchantments(s, stores(s)) {
            if let Some(d) = enchant::get(e.enchantment)
                && !is_curse(&e)
            {
                total += d.min_cost(e.level);
            }
        }
    }
    if total > 0 {
        (f64::from(total) / 2.0).ceil() as i32
    } else {
        0
    }
}

/// Recomputes the grindstone result.
pub fn grindstone_changed(m: &mut Menu) {
    let r = grind_result(&m.own[0], &m.own[1]);
    m.own[2] = r;
}

/// Takes the grindstone result and awards experience.
pub fn grindstone_take(m: &mut Menu) {
    m.events.push(Event::Ground(grind_xp(m)));
    m.own[0] = ItemStack::empty();
    m.own[1] = ItemStack::empty();
    grindstone_changed(m);
}

// Loom

// Patterns a pattern item allows.
fn selectable_patterns(pat: &ItemStack) -> Vec<i32> {
    let tags = magnetite_data::network::tags().get("minecraft:banner_pattern");
    let tag = |name: &str| {
        tags.and_then(|t| t.get(name.trim_start_matches('#')))
            .cloned()
            .unwrap_or_default()
    };
    if pat.is_empty() {
        return tag("minecraft:no_item_required");
    }
    match stack::component(pat, "provides_banner_patterns") {
        Some(ComponentValue::HolderSet(magnetite_protocol::types::HolderIdSet::Tag(t))) => tag(t),
        Some(ComponentValue::HolderSet(magnetite_protocol::types::HolderIdSet::Ids(v))) => {
            v.clone()
        }
        _ => magnetite_data::item_components::by_id(pat.item, "minecraft:provides_banner_patterns")
            .and_then(|v| v.as_str())
            .map(tag)
            .unwrap_or_default(),
    }
}

fn loom_select(m: &mut Menu, i: i32) {
    m.x.selected = i;
    m.data[0] = i;
}

fn loom_result(m: &mut Menu, pattern: i32) {
    let (b, d) = (&m.own[0], &m.own[1]);
    let mut out = ItemStack::empty();
    if !b.is_empty()
        && !d.is_empty()
        && let Some(color) = stack::dye_color(d)
    {
        out = stack::with_count(b, 1);
        let mut l = match stack::component(&out, "banner_patterns") {
            Some(ComponentValue::BannerLayers(l)) => l.clone(),
            _ => Vec::new(),
        };
        l.push(BannerLayer {
            pattern: Holder::Reference(pattern),
            color: color as i32,
        });
        stack::set_component(&mut out, "banner_patterns", ComponentValue::BannerLayers(l));
    }
    m.own[3] = out;
}

/// Recomputes the loom patterns, choice and result.
pub fn loom_changed(m: &mut Menu) {
    if m.own[0].is_empty() || m.own[1].is_empty() {
        m.own[3] = ItemStack::empty();
        m.x.patterns.clear();
        loom_select(m, -1);
        return;
    }
    let sel = m.x.selected;
    let valid = usize::try_from(sel).is_ok_and(|i| i < m.x.patterns.len());
    let before = std::mem::replace(&mut m.x.patterns, selectable_patterns(&m.own[2]));
    let pattern = if m.x.patterns.len() == 1 {
        loom_select(m, 0);
        Some(m.x.patterns[0])
    } else if !valid {
        loom_select(m, -1);
        None
    } else {
        let old = before[sel as usize];
        match m.x.patterns.iter().position(|&p| p == old) {
            Some(i) => {
                loom_select(m, i as i32);
                Some(old)
            }
            None => {
                loom_select(m, -1);
                None
            }
        }
    };
    let layers = match stack::component(&m.own[0], "banner_patterns") {
        Some(ComponentValue::BannerLayers(l)) => l.len(),
        _ => 0,
    };
    match pattern {
        Some(_) if layers >= 6 => {
            loom_select(m, -1);
            m.own[3] = ItemStack::empty();
        }
        Some(p) => loom_result(m, p),
        None => m.own[3] = ItemStack::empty(),
    }
}

/// Selects a loom pattern.
pub fn loom_button(m: &mut Menu, id: i32) -> bool {
    match usize::try_from(id).ok().and_then(|i| m.x.patterns.get(i)) {
        Some(&p) => {
            loom_select(m, id);
            loom_result(m, p);
            true
        }
        None => false,
    }
}

/// Selects a loom pattern by its id. The result also takes patterns the list lacks.
pub fn loom_pick(m: &mut Menu, pattern: i32) {
    let at = m.x.patterns.iter().position(|&p| p == pattern);
    loom_select(m, at.map_or(-1, |i| i as i32));
    loom_result(m, pattern);
}

/// Takes the loom result.
pub fn loom_take(m: &mut Menu) {
    take_one(m, 0);
    take_one(m, 1);
    if m.own[0].is_empty() || m.own[1].is_empty() {
        loom_select(m, -1);
    }
    m.events
        .push(Event::Sound("minecraft:ui.loom.take_result", 1.0, 1.0));
    loom_changed(m);
}

// Cartography table

fn map_facts(m: &Menu, map: &ItemStack) -> Option<(i32, bool)> {
    let id = match stack::component(map, "map_id") {
        Some(ComponentValue::VarInt(i)) => *i,
        _ => return None,
    };
    m.x.maps
        .iter()
        .find(|f| f.0 == id)
        .map(|&(_, scale, locked)| (scale, locked))
}

/// Recomputes the cartography result.
pub fn cartography_changed(m: &mut Menu) {
    let (map, extra) = (m.own[0].clone(), m.own[1].clone());
    if map.is_empty() || extra.is_empty() {
        m.own[2] = ItemStack::empty();
        return;
    }
    // Without map data the result stays as it was.
    let Some((scale, locked)) = map_facts(m, &map) else {
        return;
    };
    let mut out = stack::with_count(&map, 1);
    if is(&extra, "minecraft:paper")
        && stack::in_tag(map.item, "minecraft:extendable_maps")
        && !locked
        && scale < 4
    {
        stack::set_component(&mut out, "map_post_processing", ComponentValue::VarInt(1));
    } else if is(&extra, "minecraft:glass_pane") && !locked {
        stack::set_component(&mut out, "map_post_processing", ComponentValue::VarInt(0));
    } else if is(&extra, "minecraft:map") {
        out.count = 2;
    } else {
        out = ItemStack::empty();
    }
    m.own[2] = out;
}

/// Takes the cartography result.
pub fn cartography_take(m: &mut Menu) {
    take_one(m, 0);
    take_one(m, 1);
    m.events.push(Event::Sound(
        "minecraft:ui.cartography_table.take_result",
        1.0,
        1.0,
    ));
    cartography_changed(m);
}

// Enchanting table

/// The costs, enchantment ids and levels of the offer rows.
pub fn table_offers(
    item: &ItemStack,
    seed: i32,
    power: i32,
    rows: usize,
) -> (Vec<i32>, Vec<i32>, Vec<i32>) {
    let mut costs = vec![0; rows];
    let mut clue = vec![-1; rows];
    let mut clue_level = vec![-1; rows];
    if item.is_empty() || enchant::enchantability(item) <= 0 || stack::is_enchanted(item) {
        return (costs, clue, clue_level);
    }
    let mut rng = JRandom::new(i64::from(seed));
    for (i, cost) in costs.iter_mut().enumerate() {
        *cost = enchant::row_cost(&mut rng, i as i32, power, item);
        if *cost < i as i32 + 1 {
            *cost = 0;
        }
    }
    for i in 0..rows {
        if costs[i] > 0 {
            let (list, mut after) = pick_list_with(seed, item, i as i32, costs[i]);
            if !list.is_empty() {
                let k = after.next_int(list.len() as i32) as usize;
                clue[i] = list[k].enchantment;
                clue_level[i] = list[k].level;
            }
        }
    }
    (costs, clue, clue_level)
}

/// Recomputes the enchantment offers for the item.
pub fn enchant_changed(m: &mut Menu) {
    let item = m.own[0].clone();
    let (costs, clue, clue_level) = table_offers(&item, m.x.seed, m.x.levels, 3);
    for i in 0..3 {
        m.x.costs[i] = costs[i];
        m.x.clue[i] = clue[i];
        m.x.clue_level[i] = clue_level[i];
        m.data[i] = m.x.costs[i];
        m.data[4 + i] = m.x.clue[i];
        m.data[7 + i] = m.x.clue_level[i];
    }
    m.x.chosen_offers = false;
    m.data[3] = m.x.seed & 0xFFFF_FFF0u32 as i32;
    m.data[3] = m.x.seed;
}

/// Sets the seed of the next enchantment offers.
pub fn enchant_reseed(m: &mut Menu, seed: i32) {
    m.x.seed = seed;
    if m.x.chosen_offers {
        m.data[3] = seed;
    } else {
        enchant_changed(m);
    }
}

fn pick_list(seed: i32, item: &ItemStack, row: i32, cost: i32) -> Vec<EnchantmentLevel> {
    pick_list_with(seed, item, row, cost).0
}

// The list for a row with the generator it leaves behind.
fn pick_list_with(
    seed: i32,
    item: &ItemStack,
    row: i32,
    cost: i32,
) -> (Vec<EnchantmentLevel>, JRandom) {
    let mut rng = JRandom::new(i64::from(seed) + i64::from(row));
    let mut list = enchant::select(&mut rng, item, cost);
    if is(item, "minecraft:book") && list.len() > 1 {
        let k = rng.next_int(list.len() as i32) as usize;
        list.remove(k);
    }
    (list, rng)
}

/// The enchantments a row would add.
pub fn enchant_list(m: &Menu, id: i32) -> Option<Vec<EnchantmentLevel>> {
    if !(0..3).contains(&id) {
        return None;
    }
    let item = &m.own[0];
    let lapis = &m.own[1];
    let need = id + 1;
    if (lapis.is_empty() || lapis.count < need) && !m.creative {
        return None;
    }
    // Only plugins offer more to an enchanted item.
    if stack::is_enchanted(item) && !m.x.chosen_offers {
        return None;
    }
    let cost = m.x.costs[id as usize];
    if cost <= 0
        || item.is_empty()
        || !(m.creative || (m.player_level >= need && m.player_level >= cost))
    {
        return None;
    }
    Some(pick_list(m.x.seed, item, id, cost))
}

/// Clicks an enchantment row.
pub fn enchant_button(m: &mut Menu, id: i32) -> bool {
    match enchant_list(m, id) {
        Some(list) => {
            enchant_apply(m, id, list);
            true
        }
        None => false,
    }
}

/// Enchants the item of a clickable row with a list of enchantments.
pub fn enchant_apply(m: &mut Menu, id: i32, list: Vec<EnchantmentLevel>) {
    let item = m.own[0].clone();
    let lapis = m.own[1].clone();
    let need = id + 1;
    if list.is_empty() {
        return;
    }
    let mut out = item.clone();
    if is(&item, "minecraft:book") {
        out.item = make("minecraft:enchanted_book", 1).item;
    }
    let stored = is(&out, "minecraft:enchanted_book");
    let mut have = stack::enchantments(&out, stored);
    for e in list {
        have.push(e);
    }
    stack::set_enchantments(&mut out, have, stored);
    m.own[0] = out;
    if !m.creative {
        let mut l = lapis;
        l.count -= need;
        m.own[1] = if l.count <= 0 { ItemStack::empty() } else { l };
        m.events.push(Event::Levels(-need));
    }
    m.events.push(Event::Enchanted(need));
    enchant_changed(m);
}

/// Shift click in the enchanting table.
pub fn enchant_quick_move(m: &mut Menu, i: usize, clicked: ItemStack) -> ItemStack {
    let mut s = clicked.clone();
    let ok = if i < 2 {
        m.move_to(&mut s, 2, 38, true)
    } else if is(&s, "minecraft:lapis_lazuli") {
        m.move_to(&mut s, 1, 2, true)
    } else {
        if !m.get(0).is_empty() || !m.may_place(0, &s) {
            return ItemStack::empty();
        }
        let one = stack::split(&mut s, 1);
        m.put(0, one);
        true
    };
    if !ok {
        return ItemStack::empty();
    }
    m.put(i, s.clone());
    if s.count == clicked.count {
        return ItemStack::empty();
    }
    clicked
}

// Merchant

// Whether a stack is of the item of a cost with the components it asks for.
fn pays_with(c: &magnetite_protocol::types::ItemCost, s: &ItemStack) -> bool {
    !s.is_empty() && s.item == c.item && c.components.iter().all(|want| stack::holds(s, want))
}

fn cost_stack(c: &magnetite_protocol::types::ItemCost, count: i32) -> ItemStack {
    ItemStack::new(c.item, count)
}

/// Adjusted first cost of an offer.
pub fn cost_a(o: &magnetite_protocol::types::MerchantOffer) -> ItemStack {
    let count = o.cost_a.count;
    let penalty = ((count * o.demand) as f32 * o.price_multiplier)
        .floor()
        .max(0.0) as i32;
    let max = stack::max_stack(&cost_stack(&o.cost_a, 1));
    cost_stack(
        &o.cost_a,
        (count + penalty + o.special_price_diff).clamp(1, max),
    )
}

fn satisfied(o: &magnetite_protocol::types::MerchantOffer, a: &ItemStack, b: &ItemStack) -> bool {
    let ca = cost_a(o);
    if !pays_with(&o.cost_a, a) || a.count < ca.count {
        return false;
    }
    match &o.cost_b {
        None => b.is_empty(),
        Some(c) => pays_with(c, b) && b.count >= c.count,
    }
}

// The offer the payment buys and whether its stacks are swapped.
fn active_offer(m: &Menu) -> Option<(usize, bool)> {
    let offers = &m.x.offers;
    // A picked offer is the only one tried. The first offer counts as no pick.
    let picked = usize::try_from(m.x.trade).ok();
    let picked = picked.filter(|&i| i > 0 && i < offers.len());
    let find = |swapped: bool| {
        let (a, b) = match swapped {
            false => (&m.own[0], &m.own[1]),
            true => (&m.own[1], &m.own[0]),
        };
        let fits = |i: &usize| satisfied(&offers[*i], a, b);
        let found = match picked {
            Some(i) => Some(i).filter(fits),
            None => (0..offers.len()).find(fits),
        };
        found.map(|i| (i, swapped))
    };
    let in_stock = |found: &(usize, bool)| !offers[found.0].out_of_stock;
    // A lone stack pays from either slot.
    let turned = m.own[0].is_empty();
    let first = find(turned);
    first
        .filter(in_stock)
        .or_else(|| find(!turned).filter(in_stock))
        .or(first)
}

/// The offer the payment slots pay for.
pub fn merchant_active(m: &Menu) -> Option<usize> {
    active_offer(m).map(|(i, _)| i)
}

/// Recomputes the trade result.
pub fn merchant_changed(m: &mut Menu) {
    m.own[2] = ItemStack::empty();
    let active = active_offer(m).map(|(i, _)| i);
    if let Some(i) = active {
        let o = &m.x.offers[i];
        if !o.out_of_stock {
            m.own[2] = o.result.clone();
        }
    }
    // Plugins hear of every new result.
    m.events.push(Event::TradeResult(active, m.own[2].clone()));
}

/// True when the trade result can be taken.
pub fn merchant_may_take(m: &Menu) -> bool {
    !m.own[2].is_empty()
}

/// Takes the trade result and pays the costs.
pub fn merchant_take(m: &mut Menu, taken: &ItemStack) {
    let Some((i, swapped)) = active_offer(m) else {
        return;
    };
    let o = m.x.offers[i].clone();
    let (ia, ib) = if swapped { (1, 0) } else { (0, 1) };
    let ca = cost_a(&o);
    let mut a = m.own[ia].clone();
    a.count -= ca.count;
    m.own[ia] = if a.count <= 0 { ItemStack::empty() } else { a };
    if let Some(c) = &o.cost_b {
        let mut b = m.own[ib].clone();
        b.count -= c.count;
        m.own[ib] = if b.count <= 0 { ItemStack::empty() } else { b };
    }
    m.x.offers[i].uses += 1;
    if m.x.offers[i].uses >= m.x.offers[i].max_uses {
        m.x.offers[i].out_of_stock = true;
    }
    m.x.merchant_xp += o.xp;
    m.events.push(Event::Made(taken.clone()));
    m.events.push(Event::Trade(i));
    merchant_changed(m);
}

// Moves matching inventory stacks into a payment slot up to a full stack.
fn fill_payment(m: &mut Menu, slot: usize, cost: &magnetite_protocol::types::ItemCost) {
    for i in 3..39 {
        let inv = m.get(i).clone();
        if !pays_with(cost, &inv) {
            continue;
        }
        let cur = m.own[slot].clone();
        if !cur.is_empty() && !stack::same_stack(&inv, &cur) {
            continue;
        }
        let max = stack::max_stack(&inv);
        let n = (max - cur.count).min(inv.count);
        let pay = stack::with_count(&inv, cur.count + n);
        m.put_quiet(i, stack::with_count(&inv, inv.count - n));
        m.own[slot] = pay.clone();
        if pay.count >= max {
            break;
        }
    }
}

/// Selects a trade.
pub fn merchant_select(m: &mut Menu, trade: i32) {
    if trade < 0 || trade as usize >= m.x.offers.len() {
        return;
    }
    m.x.trade = trade;
    for i in 0..2 {
        let mut s = m.own[i].clone();
        if s.is_empty() {
            continue;
        }
        if !m.move_to(&mut s, 3, 39, true) {
            merchant_changed(m);
            return;
        }
        m.own[i] = if s.is_empty() { ItemStack::empty() } else { s };
    }
    if m.own[0].is_empty() && m.own[1].is_empty() {
        let o = m.x.offers[trade as usize].clone();
        fill_payment(m, 0, &o.cost_a);
        if let Some(b) = &o.cost_b {
            fill_payment(m, 1, b);
        }
    }
    merchant_changed(m);
}

// Crafter

/// Recomputes the crafter preview result.
pub fn crafter_changed(m: &mut Menu) {
    if let Some((grid, Some(chosen))) = &m.x.asked
        && grid[..] == m.own[..9]
    {
        m.own[9] = chosen.clone();
        return;
    }
    let cells: Vec<ItemStack> = (0..9)
        .map(|i| {
            if m.x.disabled[i] {
                ItemStack::empty()
            } else {
                m.own[i].clone()
            }
        })
        .collect();
    let g = Grid {
        w: 3,
        h: 3,
        cells: &cells,
    };
    m.own[9] = recipes()
        .craft(&g)
        .map(|r| r.assemble(&g))
        .unwrap_or_else(ItemStack::empty);
}

// Lectern

/// Pages of a lectern book.
pub fn page_count(book: &ItemStack) -> i32 {
    match (
        stack::component(book, "written_book_content"),
        stack::component(book, "writable_book_content"),
    ) {
        (Some(ComponentValue::WrittenBook(c)), _) => c.pages.len() as i32,
        (_, Some(ComponentValue::WritableBook(p))) => p.len() as i32,
        _ => 0,
    }
}

/// Lectern buttons, previous page, next page, take book and page jumps.
pub fn lectern_button(m: &mut Menu, id: i32) -> bool {
    let want = match id {
        n if n >= 100 => n - 100,
        1 => m.x.page - 1,
        2 => m.x.page + 1,
        3 => {
            let b = std::mem::take(&mut m.own[0]);
            if !b.is_empty() {
                m.events.push(Event::Give(b));
            }
            return true;
        }
        _ => return false,
    };
    // Same clamp as vanilla.
    m.x.page = want.max(0).min(page_count(&m.own[0]) - 1);
    m.data[0] = m.x.page;
    true
}
