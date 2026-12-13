/// Version constants.
pub mod version {
    include!(concat!(env!("OUT_DIR"), "/version.rs"));
}

/// Packet ids per protocol state and direction.
pub mod packets {
    include!(concat!(env!("OUT_DIR"), "/packets.rs"));
}

/// Biome ids and keys, vanilla and data pack biomes.
pub mod biomes;
pub mod block_data;
pub mod blocks;
/// Dimension ids, keys and dimension types.
pub mod dims;
/// Entity type sizes, tracking values and default attributes.
pub mod entities;
/// Vanilla data files embedded at build time, such as worldgen JSON and structure templates.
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

/// Notes why a test skips, or fails it when MAGNETITE_REQUIRE_FIXTURES is set as it is on CI.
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
        assert_eq!(version::PROTOCOL_VERSION, 778);
        assert_eq!(version::DATA_VERSION, 5136);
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
    fn physics_tables() {
        let stone = blocks::default_state("stone").unwrap();
        assert_eq!(
            blocks::collision_boxes(stone),
            &[[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]]
        );
        assert!(blocks::collision_boxes(0).is_empty());
        assert!(blocks::is_air_state(0) && blocks::is_solid(stone));
        let ice = blocks::default_state("ice").unwrap();
        assert_eq!(blocks::movement(ice).friction, 0.98);
        let water = blocks::default_state("water").unwrap();
        assert_eq!(blocks::fluid(water), blocks::Fluid::Water);
        assert_eq!(blocks::fluid_own_height(water), 8.0 / 9.0);
        assert_eq!(
            blocks::light_emission(blocks::default_state("glowstone").unwrap()),
            15
        );
        let cow = entities::by_name("cow").unwrap();
        assert_eq!((cow.width, cow.height, cow.update_interval), (0.9, 1.4, 3));
        assert_eq!(cow.attribute("max_health"), Some(10.0));
        assert_eq!(cow.id, registries::ENTITY_TYPE.id("minecraft:cow").unwrap());
        assert_eq!(
            items::max_stack_size(registries::ITEM.id("egg").unwrap() as i32),
            16
        );
    }

    #[test]
    fn data_files() {
        let settings = files::data_json("worldgen/noise_settings/overworld.json").unwrap();
        assert_eq!(settings["sea_level"], 63);
        assert!(files::data("structure/village/plains/houses/plains_small_house_1.nbt").is_some());
        assert!(files::report("biome_parameters/minecraft/overworld.json").is_some());
        assert!(files::list("worldgen/density_function/").len() > 10);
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
