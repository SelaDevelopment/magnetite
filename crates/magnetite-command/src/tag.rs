use crate::dispatch::{CommandError, Ctx};
use crate::lang::{text, tr};
use crate::util::{err, join, num};

type R = Result<i32, CommandError>;

pub fn tag(c: &mut Ctx) -> R {
    let targets = c.targets("targets", false, false)?;
    let lits = c.lits();
    let name = c.arg("name").unwrap_or("").to_owned();
    match lits.get(1).copied().unwrap_or("") {
        "add" | "remove" => {
            let add = lits[1] == "add";
            let mut changed = 0;
            for t in &targets {
                let mut set: std::collections::BTreeSet<String> =
                    c.server.cmd().tags_of(&t.uuid).into_iter().collect();
                if add && set.len() >= 1024 {
                    continue;
                }
                let did = if add {
                    set.insert(name.clone())
                } else {
                    set.remove(&name)
                };
                if did {
                    changed += 1;
                    c.server.cmd_mut().set_tags(t.uuid, set);
                }
            }
            if changed == 0 {
                return Err(err(if add {
                    "commands.tag.add.failed"
                } else {
                    "commands.tag.remove.failed"
                }));
            }
            let base = if add {
                "commands.tag.add.success"
            } else {
                "commands.tag.remove.success"
            };
            if targets.len() == 1 {
                c.ok(
                    tr(
                        &format!("{base}.single"),
                        vec![text(&name), text(&targets[0].name)],
                    ),
                    true,
                );
            } else {
                c.ok(
                    tr(
                        &format!("{base}.multiple"),
                        vec![text(&name), num(targets.len())],
                    ),
                    true,
                );
            }
            Ok(changed)
        }
        _ => {
            let mut all = std::collections::BTreeSet::new();
            for t in &targets {
                all.extend(c.server.cmd().tags_of(&t.uuid));
            }
            let single = targets.len() == 1;
            let who = if single {
                text(&targets[0].name)
            } else {
                num(targets.len())
            };
            let base = if single {
                "commands.tag.list.single"
            } else {
                "commands.tag.list.multiple"
            };
            if all.is_empty() {
                c.ok(tr(&format!("{base}.empty"), vec![who]), false);
            } else {
                let list = join(all.iter().map(text).collect());
                c.ok(
                    tr(&format!("{base}.success"), vec![who, num(all.len()), list]),
                    false,
                );
            }
            Ok(all.len() as i32)
        }
    }
}
