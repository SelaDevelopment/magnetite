// Bone meal, the BonemealableBlock behaviour of every block that grows.

use super::capture::Capture;
use crate::level::{Fertilize, Level, Pos, flags};
use crate::plugin::{Grower, kinds, with_grower};

/// Applies bone meal to the block at a position. The stack is used up whenever this returns true.
pub fn bonemeal(level: &mut dyn Level, pos: Pos) -> bool {
    let state = level.block(pos);
    super::plants::bonemeal(level, pos, state)
        .or_else(|| super::spread::bonemeal(level, pos, state))
        .unwrap_or(false)
}

/// What came of bone meal used on a block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fertilized {
    /// The block was no valid target.
    No,
    /// The bone meal was used.
    Grew,
    /// A plugin cancelled the fertilize event, nothing changed.
    Cancelled,
}

/// Bone meal of a player, or minus one for a dispenser, offered to the fertilize event like Paper.
pub fn fertilize(
    level: &mut dyn Level,
    pos: Pos,
    player: i32,
    grow: impl FnOnce(&mut dyn Level) -> bool,
) -> Fertilized {
    let by = Grower {
        bonemeal: true,
        player,
    };
    let done = |ok: bool| if ok { Fertilized::Grew } else { Fertilized::No };
    if !crate::plugin::listening(kinds::BLOCK_FERTILIZE) {
        return done(with_grower(by, || grow(level)));
    }
    let mut capture = Capture::new(level);
    let ok = with_grower(by, || grow(&mut capture));
    let (changes, features) = capture.finish();
    // Features grow later where the host places them, so a capable host asks the event once.
    if !features.is_empty() {
        let back = match level.place_fertilized(pos, by, Fertilize { changes, features }) {
            Ok(()) => return done(ok),
            Err(back) => back,
        };
        if !set_fertilized(level, pos, player, back.changes) {
            return Fertilized::Cancelled;
        }
        with_grower(by, || {
            for (feature, at) in back.features {
                level.place_feature(&feature, at);
            }
        });
        return done(ok);
    }
    if !set_fertilized(level, pos, player, changes) {
        return Fertilized::Cancelled;
    }
    done(ok)
}

// Sets the blocks of a bone meal use after the fertilize event, false when it was cancelled.
fn set_fertilized(level: &mut dyn Level, pos: Pos, player: i32, changes: Vec<(Pos, u32)>) -> bool {
    if changes.is_empty() {
        return true;
    }
    let head = |p: &mut magnetite_entity::plugin_hooks::Payload| {
        p.pos(pos).int(player);
    };
    let Some(kept) = crate::plugin::block_list(kinds::BLOCK_FERTILIZE, head, &changes) else {
        return false;
    };
    for (p, s) in kept {
        crate::update::set_block(level, p, s, flags::ALL);
    }
    true
}
