// Shulker boxes that lift their lid.

use crate::entities::LeaseView;
use crate::game::Game;
use crate::packets::PlayerCtx;
use magnetite_block::{Dir, Pos, flags, state};
use magnetite_entity::mob::{along, lid_sweep};
use magnetite_entity::{Aabb, BlockView, Shaper, Vec3, collect_boxes_for};
use std::collections::BTreeMap;

/// How far a lid moves in one tick.
const STEP: f32 = 0.1;
/// How far an open lid stands out of its block.
const LIFT: f64 = 0.5;
/// Extra push that keeps entities clear of the lid.
const CLEAR: f64 = 0.01;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Motion {
    Opening,
    Open,
    Closing,
}

/// One lid that is not closed.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Lid {
    motion: Motion,
    open: f32,
    // Where the lid points.
    dir: u8,
}

/// The lids of a world that are not closed.
#[derive(Debug, Default)]
pub(crate) struct Lids(BTreeMap<Pos, Lid>);

// The bottom center of a block.
fn foot(pos: Pos) -> Vec3 {
    let [x, y, z] = pos.map(f64::from);
    Vec3::new(x + 0.5, y, z + 0.5)
}

// Where the lid of a box points.
fn facing(state: u32) -> u8 {
    let dir = state::prop(state, "facing").and_then(Dir::from_name);
    dir.unwrap_or(Dir::Up) as u8
}

/// True when the lid of a shulker box has room or is already up.
pub(crate) fn lid_free(ctx: &PlayerCtx<'_, '_, '_>, pos: Pos, state: u32) -> bool {
    if ctx.shared.lids.0.contains_key(&pos) {
        return true;
    }
    let view = LeaseView::new(ctx.lease, ctx.shared);
    let area = lid_sweep(foot(pos), 1.0, facing(state), 0.0, LIFT).deflate(1.0e-6);
    let mut others = Vec::new();
    view.solids(&area, &Shaper::NONE, &mut others);
    others.is_empty() && collect_boxes_for(&view, &area, &Shaper::NONE).is_empty()
}

fn is_box(state: u32) -> bool {
    state::name(state).ends_with("shulker_box")
}

impl Lids {
    /// Adds the boxes of lids that overlap an area.
    pub fn boxes(&self, area: &Aabb, out: &mut Vec<Aabb>) {
        let boxes = self.0.iter().map(|(&pos, lid)| {
            let lift = along(lid.dir, LIFT * f64::from(lid.open));
            Aabb::of_entity(foot(pos), 1.0, 1.0).expand_towards(lift)
        });
        out.extend(boxes.filter(|b| b.intersects(area)));
    }

    /// True while every lid is closed.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    // The number of viewers of a box changed.
    fn heard(&mut self, pos: Pos, dir: u8, viewers: u8) {
        match viewers {
            0 => {
                if let Some(lid) = self.0.get_mut(&pos) {
                    lid.motion = Motion::Closing;
                }
            }
            _ => {
                let shut = Lid {
                    motion: Motion::Opening,
                    open: 0.0,
                    dir,
                };
                let lid = self.0.entry(pos).or_insert(shut);
                if lid.motion == Motion::Closing {
                    lid.motion = Motion::Opening;
                }
            }
        }
    }
}

impl Game {
    /// Opens or closes the lid of a shulker box after a block event.
    pub(crate) fn lid_heard(&mut self, pos: Pos, viewers: u8) {
        let state = self.bs(pos);
        if is_box(state) {
            self.dims.cur.lids.heard(pos, facing(state), viewers);
        }
    }

    /// Moves the lids of this world and pushes what stands on them.
    pub(crate) fn lids_tick(&mut self) {
        if self.dims.cur.lids.is_empty() {
            return;
        }
        for (pos, was) in std::mem::take(&mut self.dims.cur.lids).0 {
            let state = self.bs(pos);
            if !is_box(state) {
                continue;
            }
            let mut lid = was;
            match was.motion {
                Motion::Opening => {
                    lid.open = (was.open + STEP).min(1.0);
                    if lid.open >= 1.0 {
                        lid.motion = Motion::Open;
                    }
                }
                Motion::Open => {}
                Motion::Closing => lid.open = (was.open - STEP).max(0.0),
            }
            // Neighbors look again when the lid leaves one end or reaches the other.
            let ends = |open: f32| open <= 0.0 || open >= 1.0;
            if lid.open != was.open && (ends(was.open) || ends(lid.open)) {
                let end = Dir::ALL[usize::from(lid.dir ^ 1)];
                self.with_level(|l| {
                    if lid.open > 0.0 {
                        l.open_lid(pos, end);
                    }
                    magnetite_block::update_neighbour_shapes(l, pos, state, flags::ALL, 512);
                    magnetite_block::update_neighbors_at(l, pos, state);
                });
            }
            if lid.open > was.open {
                let (from, to) = (f64::from(was.open), f64::from(lid.open));
                let area = lid_sweep(foot(pos), 1.0, lid.dir, from, to);
                self.lid_push(&area, along(lid.dir, to - from + CLEAR));
            }
            if lid.open > 0.0 {
                self.dims.cur.lids.0.insert(pos, lid);
            }
        }
    }
}
