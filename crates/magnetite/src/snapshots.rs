// Registry and tag snapshots for plugins, see jvm-abi.md.

use magnetite_data::registry::Registry;
use magnetite_data::{blocks, items, network, registries};
use magnetite_jvm::wire::WireWriter;

// Built in registries plugins look up most.
fn builtin(name: &str) -> Option<&'static Registry> {
    use registries::*;
    let all: [&'static Registry; 16] = [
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
    ];
    all.into_iter().find(|r| r.key == name)
}

/// Registry name of the block property snapshot, ABI 4.
pub(crate) const BLOCK_PROPERTIES: &str = "magnetite:block_properties";

// Per block in registry order, the key then each property with its values in state id order.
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

fn block_flags(state: u32) -> i32 {
    let mut flags = 0;
    if blocks::is_solid(state) {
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

/// One registry in network id order with its facts, none when unknown.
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
                            .int(block_flags(d))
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
        return Some(w.finish());
    }
    let synced = network::registry(name)?;
    for e in &synced.entries {
        w.str(&e.id).int(0);
    }
    Some(w.finish())
}

/// Every tag of a registry with member ids, none when the registry has no tags.
pub(crate) fn tags(name: &str) -> Option<Vec<u8>> {
    let tags = network::tags().get(name)?;
    let mut w = WireWriter::new();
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
        // Stack sizes and durability come from the extracted item data, new 26.4 items included.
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
