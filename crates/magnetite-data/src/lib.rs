/// Version constants.
pub mod version {
    include!(concat!(env!("OUT_DIR"), "/version.rs"));
}

/// Packet ids per protocol state and direction.
pub mod packets {
    include!(concat!(env!("OUT_DIR"), "/packets.rs"));
}

/// Biome ids and keys.
pub mod biomes;
pub mod block_data;
pub mod blocks;
/// Dimension ids, keys and dimension types.
pub mod dims;
/// Entity type sizes.
pub mod entities;
pub mod entity_facts;
pub mod facts;
/// Vanilla data files embedded at build time.
pub mod files;
/// Default data components of every item.
pub mod item_components;
/// Item stack limits.
pub mod items;
pub mod legacy;
/// Light properties and occlusion faces per block state.
pub mod light;
/// Loot context parameter sets with their required and allowed keys.
pub mod loot_params;
/// Map color palette and the map color of every block state.
pub mod map_colors;
pub mod network;
/// Point of interest types.
pub mod poi;
pub mod registry;

/// Built-in registries indexed by protocol id.
pub mod registries {
    include!(concat!(env!("OUT_DIR"), "/registries.rs"));
}

/// Synched entity data slots per entity class.
pub mod entity_data {
    /// One synched data accessor.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct DataSlot {
        /// Data index on the wire.
        pub index: u8,
        /// Serializer id on the wire.
        pub serializer: i32,
    }
    #[allow(non_upper_case_globals)]
    mod generated {
        include!(concat!(env!("OUT_DIR"), "/entity_data.rs"));
    }
    pub use generated::*;
}

/// Notes why a test skips.
#[doc(hidden)]
pub fn skip_test(why: &str) {
    assert!(
        std::env::var_os("MAGNETITE_REQUIRE_FIXTURES").is_none(),
        "{why}"
    );
    eprintln!("skipped, {why}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version() {
        assert_eq!(version::PROTOCOL_VERSION, 779);
        assert_eq!(version::DATA_VERSION, 5141);
    }

    #[test]
    fn lookups() {
        assert_eq!(packets::play::clientbound::LOGIN, 51);
        assert_eq!(
            registries::ENTITY_TYPE.id("minecraft:player").map(|_| ()),
            Some(())
        );
        let grass = blocks::by_name("minecraft:grass_block").unwrap();
        assert_eq!(grass.default_state, 9);
        assert_eq!(grass.state_with(&[("snowy", "true")]), Some(8));
        assert_eq!(blocks::default_state("minecraft:air"), Some(0));
        assert_eq!(
            entity_data::avatar::DATA_PLAYER_MODE_CUSTOMISATION.index,
            16
        );
    }

    #[test]
    fn network_data() {
        let regs = network::registries();
        let biome = regs
            .iter()
            .find(|r| r.registry == "minecraft:worldgen/biome")
            .unwrap();
        assert!(biome.entries.iter().any(|e| e.id == "minecraft:plains"));
        assert!(network::tags().contains_key("minecraft:block"));
    }
}
