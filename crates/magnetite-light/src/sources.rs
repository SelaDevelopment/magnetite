// Lowest sky source per column, ported from vanilla.

use crate::props::{Info, air, edge_occluded, info};
use magnetite_world::Section;

/// Light info of a block in a column of sections from min_y, air outside them.
fn column_info(sections: &[Section], min_y: i32, x: usize, y: i32, z: usize) -> Info {
    let sy = y - min_y;
    if sy < 0 || sy >= sections.len() as i32 * 16 {
        return air();
    }
    info(sections[(sy >> 4) as usize].get(x, (sy & 15) as usize, z))
}

/// Raw lowest source per column for a fresh chunk whose sections start at min_y.
pub(crate) fn fill(sections: &[Section], min_y: i32) -> Vec<i32> {
    let below = min_y - 1;
    let Some(top) = sections.iter().rposition(|s| !s.is_empty()) else {
        return vec![below; 256];
    };
    let mut out = vec![below; 256];
    for z in 0..16 {
        for x in 0..16 {
            out[z * 16 + x] = lowest_in_column(sections, min_y, top, x, z).max(below);
        }
    }
    out
}

fn lowest_in_column(sections: &[Section], min_y: i32, top: usize, x: usize, z: usize) -> i32 {
    let mut top_y = min_y + (top as i32 + 1) * 16;
    let mut above = air();
    for si in (0..=top).rev() {
        let s = &sections[si];
        if s.is_empty() {
            above = air();
            top_y = min_y + si as i32 * 16;
        } else {
            for y in (0..16).rev() {
                let below = info(s.get(x, y, z));
                if edge_occluded(above, below) {
                    return top_y;
                }
                above = below;
                top_y -= 1;
            }
        }
    }
    min_y - 1
}

/// Updates the source of a column after the block at y changed, true if it moved.
pub(crate) fn update(
    sources: &mut [i32],
    sections: &[Section],
    min_y: i32,
    x: usize,
    y: i32,
    z: usize,
) -> bool {
    let index = z * 16 + x;
    let current = sources[index];
    if y + 1 < current {
        return false;
    }
    let col = Column { sections, min_y };
    let top = column_info(sections, min_y, x, y + 1, z);
    let middle = column_info(sections, min_y, x, y, z);
    if update_edge(sources, col, index, current, y + 1, top, middle) {
        return true;
    }
    let bottom = column_info(sections, min_y, x, y - 1, z);
    update_edge(sources, col, index, current, y, middle, bottom)
}

// The sections of a chunk with their lowest y.
#[derive(Clone, Copy)]
struct Column<'a> {
    sections: &'a [Section],
    min_y: i32,
}

fn update_edge(
    sources: &mut [i32],
    col: Column<'_>,
    index: usize,
    old_top: i32,
    top_y: i32,
    top: Info,
    bottom: Info,
) -> bool {
    if edge_occluded(top, bottom) {
        if top_y > old_top {
            sources[index] = top_y;
            return true;
        }
    } else if top_y == old_top {
        let (x, z) = (index & 15, index >> 4);
        sources[index] = lowest_below(col, x, top_y - 1, z, bottom);
        return true;
    }
    false
}

fn lowest_below(col: Column<'_>, x: usize, start_y: i32, z: usize, start: Info) -> i32 {
    let below_world = col.min_y - 1;
    let mut top_y = start_y;
    let mut above = start;
    while top_y > below_world {
        let below = column_info(col.sections, col.min_y, x, top_y - 1, z);
        if edge_occluded(above, below) {
            return top_y;
        }
        above = below;
        top_y -= 1;
    }
    below_world
}
