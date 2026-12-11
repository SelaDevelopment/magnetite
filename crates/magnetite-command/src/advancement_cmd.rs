use crate::dispatch::{CommandError, Ctx};
use crate::lang::{text, tr};
use crate::util::{failed, num};
use magnetite_text::Component;

type R = Result<i32, CommandError>;

fn adv_list(reg: &crate::advancement::Registry, id: &str, mode: &str) -> Vec<String> {
    match mode {
        "only" => vec![id.to_owned()],
        "from" => reg.descendants(id),
        "until" => reg.ancestors(id),
        _ => {
            let mut v: Vec<String> = reg.ancestors(id).into_iter().skip(1).collect();
            v.extend(reg.descendants(id));
            v
        }
    }
}

pub fn advancement(c: &mut Ctx) -> R {
    let lits = c.lits();
    let grant = lits.get(1) == Some(&"grant");
    let key = if grant { "grant" } else { "revoke" };
    let players = c.targets("targets", true, false)?;
    let reg = crate::advancement::registry();
    let mode = lits.get(2).copied().unwrap_or("everything").to_owned();
    let ids: Vec<String> = if mode == "everything" {
        reg.map.keys().cloned().collect()
    } else {
        let raw = crate::state::normalize(c.arg("advancement").unwrap_or(""));
        if !reg.map.contains_key(&raw) {
            return Err(failed("argument.advancement.id.invalid", text(&raw)));
        }
        adv_list(&reg, &raw, &mode)
    };
    let name_of = |id: &str| reg.map.get(id).map_or_else(|| text(id), |a| a.chat_name());
    let criterion = c.arg("criterion").map(str::to_owned);
    if let Some(crit) = &criterion {
        let a = &reg.map[&ids[0]];
        if !a.criteria.iter().any(|x| &x.name == crit) {
            return Err(tr(
                "commands.advancement.criterionNotFound",
                vec![name_of(&ids[0]), text(crit)],
            )
            .into());
        }
    }
    let mut changed: Vec<&crate::selector::Target> = Vec::new();
    for p in &players {
        let mut any = false;
        for id in &ids {
            let done = if grant {
                c.server.adv_award(p.id, id, criterion.as_deref())
            } else {
                c.server.adv_revoke(p.id, id, criterion.as_deref())
            };
            any |= done;
        }
        if any {
            changed.push(p);
        }
    }
    let who = |n: usize| -> Component {
        if n == 1 && players.len() == 1 {
            text(&players[0].name)
        } else {
            num(n)
        }
    };
    let (kind, args_head): (&str, Vec<Component>) = match &criterion {
        Some(cr) => ("criterion", vec![text(cr), name_of(&ids[0])]),
        None if ids.len() == 1 => ("one", vec![name_of(&ids[0])]),
        None => ("many", vec![num(ids.len())]),
    };
    let shape = |one_player: bool| {
        let to = if one_player { "one" } else { "many" };
        match kind {
            "one" | "many" => format!("commands.advancement.{key}.{kind}.to.{to}"),
            _ => format!("commands.advancement.{key}.criterion.to.{to}"),
        }
    };
    if changed.is_empty() {
        let one = players.len() == 1;
        let mut args = args_head;
        args.push(if one {
            text(&players[0].name)
        } else {
            num(players.len())
        });
        return Err(tr(&format!("{}.failure", shape(one)), args).into());
    }
    let one = changed.len() == 1;
    let mut args = args_head;
    args.push(if one {
        text(&changed[0].name)
    } else {
        who(changed.len())
    });
    c.ok(tr(&format!("{}.success", shape(one)), args), true);
    Ok(changed.len() as i32)
}
