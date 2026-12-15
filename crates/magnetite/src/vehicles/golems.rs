// Snow golems, iron golems and withers built from blocks.

use crate::game::Game;
use magnetite_block::flags;
use magnetite_entity::birth::SpawnReason;
use magnetite_protocol::types::MetaValue;
use magnetite_world::ChunkPos;

fn name_at(game: &Game, p: [i32; 3]) -> &'static str {
    let Some(cell) = game.chunks.get(&ChunkPos::new(p[0] >> 4, p[2] >> 4)) else {
        return "";
    };
    // Safe because the commit phase runs while no stage touches chunks.
    let c = unsafe { cell.get() };
    magnetite_block::state::name(c.block((p[0] & 15) as usize, p[1], (p[2] & 15) as usize))
}

fn is(game: &Game, p: [i32; 3], names: &[&str]) -> bool {
    let n = name_at(game, p);
    names.contains(&n)
}

fn clear(game: &mut Game, cells: &[[i32; 3]]) {
    game.with_level(|l| {
        for &c in cells {
            magnetite_block::set_block(l, c, 0, flags::ALL);
        }
    });
}

fn off(p: [i32; 3], d: [i32; 3], k: i32) -> [i32; 3] {
    [p[0] + d[0] * k, p[1] + d[1] * k, p[2] + d[2] * k]
}

const AXES: [[i32; 3]; 2] = [[1, 0, 0], [0, 0, 1]];

fn try_pumpkin(game: &mut Game, pos: [i32; 3]) {
    let down = |k: i32| off(pos, [0, -1, 0], k);
    if is(game, down(1), &["minecraft:snow_block"]) && is(game, down(2), &["minecraft:snow_block"])
    {
        clear(game, &[pos, down(1), down(2)]);
        let at = [
            pos[0] as f64 + 0.5,
            pos[1] as f64 - 1.95,
            pos[2] as f64 + 0.5,
        ];
        if let Some(id) = game.spawn_kind("minecraft:snow_golem", at, SpawnReason::BuildSnowman) {
            game.summoned_near(id, 5.0);
        }
        return;
    }
    let iron = ["minecraft:iron_block"];
    for axis in AXES {
        let arms = [off(down(1), axis, -1), off(down(1), axis, 1)];
        let corners = [off(pos, axis, -1), off(pos, axis, 1)];
        let low = [off(down(2), axis, -1), off(down(2), axis, 1)];
        let ok = is(game, down(1), &iron)
            && is(game, down(2), &iron)
            && arms.iter().all(|&a| is(game, a, &iron))
            && corners
                .iter()
                .chain(low.iter())
                .all(|&a| is(game, a, &["minecraft:air"]));
        if ok {
            let mut cells = vec![pos, down(1), down(2)];
            cells.extend(arms);
            clear(game, &cells);
            let at = [
                pos[0] as f64 + 0.5,
                pos[1] as f64 - 2.95,
                pos[2] as f64 + 0.5,
            ];
            if let Some(id) =
                game.spawn_kind("minecraft:iron_golem", at, SpawnReason::BuildIronGolem)
            {
                game.summoned_near(id, 5.0);
            }
            return;
        }
    }
    crate::mob_gear::try_copper_golem(game, pos);
}

fn is_skull(game: &Game, p: [i32; 3]) -> bool {
    is(
        game,
        p,
        &[
            "minecraft:wither_skeleton_skull",
            "minecraft:wither_skeleton_wall_skull",
        ],
    )
}

fn try_wither(game: &mut Game, pos: [i32; 3]) {
    let base = ["minecraft:soul_sand", "minecraft:soul_soil"];
    for axis in AXES {
        for shift in -1..=1 {
            let c = off(pos, axis, -shift);
            let down = |k: i32| off(c, [0, -1, 0], k);
            let heads = [off(c, axis, -1), c, off(c, axis, 1)];
            let arms = [off(down(1), axis, -1), down(1), off(down(1), axis, 1)];
            let low = [off(down(2), axis, -1), off(down(2), axis, 1)];
            let ok = heads.iter().all(|&h| is_skull(game, h))
                && arms.iter().all(|&a| is(game, a, &base))
                && is(game, down(2), &base)
                && low.iter().all(|&a| is(game, a, &["minecraft:air"]));
            if ok {
                let mut cells: Vec<[i32; 3]> = heads.to_vec();
                cells.extend(arms);
                cells.push(down(2));
                clear(game, &cells);
                let at = [
                    c[0] as f64 + 0.5,
                    down(2)[1] as f64 + 0.55,
                    c[2] as f64 + 0.5,
                ];
                if let Some(id) = game.spawn_kind("minecraft:wither", at, SpawnReason::BuildWither)
                {
                    if let Some(e) = game.entities.get_mut(id) {
                        e.yaw = if axis[0] != 0 { 0.0 } else { 90.0 };
                        e.meta.set(19, MetaValue::Int(220));
                    }
                    game.summoned_near(id, 50.0);
                }
                return;
            }
        }
    }
}

/// Checks changed positions for a placed pumpkin or wither skull completing a pattern.
pub(crate) fn scan(game: &mut Game, changed: &[magnetite_light::BlockChange]) {
    for ch in changed {
        match name_at(game, ch.pos) {
            "minecraft:carved_pumpkin" | "minecraft:jack_o_lantern" => try_pumpkin(game, ch.pos),
            "minecraft:wither_skeleton_skull" | "minecraft:wither_skeleton_wall_skull" => {
                try_wither(game, ch.pos);
            }
            _ => {}
        }
    }
}
