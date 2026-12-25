use crate::dispatch::{CommandError, Ctx};
use crate::lang::{text, tr};
use crate::util::num;
use magnetite_entity::mth;

type R = Result<i32, CommandError>;

// Lowest and highest build y of the dimension of the source.
fn world_y(c: &Ctx) -> (i32, i32) {
    let id = magnetite_data::dims::id_of(&c.env.dim).unwrap_or(magnetite_data::dims::OVERWORLD);
    magnetite_data::dims::y_range(id)
}

fn spawn_y(c: &Ctx, x: f64, z: f64, max_h: i32) -> i32 {
    let min_y = world_y(c).0;
    let air = |y: i32| {
        c.server
            .block([x.floor() as i32, y, z.floor() as i32])
            .is_none_or(magnetite_data::blocks::is_air_state)
    };
    let mut y = max_h + 1;
    let mut air2 = air(y);
    y -= 1;
    let mut air1 = air(y);
    while y > min_y {
        y -= 1;
        let cur = air(y);
        if !cur && air1 && air2 {
            return y + 1;
        }
        air2 = air1;
        air1 = cur;
    }
    max_h + 1
}

fn safe(c: &Ctx, x: f64, z: f64, max_h: i32) -> bool {
    let y = spawn_y(c, x, z, max_h) - 1;
    let Some(state) = c.server.block([x.floor() as i32, y, z.floor() as i32]) else {
        return false;
    };
    let name = magnetite_data::blocks::block_of_state(state).map_or("", |b| b.name);
    y < max_h
        && magnetite_data::blocks::fluid(state) == magnetite_data::blocks::Fluid::None
        && crate::cond::in_tag("block", "entities_can_teleport_to", name)
}

pub fn spreadplayers(c: &mut Ctx) -> R {
    let center = crate::args::coords(c.arg("center").unwrap_or(""), 2)?;
    let base = [c.source.pos[0], c.source.pos[2]];
    let cx = match center[0] {
        crate::args::Coord::Abs(v, _) | crate::args::Coord::Local(v) => v,
        crate::args::Coord::Rel(v) => base[0] + v,
    };
    let cz = match center[1] {
        crate::args::Coord::Abs(v, _) | crate::args::Coord::Local(v) => v,
        crate::args::Coord::Rel(v) => base[1] + v,
    };
    let dist: f64 = c
        .arg("spreadDistance")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0.0);
    let range: f64 = c
        .arg("maxRange")
        .and_then(|v| v.parse().ok())
        .unwrap_or(1.0);
    let teams = c.arg("respectTeams") == Some("true");
    let max_h: i32 = c
        .arg("maxHeight")
        .and_then(|v| v.parse().ok())
        .unwrap_or(world_y(c).1 + 1);
    let min_y = world_y(c).0;
    if max_h < min_y {
        return Err(tr(
            "commands.spreadplayers.failed.invalid.height",
            vec![num(max_h), num(min_y)],
        )
        .into());
    }
    let targets = c.targets("targets", false, false)?;
    let team_of = |c: &Ctx, t: &crate::selector::Target| -> Option<String> {
        if !t.is_player() {
            return None;
        }
        c.server
            .cmd()
            .scoreboard
            .team_of(&t.name)
            .map(|x| x.name.clone())
    };
    let mut keys: Vec<Option<String>> = Vec::new();
    if teams {
        for t in &targets {
            let k = team_of(c, t);
            if !keys.contains(&k) {
                keys.push(k);
            }
        }
    }
    let count = if teams { keys.len() } else { targets.len() };
    let mut rng = crate::numbers::Rng::from_clock();
    let (min_x, min_z, max_x, max_z) = (cx - range, cz - range, cx + range, cz + range);
    let mut pos: Vec<[f64; 2]> = (0..count)
        .map(|_| {
            [
                min_x + rng.double() * (max_x - min_x),
                min_z + rng.double() * (max_z - min_z),
            ]
        })
        .collect();
    let mut min_dist = f64::MAX;
    let mut iteration = 0;
    let mut collide = true;
    while iteration < 10000 && collide {
        collide = false;
        min_dist = f64::MAX;
        for i in 0..pos.len() {
            let mut n = 0;
            let mut avg = [0.0f64; 2];
            for j in 0..pos.len() {
                if i == j {
                    continue;
                }
                let d = ((pos[i][0] - pos[j][0]).powi(2) + (pos[i][1] - pos[j][1]).powi(2)).sqrt();
                min_dist = min_dist.min(d);
                if d < dist {
                    n += 1;
                    avg[0] += pos[j][0] - pos[i][0];
                    avg[1] += pos[j][1] - pos[i][1];
                }
            }
            if n > 0 {
                avg[0] /= n as f64;
                avg[1] /= n as f64;
                let len = (avg[0] * avg[0] + avg[1] * avg[1]).sqrt();
                if len > 0.0 {
                    pos[i][0] -= avg[0] / len;
                    pos[i][1] -= avg[1] / len;
                } else {
                    pos[i] = [
                        min_x + rng.double() * (max_x - min_x),
                        min_z + rng.double() * (max_z - min_z),
                    ];
                }
                collide = true;
            }
            let (ox, oz) = (pos[i][0], pos[i][1]);
            pos[i][0] = mth::clamp(ox, min_x, max_x);
            pos[i][1] = mth::clamp(oz, min_z, max_z);
            if pos[i] != [ox, oz] {
                collide = true;
            }
        }
        if !collide {
            for p in pos.iter_mut() {
                if !safe(c, p[0], p[1], max_h) {
                    *p = [
                        min_x + rng.double() * (max_x - min_x),
                        min_z + rng.double() * (max_z - min_z),
                    ];
                    collide = true;
                }
            }
        }
        iteration += 1;
    }
    if min_dist == f64::MAX {
        min_dist = 0.0;
    }
    let args = |d: f64| {
        vec![
            num(count),
            text(cx.to_string()),
            text(cz.to_string()),
            text(format!("{d:.2}")),
        ]
    };
    if iteration >= 10000 {
        let key = if teams {
            "commands.spreadplayers.failed.teams"
        } else {
            "commands.spreadplayers.failed.entities"
        };
        return Err(tr(key, args(min_dist)).into());
    }
    let mut avg = 0.0;
    let mut next = 0;
    for t in &targets {
        let idx = if teams {
            keys.iter().position(|k| *k == team_of(c, t)).unwrap_or(0)
        } else {
            next += 1;
            next - 1
        };
        let p = pos[idx];
        let y = spawn_y(c, p[0], p[1], max_h);
        c.server.teleport(
            t.id,
            [p[0].floor() + 0.5, y as f64, p[1].floor() + 0.5],
            None,
        );
        let closest = pos
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != idx)
            .map(|(_, q)| ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)).sqrt())
            .fold(f64::MAX, f64::min);
        if closest != f64::MAX {
            avg += closest;
        }
    }
    let d = if targets.len() < 2 {
        0.0
    } else {
        avg / targets.len() as f64
    };
    let key = if teams {
        "commands.spreadplayers.success.teams"
    } else {
        "commands.spreadplayers.success.entities"
    };
    c.ok(tr(key, args(d)), true);
    Ok(count as i32)
}
