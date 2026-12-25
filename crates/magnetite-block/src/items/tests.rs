// Tests of block loot, tools and item uses on blocks.

use super::stack;
use crate::loot::{LootParams, drops_with};
use crate::state::default_of;
use crate::ticking::testlevel::TestLevel;
use magnetite_protocol::types::{ComponentValue, EnchantmentLevel, ItemStack};

fn enchanted(item: &str, enchantment: &str, level: i32) -> ItemStack {
    let mut s = stack::stack_of(item, 1);
    let id = magnetite_data::network::registry("minecraft:enchantment")
        .unwrap()
        .id_of(enchantment)
        .unwrap();
    stack::set_component(
        &mut s,
        "minecraft:enchantments",
        ComponentValue::Enchantments(vec![EnchantmentLevel {
            enchantment: id as i32,
            level,
        }]),
    );
    s
}

fn names(items: &[ItemStack]) -> Vec<String> {
    items
        .iter()
        .map(|s| format!("{}x{}", s.count, stack::item_name(s.item)))
        .collect()
}

#[test]
fn stone_drops_cobblestone_or_itself_with_silk_touch() {
    let mut l = TestLevel::new();
    let stone = default_of("minecraft:stone");
    let plain = drops_with(&mut l, stone, [0, 1, 0], &LootParams::default());
    assert_eq!(names(&plain), ["1xminecraft:cobblestone"]);
    let silk = enchanted("minecraft:diamond_pickaxe", "minecraft:silk_touch", 1);
    let params = LootParams {
        tool: Some(&silk),
        entity: Some(1),
        ..Default::default()
    };
    let got = drops_with(&mut l, stone, [0, 1, 0], &params);
    assert_eq!(names(&got), ["1xminecraft:stone"]);
}

#[test]
fn items_cannot_set_the_fields_only_the_server_sets() {
    use super::blockentity::apply_entity_data;
    use magnetite_nbt::{Compound, Tag};
    for kind in ["minecraft:creaking_heart", "minecraft:chest"] {
        let mut data = Compound::new();
        data.insert("id".into(), kind.into());
        data.insert("own".into(), Tag::Int(1));
        for key in ["mm_creaking", "mm_due", "mm_made_up"] {
            data.insert(key.into(), Tag::Int(7));
        }
        let mut parts = Compound::new();
        parts.insert("minecraft:block_entity_data".into(), Tag::Compound(data));
        let mut saved = Compound::new();
        saved.insert("id".into(), "minecraft:creaking_heart".into());
        saved.insert("components".into(), Tag::Compound(parts));
        let item = magnetite_entity::item_from_nbt(&saved).unwrap();
        let mut be = magnetite_world::BlockEntity::new(kind);
        be.data.insert("mm_due".into(), Tag::Int(3));
        apply_entity_data(&mut be, &item, true);
        assert_eq!(be.data.get("mm_due"), Some(&Tag::Int(3)));
        assert_eq!(be.data.get("own"), Some(&Tag::Int(1)));
        assert_eq!(be.data.len(), 2, "{:?}", be.data);
    }
}
