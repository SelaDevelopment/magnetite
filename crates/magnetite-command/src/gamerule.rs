use crate::dispatch::{CommandError, Ctx};
use crate::lang::{text, tr};
use crate::util::err;

type R = Result<i32, CommandError>;

pub fn gamerule(c: &mut Ctx) -> R {
    use crate::rules::{GameRules, RULES, index_of};
    let lits = c.lits();
    let name = lits.get(1).copied().unwrap_or("");
    let i = index_of(name)
        .filter(|&i| RULES[i].enabled())
        .ok_or_else(|| err("command.unknown.command"))?;
    let id = RULES[i].id;
    match c.arg("value") {
        None => {
            let v = c.server.cmd().rules.get(i);
            c.ok(
                tr("commands.gamerule.query", vec![text(id), text(v.text())]),
                false,
            );
            Ok(v.result())
        }
        Some(raw) => {
            let v = GameRules::parse(i, raw).ok_or_else(|| err("argument.integer.invalid"))?;
            if c.server.cmd().rules.get(i) == v {
                return Err(tr("commands.gamerule.not_set", vec![text(id), text(v.text())]).into());
            }
            let Some(v) = crate::events::rule_change(c.source.player, i, v) else {
                return Ok(0);
            };
            c.server.cmd_mut().rules.set(i, v);
            c.server.rule_changed(id, &v.text());
            c.ok(
                tr("commands.gamerule.set", vec![text(id), text(v.text())]),
                true,
            );
            Ok(v.result())
        }
    }
}
