use crate::dispatch::{CommandError, Ctx};
use crate::lang::{text, tr};
use crate::scoreboard::{Holder, Tracker, feedback, holders};
use crate::util::{component, err, join, num};
use magnetite_text::Component;

type R = Result<i32, CommandError>;

fn team_arg(c: &Ctx, arg: &str) -> Result<crate::score::Team, CommandError> {
    let n = c.arg(arg).unwrap_or("");
    c.server
        .cmd()
        .scoreboard
        .teams
        .get(n)
        .cloned()
        .ok_or_else(|| CommandError::from(tr("team.notFound", vec![text(n)])))
}

fn self_holder(c: &Ctx) -> Result<Holder, CommandError> {
    let id = c
        .source
        .player
        .ok_or_else(|| err("permissions.requires.entity"))?;
    c.server
        .entities()
        .into_iter()
        .find(|e| e.id == id)
        .map(|e| Holder {
            name: crate::util::holder_name(&e),
            display: text(&e.name),
        })
        .ok_or_else(|| err("permissions.requires.entity"))
}

pub fn team(c: &mut Ctx) -> R {
    let lits = c.lits();
    match lits.get(1).copied().unwrap_or("") {
        "list" => {
            if c.arg("team").is_none() {
                let list: Vec<Component> = c
                    .server
                    .cmd()
                    .scoreboard
                    .teams
                    .values()
                    .map(|t| t.formatted())
                    .collect();
                let n = list.len() as i32;
                if list.is_empty() {
                    c.ok(tr("commands.team.list.teams.empty", vec![]), false);
                } else {
                    c.ok(
                        tr("commands.team.list.teams.success", vec![num(n), join(list)]),
                        false,
                    );
                }
                return Ok(n);
            }
            let t = team_arg(c, "team")?;
            let n = t.players.len() as i32;
            if n == 0 {
                c.ok(
                    tr("commands.team.list.members.empty", vec![t.formatted()]),
                    false,
                );
            } else {
                let names = join(t.players.iter().map(text).collect());
                c.ok(
                    tr(
                        "commands.team.list.members.success",
                        vec![t.formatted(), num(n), names],
                    ),
                    false,
                );
            }
            Ok(n)
        }
        "add" => {
            let name = c.arg("team").unwrap_or("").to_owned();
            if c.server.cmd().scoreboard.teams.contains_key(&name) {
                return Err(err("commands.team.add.duplicate"));
            }
            let display = c.arg("displayName").map_or_else(|| text(&name), component);
            let sb = &mut c.server.cmd_mut().scoreboard;
            sb.add_team(&name);
            sb.modify_team(&name, |t| t.display_name = display);
            let t = team_arg(c, "team")?;
            c.ok(tr("commands.team.add.success", vec![t.formatted()]), true);
            Ok(c.server.cmd().scoreboard.teams.len() as i32)
        }
        "remove" => {
            let t = team_arg(c, "team")?;
            c.server.cmd_mut().scoreboard.remove_team(&t.name);
            c.ok(
                tr("commands.team.remove.success", vec![t.formatted()]),
                true,
            );
            Ok(c.server.cmd().scoreboard.teams.len() as i32)
        }
        "empty" => {
            let t = team_arg(c, "team")?;
            if t.players.is_empty() {
                return Err(err("commands.team.empty.unchanged"));
            }
            for p in &t.players {
                c.server.cmd_mut().scoreboard.leave_team(p);
            }
            c.ok(
                tr(
                    "commands.team.empty.success",
                    vec![num(t.players.len()), t.formatted()],
                ),
                true,
            );
            Ok(t.players.len() as i32)
        }
        "join" => {
            let t = team_arg(c, "team")?;
            let hs = if c.arg("members").is_some() {
                holders(c, "members", false)?
            } else {
                vec![self_holder(c)?]
            };
            let mut k = Tracker::new();
            for (i, h) in hs.iter().enumerate() {
                let added = c.server.cmd_mut().scoreboard.join_team(&h.name, &t.name);
                k.track(i, i32::from(added));
            }
            feedback(
                c,
                &k,
                &hs,
                false,
                "commands.team.join.success",
                vec![],
                vec![t.formatted()],
                false,
            )
            .map(|_| k.total)
        }
        "leave" => {
            let hs = if c.arg("members").is_some() {
                holders(c, "members", false)?
            } else {
                vec![self_holder(c)?]
            };
            let mut k = Tracker::new();
            for (i, h) in hs.iter().enumerate() {
                let left = c.server.cmd_mut().scoreboard.leave_team(&h.name);
                k.track(i, i32::from(left));
            }
            feedback(
                c,
                &k,
                &hs,
                false,
                "commands.team.leave.success",
                vec![],
                vec![],
                false,
            )
            .map(|_| k.total)
        }
        _ => team_modify(c, &lits),
    }
}

fn team_modify(c: &mut Ctx, lits: &[&str]) -> R {
    use crate::score::{COLLISION, VISIBILITY};
    let t = team_arg(c, "team")?;
    let opt = lits.get(3).copied().unwrap_or("");
    let value = c.last().to_owned();
    let n = t.name.clone();
    match opt {
        "displayName" => {
            let d = component(&value);
            if t.display_name == d {
                return Err(err("commands.team.option.name.unchanged"));
            }
            c.server
                .cmd_mut()
                .scoreboard
                .modify_team(&n, |x| x.display_name = d);
            let t = team_arg(c, "team")?;
            c.ok(
                tr("commands.team.option.name.success", vec![t.formatted()]),
                true,
            );
            Ok(0)
        }
        "color" => {
            let Some(i) = crate::score::color_id(&value) else {
                if t.color.is_none() {
                    return Err(err("commands.team.option.color.unchanged"));
                }
                c.server
                    .cmd_mut()
                    .scoreboard
                    .modify_team(&n, |x| x.color = None);
                let t = team_arg(c, "team")?;
                c.ok(
                    tr(
                        "commands.team.option.color.clear.success",
                        vec![t.formatted()],
                    ),
                    true,
                );
                return Ok(0);
            };
            if t.color == Some(i) {
                return Err(err("commands.team.option.color.unchanged"));
            }
            c.server
                .cmd_mut()
                .scoreboard
                .modify_team(&n, |x| x.color = Some(i));
            let t = team_arg(c, "team")?;
            c.ok(
                tr(
                    "commands.team.option.color.success",
                    vec![t.formatted(), text(&value)],
                ),
                true,
            );
            Ok(0)
        }
        "friendlyFire" | "seeFriendlyInvisibles" => {
            let v = value == "true";
            let friendly = opt == "friendlyFire";
            let cur = if friendly {
                t.friendly_fire
            } else {
                t.see_invisible
            };
            if cur == v {
                let key = format!(
                    "commands.team.option.{opt}.already{}",
                    if v { "Enabled" } else { "Disabled" }
                );
                return Err(err(&key));
            }
            c.server.cmd_mut().scoreboard.modify_team(&n, |x| {
                if friendly {
                    x.friendly_fire = v
                } else {
                    x.see_invisible = v
                }
            });
            let t = team_arg(c, "team")?;
            let key = format!(
                "commands.team.option.{opt}.{}",
                if v { "enabled" } else { "disabled" }
            );
            c.ok(tr(&key, vec![t.formatted()]), true);
            Ok(0)
        }
        "nametagVisibility" | "deathMessageVisibility" => {
            let i = VISIBILITY.iter().position(|x| *x == value).unwrap_or(0);
            let tags = opt == "nametagVisibility";
            let cur = if tags { t.name_tags } else { t.death_messages };
            if cur == i {
                return Err(err(&format!("commands.team.option.{opt}.unchanged")));
            }
            c.server.cmd_mut().scoreboard.modify_team(&n, |x| {
                if tags {
                    x.name_tags = i
                } else {
                    x.death_messages = i
                }
            });
            let t = team_arg(c, "team")?;
            c.ok(
                tr(
                    &format!("commands.team.option.{opt}.success"),
                    vec![
                        t.formatted(),
                        tr(&format!("team.visibility.{}", VISIBILITY[i]), vec![]),
                    ],
                ),
                true,
            );
            Ok(0)
        }
        "collisionRule" => {
            let i = COLLISION.iter().position(|x| *x == value).unwrap_or(0);
            if t.collision == i {
                return Err(err("commands.team.option.collisionRule.unchanged"));
            }
            c.server
                .cmd_mut()
                .scoreboard
                .modify_team(&n, |x| x.collision = i);
            let t = team_arg(c, "team")?;
            c.ok(
                tr(
                    "commands.team.option.collisionRule.success",
                    vec![
                        t.formatted(),
                        tr(&format!("team.collision.{}", COLLISION[i]), vec![]),
                    ],
                ),
                true,
            );
            Ok(0)
        }
        "prefix" | "suffix" => {
            let d = component(&value);
            let pre = opt == "prefix";
            let d2 = d.clone();
            c.server
                .cmd_mut()
                .scoreboard
                .modify_team(&n, |x| if pre { x.prefix = d2 } else { x.suffix = d2 });
            c.ok(
                tr(&format!("commands.team.option.{opt}.success"), vec![d]),
                false,
            );
            Ok(1)
        }
        _ => Err(err("command.unknown.command")),
    }
}
