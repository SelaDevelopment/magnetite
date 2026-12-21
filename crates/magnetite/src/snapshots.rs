// Registry and tag snapshots for plugins.

use magnetite_data::registry::Registry;
use magnetite_data::{blocks, items, network, registries};
use magnetite_entity::gameevent::all_events;
use magnetite_jvm::wire::WireWriter;

// Built in registries plugins look up most.
fn builtin(name: &str) -> Option<&'static Registry> {
    use registries::*;
    let all: [&'static Registry; 18] = [
        &BLOCK,
        &ITEM,
        &ENTITY_TYPE,
        &SOUND_EVENT,
        &MOB_EFFECT,
        &PARTICLE_TYPE,
        &GAME_EVENT,
        &POTION,
        &VILLAGER_PROFESSION,
        &VILLAGER_TYPE,
        &FLUID,
        &MENU,
        &ATTRIBUTE,
        &GAME_RULE,
        &STAT_TYPE,
        &BLOCK_ENTITY_TYPE,
        &POINT_OF_INTEREST_TYPE,
        &MAP_DECORATION_TYPE,
    ];
    all.into_iter().find(|r| r.key == name)
}

/// Registry name of the block property snapshot.
pub(crate) const BLOCK_PROPERTIES: &str = "magnetite:block_properties";

// Per block in registry order.
fn block_properties(mut w: WireWriter) -> Vec<u8> {
    for key in registries::BLOCK.names.iter() {
        w.str(key);
        let props = blocks::by_name(key).map_or(&[][..], |b| b.properties);
        w.int(props.len() as i32);
        for (name, values) in props {
            w.str(name).int(values.len() as i32);
            for v in *values {
                w.str(v);
            }
        }
    }
    w.finish()
}

fn block_flags(block: i32, state: u32) -> i32 {
    let mut flags = 0;
    let solid = network::tags()
        .get("minecraft:block")
        .and_then(|t| t.get("minecraft:blocks_motion"));
    if solid.is_some_and(|ids| ids.contains(&block)) {
        flags |= 1;
    }
    if blocks::is_air_state(state) {
        flags |= 2;
    }
    if blocks::is_replaceable(state) {
        flags |= 4;
    }
    if blocks::fluid(state) != blocks::Fluid::None {
        flags |= 8;
    }
    flags
}

/// One registry in network id order with its facts.
pub(crate) fn registry(name: &str) -> Option<Vec<u8>> {
    let mut w = WireWriter::new();
    if name == BLOCK_PROPERTIES {
        return Some(block_properties(w));
    }
    if let Some(r) = builtin(name) {
        for (id, key) in r.names.iter().enumerate() {
            w.str(key);
            if r.key == registries::BLOCK.key {
                match blocks::by_name(key) {
                    Some(b) => {
                        let d = b.default_state;
                        w.int(5)
                            .int(b.first_state as i32)
                            .int(b.state_count as i32)
                            .int(d as i32)
                            .int(block_flags(id as i32, d))
                            .int(blocks::light_emission(d) as i32);
                    }
                    None => {
                        w.int(0);
                    }
                }
            } else if r.key == registries::ITEM.key {
                let block = registries::BLOCK.id(key).map_or(-1, |b| b as i32);
                w.int(3)
                    .int(items::max_stack_size(id as i32))
                    .int(magnetite_data::item_components::max_damage(id as i32))
                    .int(block);
            } else {
                w.int(0);
            }
        }
        if r.key == registries::GAME_EVENT.key {
            for event in all_events().split_off(r.len()) {
                w.str(event.short()).int(0);
            }
        }
        return Some(w.finish());
    }
    if let Some(synced) = network::registry(name) {
        for e in &synced.entries {
            w.str(&e.id).int(0);
        }
        return Some(w.finish());
    }
    let names = listed(&short(name));
    for key in &names {
        w.str(key).int(0);
    }
    (!names.is_empty()).then(|| w.finish())
}

fn short(registry: &str) -> String {
    registry
        .strip_prefix("minecraft:")
        .unwrap_or(registry)
        .to_owned()
}

// Names of the data files in a folder.
pub(crate) fn listed(folder: &str) -> Vec<String> {
    let prefix = format!("{folder}/");
    magnetite_data::files::list(&prefix)
        .iter()
        .filter_map(|p| p.strip_prefix(&prefix)?.strip_suffix(".json"))
        .map(|n| format!("minecraft:{n}"))
        .collect()
}

/// Every tag of a registry with member ids.
pub(crate) fn tags(name: &str) -> Option<Vec<u8>> {
    let mut w = WireWriter::new();
    let Some(tags) = network::tags().get(name) else {
        let kind = short(name);
        let names = listed(&kind);
        let mut tags = listed(&format!("tags/{kind}"));
        tags.extend(magnetite_command::cond::pack_tag_names(&kind));
        tags.sort();
        tags.dedup();
        for tag in tags {
            let members = names
                .iter()
                .enumerate()
                .filter(|(_, n)| magnetite_command::cond::in_tag(&kind, &tag, n))
                .map(|(i, _)| i as i32);
            let members: Vec<i32> = members.collect();
            w.str(&tag).int(members.len() as i32);
            for id in members {
                w.int(id);
            }
        }
        return (!names.is_empty()).then(|| w.finish());
    };
    for (tag, ids) in tags {
        w.str(tag).int(ids.len() as i32);
        for &id in ids {
            w.int(id);
        }
    }
    Some(w.finish())
}

#[cfg(test)]
mod tests {
    use super::*;
    use magnetite_jvm::wire::WireReader;

    #[test]
    fn every_bukkit_tag_registry_has_names_and_tags() {
        for (name, tag) in [
            ("minecraft:block", "minecraft:wool"),
            ("minecraft:item", "minecraft:swords"),
            ("minecraft:entity_type", "minecraft:undead"),
            ("minecraft:fluid", "minecraft:water"),
            ("minecraft:damage_type", "minecraft:is_fire"),
            ("minecraft:game_event", "minecraft:vibrations"),
        ] {
            assert!(registry(name).is_some_and(|n| !n.is_empty()), "{name}");
            let bytes = tags(name).expect(name);
            let mut r = WireReader::new(&bytes);
            let mut members = 0;
            while let Some(key) = r.str().map(str::to_owned) {
                let n = r.int().unwrap();
                for _ in 0..n {
                    r.int().unwrap();
                }
                if key == tag {
                    members = n;
                }
            }
            assert!(members > 0, "{tag} of {name} has members");
        }
    }

    #[test]
    fn block_and_item_facts() {
        let bytes = registry("minecraft:block").unwrap();
        let mut r = WireReader::new(&bytes);
        assert_eq!(r.str(), Some("minecraft:air"));
        assert_eq!(r.int(), Some(5));
        assert_eq!(r.int(), Some(0));
        let bytes = registry("minecraft:item").unwrap();
        let mut r = WireReader::new(&bytes);
        assert_eq!(r.str(), Some("minecraft:air"));
        assert_eq!(r.int(), Some(3));
        // Stack sizes and durability come from the extracted item data.
        let mut facts = std::collections::HashMap::new();
        let mut r = WireReader::new(&bytes);
        while let Some(key) = r.str() {
            let n = r.int().unwrap();
            let f: Vec<i32> = (0..n).map(|_| r.int().unwrap()).collect();
            facts.insert(key.to_owned(), f);
        }
        assert_eq!(facts["minecraft:ice_ball"][..2], [16, 0]);
        assert_eq!(facts["minecraft:diamond_sword"][..2], [1, 1561]);
        assert_eq!(facts["minecraft:music_disc_flurry"][..2], [1, 0]);
        assert_eq!(facts["minecraft:frostbite_spawn_egg"][..2], [64, 0]);
        assert_eq!(facts["minecraft:stone"][..2], [64, 0]);
        assert!(registry("minecraft:worldgen/biome").is_some());
        assert!(registry("nope:nothing").is_none());
        let props = registry(BLOCK_PROPERTIES).unwrap();
        assert!(props.len() > 1000);
        assert!(tags("minecraft:block").is_some_and(|t| !t.is_empty()));
    }
}
