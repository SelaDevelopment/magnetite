// Pale moss carpet placement with the optional topper layer.

use super::{Pos, Region};
use crate::feature::behavior::multiface_attach;
use crate::feature::block_states::{self, ids};
use crate::feature::pos::HORIZONTAL;
use crate::random::RandomSource;

fn updated_state(r: &Region, mut state: u32, pos: Pos, create_sides: bool) -> u32 {
    let create_sides = create_sides || block_states::bool_prop(state, "bottom");
    let mut above: Option<u32> = None;
    let mut below: Option<u32> = None;
    for d in HORIZONTAL {
        let prop = d.name();
        let supported = multiface_attach(r, pos.rel(d), d);
        let mut side = if supported {
            if create_sides {
                "low"
            } else {
                block_states::prop(state, prop).unwrap_or("none")
            }
        } else {
            "none"
        };
        if side == "low" {
            let a = *above.get_or_insert_with(|| r.get(pos.above()));
            if ids().pale_moss_carpet.is(a)
                && block_states::prop(a, prop) != Some("none")
                && !block_states::bool_prop(a, "bottom")
            {
                side = "tall";
            }
            if !block_states::bool_prop(state, "bottom") {
                let b = *below.get_or_insert_with(|| r.get(pos.below()));
                if ids().pale_moss_carpet.is(b) && block_states::prop(b, prop) == Some("none") {
                    side = "none";
                }
            }
        }
        state = block_states::with(state, prop, side);
    }
    state
}

fn has_faces(state: u32) -> bool {
    if block_states::bool_prop(state, "bottom") {
        return true;
    }
    HORIZONTAL
        .iter()
        .any(|d| block_states::prop(state, d.name()) != Some("none"))
}

fn topper(r: &mut Region, pos: Pos) -> u32 {
    let above_pos = pos.above();
    let prev = r.get(above_pos);
    let is_carpet = ids().pale_moss_carpet.is(prev);
    if (!is_carpet || !block_states::bool_prop(prev, "bottom"))
        && (is_carpet || magnetite_data::blocks::is_replaceable(prev))
    {
        let base = block_states::with_bool(ids().pale_moss_carpet.def, "bottom", false);
        let mut above_state = updated_state(r, base, above_pos, true);
        for d in HORIZONTAL {
            let prop = d.name();
            if block_states::prop(above_state, prop) != Some("none") && !r.next_bool() {
                above_state = block_states::with(above_state, prop, "none");
            }
        }
        if has_faces(above_state) && above_state != prev {
            return above_state;
        }
    }
    ids().air.def
}

/// Places the carpet layer and its topper like vanilla.
pub fn place_pale_moss_carpet(r: &mut Region, pos: Pos) {
    let simple = ids().pale_moss_carpet.def;
    let adjusted = updated_state(r, simple, pos, true);
    r.set(pos, adjusted);
    let state = topper(r, pos);
    if !block_states::is_air(state) {
        r.set(pos.above(), state);
        let bottom = updated_state(r, adjusted, pos, true);
        r.set(pos, bottom);
    }
}
