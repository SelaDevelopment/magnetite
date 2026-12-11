use crate::dispatch::{CommandError, Ctx};
use crate::lang::{text, tr};
use crate::util::{err, num};

type R = Result<i32, CommandError>;

fn ms(nanos: f64) -> String {
    format!("{:.1}", nanos / 1.0e6)
}

pub fn tick(c: &mut Ctx) -> R {
    let lits = c.lits();
    match lits.get(1).copied().unwrap_or("") {
        "rate" => {
            let v: f32 = c.arg("rate").and_then(|s| s.parse().ok()).unwrap_or(20.0);
            c.server.cmd_mut().tick.set_rate(v);
            c.ok(
                tr("commands.tick.rate.success", vec![text(format!("{v:.1}"))]),
                true,
            );
            Ok(v as i32)
        }
        "freeze" | "unfreeze" => {
            let freeze = lits[1] == "freeze";
            let t = &mut c.server.cmd_mut().tick;
            if freeze {
                t.stop_sprint();
                t.stop_step();
            }
            t.set_frozen(freeze);
            c.ok(
                tr(
                    if freeze {
                        "commands.tick.status.frozen"
                    } else {
                        "commands.tick.status.running"
                    },
                    vec![],
                ),
                true,
            );
            Ok(i32::from(freeze))
        }
        "step" => {
            if lits.get(2) == Some(&"stop") {
                if !c.server.cmd_mut().tick.stop_step() {
                    return Err(err("commands.tick.step.stop.fail"));
                }
                c.ok(tr("commands.tick.step.stop.success", vec![]), true);
                return Ok(1);
            }
            let n = c.arg("time").and_then(crate::args::ticks).unwrap_or(1);
            if !c.server.cmd_mut().tick.step(n) {
                return Err(err("commands.tick.step.fail"));
            }
            c.ok(tr("commands.tick.step.success", vec![num(n)]), true);
            Ok(1)
        }
        "sprint" => {
            if lits.get(2) == Some(&"stop") {
                if !c.server.cmd_mut().tick.stop_sprint() {
                    return Err(err("commands.tick.sprint.stop.fail"));
                }
                c.ok(tr("commands.tick.sprint.stop.success", vec![]), true);
                return Ok(1);
            }
            let n = c.arg("time").and_then(crate::args::ticks).unwrap_or(1);
            if c.server.cmd_mut().tick.start_sprint(n) {
                c.ok(tr("commands.tick.sprint.stop.success", vec![]), true);
            }
            c.ok(tr("commands.tick.status.sprinting", vec![]), true);
            Ok(1)
        }
        _ => {
            let r = c.server.tps();
            let t = c.server.cmd().tick.clone();
            let busy = ms(r.mspt[0] * 1.0e6);
            let rate = format!("{:.1}", t.rate);
            if t.sprinting() {
                c.ok(tr("commands.tick.status.sprinting", vec![]), false);
                c.ok(
                    tr(
                        "commands.tick.query.rate.sprinting",
                        vec![text(&rate), text(&busy)],
                    ),
                    false,
                );
            } else {
                let key = if t.frozen {
                    "commands.tick.status.frozen"
                } else if (t.nanos_per_tick() as f64) < r.mspt[0] * 1.0e6 {
                    "commands.tick.status.lagging"
                } else {
                    "commands.tick.status.running"
                };
                c.ok(tr(key, vec![]), false);
                c.ok(
                    tr(
                        "commands.tick.query.rate.running",
                        vec![
                            text(&rate),
                            text(&busy),
                            text(ms(t.nanos_per_tick() as f64)),
                        ],
                    ),
                    false,
                );
            }
            c.ok(
                tr(
                    "commands.tick.query.percentiles",
                    vec![
                        text(format!("{:.1}", r.percentiles[0])),
                        text(format!("{:.1}", r.percentiles[1])),
                        text(format!("{:.1}", r.percentiles[2])),
                        num(100),
                    ],
                ),
                false,
            );
            Ok(t.rate as i32)
        }
    }
}
