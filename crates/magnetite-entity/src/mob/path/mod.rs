// How mobs find their way.

mod fly;
mod kind;
mod search;
mod swim;
mod walk;
mod walker;

use crate::physics::BlockView;
use magnetite_data::entity_facts::PathStyle;

pub(crate) use kind::{PathKind, numbered};
pub(crate) use search::Path;
pub(crate) use walk::floor_level;
pub(crate) use walker::{Frame, Walker, costs, style_of};

use search::Wish;

/// Looks for the way of a mob to the first of several blocks it gets close to.
pub(crate) fn find(
    view: &impl BlockView,
    mob: &mut Walker,
    targets: &[[i32; 3]],
    reach: i32,
    length: f32,
    effort: f32,
) -> Option<Path> {
    if targets.is_empty() {
        return None;
    }
    if matches!(mob.style, PathStyle::Amphibious | PathStyle::Frog) {
        mob.costs[PathKind::Water as usize] = 0.0;
        mob.costs[PathKind::Walkable as usize] = 6.0;
        mob.costs[PathKind::WaterBorder as usize] = 4.0;
    }
    let wish = Wish {
        targets,
        reach,
        length,
        visits: ((length * 16.0).floor() * effort) as i32,
    };
    match mob.style {
        PathStyle::Water => search::search(&mut swim::Dive::new(view, mob), &wish),
        PathStyle::Fly => {
            let mut flight = fly::Flight {
                rng: mob.rng.clone(),
                ground: walk::Ground::new(view, mob),
            };
            search::search(&mut flight, &wish)
        }
        _ => search::search(&mut walk::Ground::new(view, mob), &wish),
    }
}

/// The kind of a block for any mob with the floor and the blocks around it.
pub(crate) fn kind_at(view: &impl BlockView, dim: u8, at: [i32; 3]) -> PathKind {
    let min_y = magnetite_data::dims::y_range(dim).0;
    walk::plain_kind(&mut kind::Blocks::new(view), at, min_y)
}
