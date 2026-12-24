// The blocks a held item may change in adventure mode.

use super::player::Me;
use magnetite_block::items::{blockentity, stack};
use magnetite_block::state::{block_id, info, prop};
use magnetite_block::{Level, Pos};
use magnetite_command::GameMode;
use magnetite_entity::item_sub::{component_is, nbt_matches, test};
use magnetite_entity::{component_to_nbt, partial_name, tag_to_json};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::{
    BlockPredicate, ComponentValue, HolderIdSet, ItemStack, PropertyMatcher, ValueMatcher,
};
use magnetite_world::BlockEntity;

/// True when a component of the held item names the block.
pub(super) fn listed(
    held: &ItemStack,
    component: &str,
    state: u32,
    data: Option<&BlockEntity>,
) -> bool {
    let Some(ComponentValue::AdventurePredicate(list)) = stack::patched(held, component) else {
        return false;
    };
    list.iter().any(|p| matches(p, state, data))
}

/// True when the game mode lets a player use an item on a block.
pub(super) fn may_use(level: &dyn Level, m: &Me, item: &ItemStack, pos: Pos) -> bool {
    m.mode != GameMode::Adventure
        || listed(
            item,
            "minecraft:can_place_on",
            level.block(pos),
            level.block_entity(pos),
        )
}

fn matches(p: &BlockPredicate, state: u32, data: Option<&BlockEntity>) -> bool {
    let id = block_id(state);
    let named = match &p.blocks {
        None => true,
        Some(HolderIdSet::Ids(ids)) => ids.contains(&(id as i32)),
        Some(HolderIdSet::Tag(t)) => stack::block_in_tag(t, id),
    };
    named
        && p.properties
            .iter()
            .flatten()
            .all(|m| property_matches(m, state))
        && p.nbt
            .as_ref()
            .is_none_or(|want| data.is_some_and(|be| nbt_matches(want, Some(&saved(be)))))
        && components_match(p, data)
}

fn property_matches(m: &PropertyMatcher, state: u32) -> bool {
    let Some(have) = prop(state, &m.name) else {
        return false;
    };
    let values = info(state)
        .properties
        .iter()
        .find(|(name, _)| *name == m.name)
        .map_or(&[][..], |(_, values)| *values);
    let place = |value: &str| values.iter().position(|v| *v == value);
    match &m.value {
        ValueMatcher::Exact(want) => have == want,
        // A bound that is no value of the property never matches.
        ValueMatcher::Ranged { min, max } => {
            let at = place(have);
            min.as_ref()
                .is_none_or(|v| place(v).is_some_and(|low| at >= Some(low)))
                && max
                    .as_ref()
                    .is_none_or(|v| place(v).is_some_and(|high| at <= Some(high)))
        }
    }
}

fn saved(be: &BlockEntity) -> Tag {
    let mut data = be.data.clone();
    data.insert("id".into(), Tag::String(be.kind.clone()));
    Tag::Compound(data)
}

fn components_match(p: &BlockPredicate, data: Option<&BlockEntity>) -> bool {
    if p.components.exact.is_empty() && p.components.partial.is_empty() {
        return true;
    }
    let Some(be) = data else {
        return false;
    };
    let mut holder = Compound::new();
    holder.insert(
        "components".into(),
        Tag::Compound(blockentity::components(be)),
    );
    let exact = p.components.exact.iter().all(|t| {
        magnetite_data::registries::DATA_COMPONENT_TYPE
            .name(t.kind as u32)
            .and_then(|name| Some((name, component_to_nbt(name, &t.value)?)))
            .is_some_and(|(name, want)| component_is(&holder, name, &want))
    });
    exact
        && p.components.partial.iter().all(|t| {
            partial_name(t).is_some_and(|name| {
                let kind = name.trim_start_matches("minecraft:");
                test(kind, &tag_to_json(&t.value), &holder)
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use magnetite_block::state::{default_of, with};
    use magnetite_entity::item_from_nbt;

    fn breaks(predicate: &str, state: u32, data: Option<&BlockEntity>) -> bool {
        let saved = format!(
            "{{id:\"minecraft:stick\",components:{{\"minecraft:can_break\":{predicate}}}}}"
        );
        let tag = magnetite_command::snbt::parse_compound(&saved).expect("item");
        let held = item_from_nbt(&tag).expect("stick");
        listed(&held, "minecraft:can_break", state, data)
    }

    #[test]
    fn blocks_and_their_states_are_compared() {
        let young = default_of("minecraft:wheat");
        let ripe = with(young, "age", "7");
        let stone = default_of("minecraft:stone");
        let wheat = "{blocks:\"minecraft:wheat\"}";
        assert!(breaks(wheat, young, None) && !breaks(wheat, stone, None));
        let grown = "{blocks:\"minecraft:wheat\",state:{age:\"7\"}}";
        assert!(breaks(grown, ripe, None) && !breaks(grown, young, None));
        let late = "[{state:{age:{min:\"3\",max:\"6\"}}}]";
        assert!(breaks(late, with(young, "age", "5"), None));
        assert!(!breaks(late, ripe, None) && !breaks(late, young, None));
        assert!(!breaks(late, stone, None));
    }

    #[test]
    fn saved_data_and_components_are_compared() {
        let state = default_of("minecraft:chest");
        let mut chest = BlockEntity::new("minecraft:chest");
        chest
            .data
            .insert("CustomName".into(), Tag::from("Treasure"));
        let named = "{nbt:{CustomName:\"Treasure\"}}";
        assert!(breaks(named, state, Some(&chest)) && !breaks(named, state, None));
        let component = "{components:{custom_name:\"Treasure\"}}";
        assert!(breaks(component, state, Some(&chest)));
        let other = BlockEntity::new("minecraft:chest");
        assert!(!breaks(component, state, Some(&other)));
        assert!(!breaks(named, state, Some(&other)));
    }
}
