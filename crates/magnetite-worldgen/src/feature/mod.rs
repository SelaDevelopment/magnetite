// Feature decoration, the last world generation stage.

// The ports keep the shape of the vanilla code so these style lints stay off.
#![allow(
    clippy::approx_constant,
    clippy::collapsible_if,
    clippy::if_same_then_else,
    clippy::int_plus_one,
    clippy::neg_cmp_op_on_partial_ord,
    clippy::needless_range_loop,
    clippy::nonminimal_bool,
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::unnecessary_cast
)]

mod behavior;
pub mod block_states;
mod decorate;
mod features;
mod java_hash_set;
mod manhattan;
mod placement;
mod pos;
mod provider;
mod region;
mod registry;
mod structures;

pub use decorate::{FeatureOrder, NoStructures, STEP_COUNT, StepHook, apply};
pub use features::{GeneratorScope, end_spikes};
pub use placement::PlacedFeature;
pub use pos::Pos;
pub use region::{Hm, Region, WriteLimits, post_process_kind};
pub use registry::{
    biome_features, configured, place_configured, placed, skipped_count, skipped_report,
    try_place_configured,
};
pub use structures::StructureHook;
