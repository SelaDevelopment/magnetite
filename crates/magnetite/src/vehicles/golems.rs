// Golems and withers built from blocks.

use crate::game::Game;
use magnetite_block::pattern::{Build, Found};
use magnetite_block::{Level as _, flags, set_block, state, update_neighbors_at};
use magnetite_entity::birth::SpawnReason;
use magnetite_entity::fresh::Fresh;
use magnetite_entity::spawned;

/// Event of a block that breaks.
const BREAKS: i32 = 2001;

/// What comes alive and where.
pub(crate) struct Birth {
    /// The blocks it is built from.
    pub build: Build,
    /// Its type.
    pub kind: &'static str,
    /// Why it spawns.
    pub reason: SpawnReason,
    /// Block it stands in.
    pub foot: [i32; 3],
    /// Height above that block.
    pub lift: f64,
    /// How far players see it come alive.
    pub range: f64,
}

/// Turns a build into a mob. Nothing happens when plugins refuse it.
pub(crate) fn come_alive(
    game: &mut Game,
    birth: &Birth,
    found: &Found,
    shape: impl FnOnce(&mut Fresh),
) -> Option<i32> {
    let cells = birth.build.cells(found);
    let [x, y, z] = birth.foot.map(f64::from);
    let at = [x + 0.5, y + birth.lift, z + 0.5];
    let fresh = game.constructed(birth.kind, at, birth.reason, &cells, |e| {
        (e.yaw, e.pitch) = (0.0, 0.0);
        (e.body_yaw, e.head_yaw) = (0.0, 0.0);
        shape(e);
    })?;
    // The blocks break without telling their neighbours.
    game.with_level(|l| {
        for &p in &cells {
            let old = l.block(p);
            if !state::is_air(old) {
                set_block(l, p, 0, flags::CLIENTS);
                l.level_event(BREAKS, p, old as i32);
            }
        }
    });
    let id = game.add_entity(spawned(fresh));
    game.summoned_near(id, birth.range);
    game.with_level(|l| {
        for &p in &cells {
            update_neighbors_at(l, p, 0);
        }
    });
    Some(id)
}

fn try_pumpkin(game: &mut Game, pos: [i32; 3]) {
    if let Some(found) = Build::Snow.find(&|p| game.bs(p), pos) {
        let birth = Birth {
            build: Build::Snow,
            kind: "minecraft:snow_golem",
            reason: SpawnReason::BuildSnowman,
            foot: found.at(0, 2),
            lift: 0.05,
            range: 5.0,
        };
        come_alive(game, &birth, &found, |_| {});
        return;
    }
    if let Some(found) = Build::Iron.find(&|p| game.bs(p), pos) {
        let birth = Birth {
            build: Build::Iron,
            kind: "minecraft:iron_golem",
            reason: SpawnReason::BuildIronGolem,
            foot: found.at(1, 2),
            lift: 0.05,
            range: 5.0,
        };
        come_alive(game, &birth, &found, |e| e.mark_player_made());
        return;
    }
    crate::mob_gear::try_copper_golem(game, pos);
}

/// Turns a build into a wither once its last skull is placed.
pub(crate) fn skull_placed(game: &mut Game, pos: [i32; 3]) {
    if !Build::Wither.is_head(game.bs(pos)) || crate::survival::rules::difficulty() == 0 {
        return;
    }
    let Some(found) = Build::Wither.find(&|p| game.bs(p), pos) else {
        return;
    };
    let birth = Birth {
        build: Build::Wither,
        kind: "minecraft:wither",
        reason: SpawnReason::BuildWither,
        foot: found.at(1, 2),
        lift: 0.55,
        range: 50.0,
    };
    let yaw = if found.forwards.axis() == "x" {
        0.0
    } else {
        90.0
    };
    come_alive(game, &birth, &found, |e| {
        (e.yaw, e.body_yaw) = (yaw, yaw);
        e.charge_wither();
    });
}

/// True for a block that may finish an iron golem.
pub(crate) fn is_head(state: u32) -> bool {
    Build::Iron.is_head(state)
}

/// Looks for golems around changed blocks that now hold a pumpkin.
pub(crate) fn scan(game: &mut Game, changed: &[magnetite_light::BlockChange]) {
    for ch in changed {
        let now = game.bs(ch.pos);
        if Build::Iron.is_head(now) && state::name(ch.old) != state::name(now) {
            try_pumpkin(game, ch.pos);
        }
    }
}

#[cfg(test)]
#[path = "golem_tests.rs"]
mod tests;
