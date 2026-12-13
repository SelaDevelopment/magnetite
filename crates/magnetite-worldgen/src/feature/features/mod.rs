// Configured feature types and their parsers.

mod cave;
mod crevasse;
mod end;
pub use end::level_spikes as end_spikes;
mod fungi;
mod geode;
mod ice;
mod lake;
pub(super) mod moss;
mod ore;
mod patch;
mod plants;
mod sculk;
mod select;
mod simple_blocks;
mod speleothem;
mod template;
pub use template::GeneratorScope;
mod tree;

pub(crate) use super::pos::Pos;
pub use super::registry::Feature;
pub(crate) use crate::feature::region::Region;
use serde_json::Value;
use std::sync::Arc;

/// Parses a configured feature of the given type, none when the type is not ported.
pub fn parse(t: &str, v: &Value) -> Option<Arc<dyn Feature>> {
    Some(match t {
        "ore" => ore::parse_ore(v),
        "scattered_ore" => ore::parse_scattered(v),
        "random_selector" => select::parse_random_selector(v),
        "simple_random_selector" => select::parse_simple_random(v),
        "weighted_random_selector" => select::parse_weighted(v),
        "random_boolean_selector" => select::parse_boolean(v),
        "sequence" => select::parse_sequence(v),
        "no_op" => Arc::new(simple_blocks::NoOp),
        "simple_block" => simple_blocks::parse_simple_block(v),
        "spring_feature" => simple_blocks::parse_spring(v),
        "disk" => simple_blocks::parse_disk(v),
        "block_column" => simple_blocks::parse_block_column(v),
        "block_pile" => simple_blocks::parse_block_pile(v),
        "block_blob" => simple_blocks::parse_block_blob(v),
        "freeze_top_layer" => Arc::new(simple_blocks::FreezeTopLayer),
        "tree" => tree::parse_tree(v),
        "vines" => Arc::new(cave::Vines),
        "multiface_growth" => cave::parse_multiface(v),
        "underwater_magma" => cave::parse_magma(v),
        "geode" => geode::parse_geode(v),
        "iceberg" => ice::parse_iceberg(v),
        "blue_ice" => Arc::new(ice::BlueIce),
        "spike" => ice::parse_spike(v),
        "huge_brown_mushroom" => fungi::parse_mushroom(v, false),
        "huge_red_mushroom" => fungi::parse_mushroom(v, true),
        "huge_fungus" => fungi::parse_fungus(v),
        "coral_tree" => plants::parse_coral_tree(v),
        "coral_claw" => plants::parse_coral_claw(v),
        "bamboo" => plants::parse_bamboo(v),
        "root_system" => plants::parse_root_system(v),
        "fallen_tree" => plants::parse_fallen(v),
        "end_spike" => end::parse_spike(v),
        "end_gateway" => end::parse_gateway(v),
        "end_platform" => Arc::new(end::EndPlatform),
        "void_start_platform" => Arc::new(end::VoidStartPlatform),
        "end_island" => Arc::new(end::EndIsland),
        "chorus_plant" => Arc::new(end::ChorusPlant),
        "sculk_patch" => sculk::parse_sculk(v),
        "fossil" => template::parse_fossil(v),
        "template" => template::parse_template(v),
        "lake" => lake::parse_lake(v),
        "speleothem" => speleothem::parse_speleothem(v),
        "speleothem_cluster" => speleothem::parse_cluster(v),
        "large_speleothem" => speleothem::parse_large(v),
        "vegetation_patch" => patch::parse_patch(v, false),
        "waterlogged_vegetation_patch" => patch::parse_patch(v, true),
        "random_neighbor_spread" => patch::parse_spread(v),
        "overlay" => patch::parse_overlay(v),
        "netherrack_replace_blobs" => patch::parse_replace_blobs(v),
        "single_block_pillar" => patch::parse_pillar(v),
        "projected_random_patchy_square" => patch::parse_patchy(v),
        "stepped_column_cluster" => patch::parse_stepped(v),
        "delta_feature" => patch::parse_delta(v),
        "monster_room" => Arc::new(cave::MonsterRoom),
        "crevasse" => crevasse::parse_crevasse(v),
        _ => return None,
    })
}
