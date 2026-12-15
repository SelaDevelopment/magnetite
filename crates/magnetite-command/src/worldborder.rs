use crate::dispatch::{CommandError, Ctx};
use crate::lang::{text, tr};
use crate::util::{err, num};

type R = Result<i32, CommandError>;

pub(crate) fn coord(co: crate::args::Coord, base: f64) -> f64 {
    match co {
        crate::args::Coord::Abs(v, _) => v,
        crate::args::Coord::Rel(v) => base + v,
        crate::args::Coord::Local(v) => v,
    }
}

pub fn worldborder(c: &mut Ctx) -> R {
    use crate::border::{MAX_CENTER, MAX_SIZE};
    let lits = c.lits();
    let b = c.server.cmd().border.clone();
    let f1 = |v: f64| format!("{v:.1}");
    let f2 = |v: f64| format!("{v:.2}");
    let secs = |t: i64| format!("{:.2}", t as f64 / 20.0);
    match lits.get(1).copied().unwrap_or("") {
        "get" => {
            let size = b.size();
            c.ok(
                tr("commands.worldborder.get", vec![text(format!("{size:.0}"))]),
                false,
            );
            Ok((size + 0.5).floor() as i32)
        }
        "set" | "add" => {
            let d: f64 = c
                .arg("distance")
                .and_then(|s| s.parse().ok())
                .unwrap_or(0.0);
            let time = c
                .arg("time")
                .and_then(crate::args::ticks)
                .map_or(0i64, i64::from);
            let add = lits[1] == "add";
            let target = if add { b.size() + d } else { d };
            let ticks = if add && c.arg("time").is_some() {
                b.lerp_time() + time
            } else {
                time
            };
            let cur = b.size();
            if cur == target {
                return Err(err("commands.worldborder.set.failed.nochange"));
            }
            if target < 1.0 {
                return Err(err("commands.worldborder.set.failed.small"));
            }
            if target > MAX_SIZE {
                return Err(tr(
                    "commands.worldborder.set.failed.big",
                    vec![text("5.9999968E7")],
                )
                .into());
            }
            if ticks > 0 {
                if !c.server.cmd_mut().border.lerp_size(cur, target, ticks) {
                    return Ok(0);
                }
                let key = if target > cur {
                    "commands.worldborder.set.grow"
                } else {
                    "commands.worldborder.set.shrink"
                };
                c.ok(tr(key, vec![text(f1(target)), text(secs(ticks))]), true);
            } else {
                if !c.server.cmd_mut().border.set_size(target) {
                    return Ok(0);
                }
                c.ok(
                    tr("commands.worldborder.set.immediate", vec![text(f1(target))]),
                    true,
                );
            }
            Ok((target - cur) as i32)
        }
        "center" => {
            let cs = crate::args::coords(c.arg("pos").unwrap_or(""), 2)?;
            let x = coord(cs[0], c.source.pos[0]);
            let z = coord(cs[1], c.source.pos[2]);
            if b.center_x == x && b.center_z == z {
                return Err(err("commands.worldborder.center.failed"));
            }
            if x.abs() > MAX_CENTER || z.abs() > MAX_CENTER {
                return Err(tr(
                    "commands.worldborder.set.failed.far",
                    vec![text("2.9999984E7")],
                )
                .into());
            }
            if !c.server.cmd_mut().border.set_center(x, z) {
                return Ok(0);
            }
            c.ok(
                tr(
                    "commands.worldborder.center.success",
                    vec![text(f2(x)), text(f2(z))],
                ),
                true,
            );
            Ok(0)
        }
        "damage" => {
            let v = c.last().parse::<f64>().unwrap_or(0.0) as f32 as f64;
            if lits.get(2) == Some(&"amount") {
                if b.damage_per_block == v {
                    return Err(err("commands.worldborder.damage.amount.failed"));
                }
                c.server.cmd_mut().border.set_damage_per_block(v);
                c.ok(
                    tr(
                        "commands.worldborder.damage.amount.success",
                        vec![text(f2(v))],
                    ),
                    true,
                );
            } else {
                if b.safe_zone == v {
                    return Err(err("commands.worldborder.damage.buffer.failed"));
                }
                c.server.cmd_mut().border.set_safe_zone(v);
                c.ok(
                    tr(
                        "commands.worldborder.damage.buffer.success",
                        vec![text(f2(v))],
                    ),
                    true,
                );
            }
            Ok(v as i32)
        }
        _ => {
            if lits.get(2) == Some(&"distance") {
                let v: i32 = c.last().parse().unwrap_or(0);
                if b.warning_blocks == v {
                    return Err(err("commands.worldborder.warning.distance.failed"));
                }
                c.server.cmd_mut().border.set_warning_blocks(v);
                c.ok(
                    tr(
                        "commands.worldborder.warning.distance.success",
                        vec![num(v)],
                    ),
                    true,
                );
                Ok(v)
            } else {
                let v = crate::args::ticks(c.last()).unwrap_or(0);
                if b.warning_time == v {
                    return Err(err("commands.worldborder.warning.time.failed"));
                }
                c.server.cmd_mut().border.set_warning_time(v);
                c.ok(
                    tr(
                        "commands.worldborder.warning.time.success",
                        vec![text(secs(v as i64))],
                    ),
                    true,
                );
                Ok(v)
            }
        }
    }
}
