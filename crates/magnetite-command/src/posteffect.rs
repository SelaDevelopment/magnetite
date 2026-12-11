use crate::dispatch::{CommandError, Ctx};
use crate::lang::{text, tr};
use crate::util::{err, num};

type R = Result<i32, CommandError>;

pub fn posteffect(c: &mut Ctx) -> R {
    let lits = c.lits();
    let mode = lits.get(1).copied().unwrap_or("list");
    if mode == "list" {
        let t = c.targets("target", true, true)?.remove(0);
        let list = c
            .server
            .cmd()
            .post_effects
            .get(&t.uuid)
            .cloned()
            .unwrap_or_default();
        if list.is_empty() {
            c.ok(
                tr("commands.posteffect.list.empty", vec![text(&t.name)]),
                false,
            );
        } else {
            c.ok(
                tr(
                    "commands.posteffect.list.success",
                    vec![text(&t.name), num(list.len()), text(list.join(", "))],
                ),
                false,
            );
        }
        return Ok(list.len() as i32);
    }
    let targets = c.targets("targets", true, false)?;
    let effect = c
        .arg("posteffect")
        .map(crate::state::normalize)
        .unwrap_or_default();
    let mut changed = Vec::new();
    for t in &targets {
        let list = c.server.cmd_mut().post_effects.entry(t.uuid).or_default();
        let did = match mode {
            "add" => {
                if list.contains(&effect) {
                    false
                } else {
                    list.push(effect.clone());
                    true
                }
            }
            "remove" => {
                let before = list.len();
                list.retain(|e| *e != effect);
                list.len() != before
            }
            _ => {
                let had = !list.is_empty();
                list.clear();
                had
            }
        };
        if did {
            let packet = magnetite_protocol::packets::play::PostEffectsPlay {
                effects: c
                    .server
                    .cmd()
                    .post_effects
                    .get(&t.uuid)
                    .cloned()
                    .unwrap_or_default(),
            };
            c.server.cmd_mut().out.send(t.uuid, &packet);
            changed.push(t);
        }
    }
    if changed.is_empty() {
        return Err(err(&format!("commands.posteffect.{mode}.failed")));
    }
    let mut args = Vec::new();
    if mode != "clear" {
        args.push(text(&effect));
    }
    let one = changed.len() == 1;
    args.push(if one {
        text(&changed[0].name)
    } else {
        num(changed.len())
    });
    let key = format!(
        "commands.posteffect.{mode}.success.{}",
        if one { "single" } else { "multiple" }
    );
    // The single form names the effect first and the player second.
    c.ok(tr(&key, args), true);
    Ok(changed.len() as i32)
}
