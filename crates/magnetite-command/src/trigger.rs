use crate::dispatch::{CommandError, Ctx};
use crate::lang::tr;
use crate::scoreboard::objective;
use crate::util::{err, num};

type R = Result<i32, CommandError>;

pub fn trigger(c: &mut Ctx) -> R {
    let p = c.player()?;
    let o = objective(c, "objective", false)?;
    if o.criteria != "trigger" {
        return Err(err("commands.trigger.failed.invalid"));
    }
    let primed = c
        .server
        .cmd()
        .scoreboard
        .get(&p.name, &o.name)
        .is_some_and(|s| !s.locked);
    if !primed {
        return Err(err("commands.trigger.failed.unprimed"));
    }
    let cur = c.server.cmd().scoreboard.value(&p.name, &o.name);
    c.server
        .cmd_mut()
        .scoreboard
        .set_locked(&p.name, &o.name, true);
    let lits = c.lits();
    let v: i32 = c.arg("value").and_then(|s| s.parse().ok()).unwrap_or(1);
    let (new, key, arg) = match lits.get(1).copied() {
        Some("set") => (v, "commands.trigger.set.success", Some(v)),
        Some("add") => (cur.wrapping_add(v), "commands.trigger.add.success", Some(v)),
        _ => (cur.wrapping_add(1), "commands.trigger.simple.success", None),
    };
    let shown = c.named(&p);
    c.server
        .cmd_mut()
        .scoreboard
        .set_score(&p.name, &o.name, new, Some(shown));
    let mut a = vec![o.formatted()];
    a.extend(arg.map(num));
    c.ok(tr(key, a), true);
    Ok(new)
}
