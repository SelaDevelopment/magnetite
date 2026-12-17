// Caravans of llamas and schools of fish as plugins see and change them.

use super::Val;
use crate::game::{Game, GameEntity};
use magnetite_entity::mob::herd::{caravans, schools};

fn id_of(id: Option<i32>) -> Val {
    Val::Long(i64::from(id.unwrap_or(-1)))
}

/// Reads a link of a llama or a fish.
pub(super) fn read(e: &GameEntity, key: &str) -> Option<Val> {
    let kind = e.kind.name;
    Some(match key {
        "caravan_head" if caravans(kind) => id_of(e.links().ahead),
        "caravan_tail" if caravans(kind) => id_of(e.links().behind),
        "school_leader" if schools(kind) => id_of(e.links().ahead),
        "school_size" if schools(kind) => Val::Long(i64::from(e.links().size)),
        _ => return None,
    })
}

/// True for the links a plugin changes.
pub(super) fn is_link(key: &str) -> bool {
    matches!(key, "caravan_head" | "school_leader")
}

/// Puts an animal behind another one or lets it go.
pub(super) fn link(game: &mut Game, id: i32, key: &str, v: &Val) -> Option<()> {
    let leader = v.int()?;
    let caravan = key == "caravan_head";
    let fits = |e: &GameEntity| {
        let kind = e.kind.name;
        if caravan {
            caravans(kind)
        } else {
            schools(kind)
        }
    };
    game.entities.get(id).filter(|e| fits(e))?;
    if leader < 0 {
        game.leave_herd(id);
        return Some(());
    }
    let ahead = game.entities.get(leader).filter(|e| fits(e))?;
    if leader == id {
        return None;
    }
    let mut theirs = ahead.links();
    if theirs.behind == Some(id) {
        return Some(());
    }
    game.leave_herd(id);
    // Leaving changes the size when both ends are the same.
    theirs.size = game.entities.get(leader)?.links().size;
    if caravan {
        theirs.behind = Some(id);
    } else {
        theirs.size += 1;
    }
    game.entities.get_mut(leader)?.set_links(theirs);
    let e = game.entities.get_mut(id)?;
    let mut mine = e.links();
    mine.ahead = Some(leader);
    e.set_links(mine);
    Some(())
}
