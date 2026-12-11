use crate::dispatch::{CommandError, Ctx};
use crate::lang::{text, tr};
use crate::util::{err, num};

type R = Result<i32, CommandError>;

pub fn schedule(c: &mut Ctx) -> R {
    let lits = c.lits();
    if lits.get(1) == Some(&"clear") {
        let id = crate::state::normalize(c.arg("function").unwrap_or(""));
        let n = c.server.cmd_mut().unschedule(&id);
        if n == 0 {
            return Err(tr("commands.schedule.cleared.failure", vec![text(&id)]).into());
        }
        c.ok(
            tr("commands.schedule.cleared.success", vec![num(n), text(&id)]),
            true,
        );
        return Ok(n as i32);
    }
    let raw = c.arg("function").unwrap_or("").to_owned();
    let time = c.arg("time").and_then(crate::args::ticks).unwrap_or(0);
    if time == 0 {
        return Err(err("commands.schedule.same_tick"));
    }
    let replace = !lits.contains(&"append");
    let tick_time = c.server.world().game_time + time as i64;
    let lib = &c.server.cmd().library;
    let (sid, key) = match raw.strip_prefix('#') {
        Some(t) => {
            let id = crate::state::normalize(t);
            if !lib.tags.contains_key(&id) {
                return Err(tr("argument.function.tag.unknown", vec![text(&id)]).into());
            }
            (format!("#{id}"), "commands.schedule.created.tag")
        }
        None => {
            let id = crate::state::normalize(&raw);
            let Some(f) = lib.function(&id) else {
                return Err(tr("argument.function.unknown", vec![text(&id)]).into());
            };
            if f.is_macro() {
                return Err(err("commands.schedule.macro"));
            }
            (id, "commands.schedule.created.function")
        }
    };
    c.server.cmd_mut().schedule(&sid, tick_time, replace);
    let shown = sid.strip_prefix('#').unwrap_or(&sid);
    c.ok(tr(key, vec![text(shown), num(time), num(tick_time)]), true);
    Ok(tick_time.rem_euclid(2147483647) as i32)
}
