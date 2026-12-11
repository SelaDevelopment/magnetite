use crate::dispatch::{CommandError, Ctx};
use crate::lang::{text, tr};
use crate::util::{component, err, join, num};
use magnetite_text::Component;

type R = Result<i32, CommandError>;

fn bar(c: &Ctx) -> Result<crate::bossbar::Bar, CommandError> {
    let id = crate::state::normalize(c.arg("id").unwrap_or(""));
    c.server
        .cmd()
        .bossbars
        .get(&id)
        .cloned()
        .ok_or_else(|| CommandError::from(tr("commands.bossbar.unknown", vec![text(id)])))
}

pub fn bossbar(c: &mut Ctx) -> R {
    let lits = c.lits();
    let id = crate::state::normalize(c.arg("id").unwrap_or(""));
    match lits.get(1).copied().unwrap_or("") {
        "add" => {
            if c.server.cmd().bossbars.get(&id).is_some() {
                return Err(tr("commands.bossbar.create.failed", vec![text(&id)]).into());
            }
            let name = component(c.arg("name").unwrap_or(""));
            c.server.cmd_mut().bossbars.create(&id, name);
            let b = bar(c)?;
            c.ok(
                tr("commands.bossbar.create.success", vec![b.display_name()]),
                true,
            );
            Ok(c.server.cmd().bossbars.bars.len() as i32)
        }
        "remove" => {
            let b = bar(c)?;
            c.server.cmd_mut().bossbars.clear_players(&id);
            c.server.cmd_mut().bossbars.remove(&id);
            c.ok(
                tr("commands.bossbar.remove.success", vec![b.display_name()]),
                true,
            );
            Ok(c.server.cmd().bossbars.bars.len() as i32)
        }
        "list" => {
            let list: Vec<Component> = c
                .server
                .cmd()
                .bossbars
                .bars
                .values()
                .map(|b| b.display_name())
                .collect();
            let n = list.len() as i32;
            if list.is_empty() {
                c.ok(tr("commands.bossbar.list.bars.none", vec![]), false);
            } else {
                c.ok(
                    tr("commands.bossbar.list.bars.some", vec![num(n), join(list)]),
                    false,
                );
            }
            Ok(n)
        }
        "get" => {
            let b = bar(c)?;
            let d = b.display_name();
            match lits.get(2).copied().unwrap_or("") {
                "value" => {
                    c.ok(
                        tr("commands.bossbar.get.value", vec![d, num(b.value)]),
                        true,
                    );
                    Ok(b.value)
                }
                "max" => {
                    c.ok(tr("commands.bossbar.get.max", vec![d, num(b.max)]), true);
                    Ok(b.max)
                }
                "visible" => {
                    let k = if b.visible {
                        "commands.bossbar.get.visible.visible"
                    } else {
                        "commands.bossbar.get.visible.hidden"
                    };
                    c.ok(tr(k, vec![d]), true);
                    Ok(i32::from(b.visible))
                }
                _ => {
                    if b.players.is_empty() {
                        c.ok(tr("commands.bossbar.get.players.none", vec![d]), true);
                    } else {
                        let names: Vec<Component> = c
                            .server
                            .players()
                            .iter()
                            .filter(|p| b.players.contains(&p.uuid))
                            .map(|p| text(&p.name))
                            .collect();
                        c.ok(
                            tr(
                                "commands.bossbar.get.players.some",
                                vec![d, num(b.players.len()), join(names)],
                            ),
                            true,
                        );
                    }
                    Ok(b.players.len() as i32)
                }
            }
        }
        _ => bossbar_set(c, &lits, &id),
    }
}

fn bossbar_set(c: &mut Ctx, lits: &[&str], id: &str) -> R {
    let b = bar(c)?;
    let d = b.display_name();
    let last = c.last().to_owned();
    match lits.get(3).copied().unwrap_or("") {
        "name" => {
            let n = component(&last);
            if b.name == n {
                return Err(err("commands.bossbar.set.name.unchanged"));
            }
            c.server.cmd_mut().bossbars.set_name(id, n);
            let d = bar(c)?.display_name();
            c.ok(tr("commands.bossbar.set.name.success", vec![d]), true);
            Ok(0)
        }
        "color" => {
            let i = crate::bossbar::COLORS
                .iter()
                .position(|x| *x == last)
                .unwrap_or(6);
            if b.color == i {
                return Err(err("commands.bossbar.set.color.unchanged"));
            }
            c.server.cmd_mut().bossbars.set_color(id, i);
            let d = bar(c)?.display_name();
            c.ok(tr("commands.bossbar.set.color.success", vec![d]), true);
            Ok(0)
        }
        "style" => {
            let i = crate::bossbar::STYLES
                .iter()
                .position(|x| *x == last)
                .unwrap_or(0);
            if b.style == i {
                return Err(err("commands.bossbar.set.style.unchanged"));
            }
            c.server.cmd_mut().bossbars.set_style(id, i);
            c.ok(tr("commands.bossbar.set.style.success", vec![d]), true);
            Ok(0)
        }
        "value" => {
            let v: i32 = last.parse().unwrap_or(0);
            if b.value == v {
                return Err(err("commands.bossbar.set.value.unchanged"));
            }
            c.server.cmd_mut().bossbars.set_value(id, v);
            c.ok(
                tr("commands.bossbar.set.value.success", vec![d, num(v)]),
                true,
            );
            Ok(v)
        }
        "max" => {
            let v: i32 = last.parse().unwrap_or(1);
            if b.max == v {
                return Err(err("commands.bossbar.set.max.unchanged"));
            }
            c.server.cmd_mut().bossbars.set_max(id, v);
            c.ok(
                tr("commands.bossbar.set.max.success", vec![d, num(v)]),
                true,
            );
            Ok(v)
        }
        "visible" => {
            let v = last == "true";
            if b.visible == v {
                return Err(err(if v {
                    "commands.bossbar.set.visibility.unchanged.visible"
                } else {
                    "commands.bossbar.set.visibility.unchanged.hidden"
                }));
            }
            c.server.cmd_mut().bossbars.set_visible(id, v);
            c.ok(
                tr(
                    if v {
                        "commands.bossbar.set.visible.success.visible"
                    } else {
                        "commands.bossbar.set.visible.success.hidden"
                    },
                    vec![d],
                ),
                true,
            );
            Ok(0)
        }
        _ => {
            let targets = if c.arg("targets").is_some() {
                c.targets("targets", true, false).unwrap_or_default()
            } else {
                Vec::new()
            };
            let uuids: Vec<uuid::Uuid> = targets.iter().map(|t| t.uuid).collect();
            if !c.server.cmd_mut().bossbars.set_players(id, &uuids) {
                return Err(err("commands.bossbar.set.players.unchanged"));
            }
            if targets.is_empty() {
                c.ok(
                    tr("commands.bossbar.set.players.success.none", vec![d]),
                    true,
                );
            } else {
                let names = join(targets.iter().map(|t| text(&t.name)).collect());
                c.ok(
                    tr(
                        "commands.bossbar.set.players.success.some",
                        vec![d, num(targets.len()), names],
                    ),
                    true,
                );
            }
            Ok(targets.len() as i32)
        }
    }
}
