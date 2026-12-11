#![doc = "Raw tables of the legacy block and item ids and of the outline and visual block shapes."]

/// The legacy table of upgraded states and items, an empty object if the file is missing.
pub static LEGACY_JSON: &str = include_str!(concat!(env!("OUT_DIR"), "/legacy_blocks.json"));

/// Outline and visual shapes per block state, an empty object when the extracted file is missing.
pub static SHAPES_JSON: &str = include_str!(concat!(env!("OUT_DIR"), "/block_shapes.json"));
