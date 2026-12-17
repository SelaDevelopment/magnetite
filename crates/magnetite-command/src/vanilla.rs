use crate::args::{self, GameMode};
use crate::dispatch::{CommandError, Ctx};
use crate::lang::{render, text, tr};
use crate::lists::{Ban, now};
use crate::server::{Difficulty, ModeChange, Server, SpawnPlace, TitleKind, Weather, changed};
use crate::util::num;
use magnetite_text::{Component, NamedColor};

/// Runs one vanilla or Magnetite command by name.
pub fn run(name: &str, c: &mut Ctx) -> Result<i32, CommandError> {
    match name {
        "help" => help(c),
        "list" => list(c),
        "me" => me(c),
        "say" => say(c),
        "msg" => msg(c),
        "kick" => kick(c),
        "stop" => {
            c.ok(tr("commands.stop.stopping", vec![]), true);
            c.server.stop();
            Ok(1)
        }
        "op" => op(c, true),
        "deop" => op(c, false),
        "ban" => ban(c),
        "ban-ip" => ban_ip(c),
        "banlist" => banlist(c),
        "pardon" => pardon(c),
        "pardon-ip" => pardon_ip(c),
        "whitelist" => whitelist(c),
        "gamemode" => gamemode(c),
        "defaultgamemode" => default_gamemode(c),
        "difficulty" => difficulty(c),
        "seed" => seed(c),
        "version" => version(c),
        "teleport" => teleport(c),
        "kill" => kill(c),
        "summon" => summon(c),
        "time" => time(c),
        "weather" => weather(c),
        "save-all" => {
            c.ok(tr("commands.save.saving", vec![]), false);
            if c.server.save(c.has("flush")) {
                c.ok(tr("commands.save.success", vec![]), true);
                Ok(1)
            } else {
                Err(tr("commands.save.failed", vec![]).into())
            }
        }
        "save-on" | "save-off" => {
            let on = name == "save-on";
            if c.server.world().autosave == on {
                return Err(tr(
                    if on {
                        "commands.save.alreadyOn"
                    } else {
                        "commands.save.alreadyOff"
                    },
                    vec![],
                )
                .into());
            }
            c.server.world().autosave = on;
            c.ok(
                tr(
                    if on {
                        "commands.save.enabled"
                    } else {
                        "commands.save.disabled"
                    },
                    vec![],
                ),
                true,
            );
            Ok(1)
        }
        "setidletimeout" => {
            let m: i32 = c.arg("minutes").and_then(|v| v.parse().ok()).unwrap_or(0);
            c.server.world().idle_timeout = m;
            let key = if m == 0 {
                "commands.setidletimeout.success.disabled"
            } else {
                "commands.setidletimeout.success"
            };
            c.ok(tr(key, vec![num(m)]), true);
            Ok(m)
        }
        "setworldspawn" => set_world_spawn(c),
        "spawnpoint" => spawnpoint(c),
        "setblock" => setblock(c),
        "fill" => fill(c),
        "tellraw" => tellraw(c),
        "title" => title(c),
        "transfer" => transfer(c),
        "random" => random(c),
        "tick" => crate::tick::tick(c),
        "effect" => crate::survival::effect(c),
        "experience" => crate::survival::experience(c),
        "damage" => crate::survival::damage(c),
        "attribute" => crate::survival::attribute(c),
        "give" => crate::items::give(c),
        "clear" => crate::items::clear(c),
        "item" => crate::item_cmd::item(c),
        "recipe" => crate::items::recipe(c),
        "tps" => {
            let report = c.server.tps();
            c.send(crate::tps::format(&report));
            Ok(report.tps[0].round() as i32)
        }
        "memory" => {
            let report = c.server.memory();
            c.send(crate::tps::memory(&report));
            Ok((report.resident.unwrap_or(0) >> 20).min(i32::MAX as u64) as i32)
        }
        "ping" => {
            let (who, own) = match c.arg("target") {
                Some(_) => (c.targets("target", true, true)?.remove(0), false),
                None => (c.player()?, true),
            };
            let ms = c.server.ping(who.id).unwrap_or(0);
            c.send(crate::tps::ping(&who.name, own, ms));
            Ok(ms)
        }
        "scoreboard" => crate::scoreboard::scoreboard(c),
        "team" => crate::team::team(c),
        "bossbar" => crate::bossbar_cmd::bossbar(c),
        "trigger" => crate::trigger::trigger(c),
        "tag" => crate::tag::tag(c),
        "gamerule" => crate::gamerule::gamerule(c),
        "worldborder" => crate::worldborder::worldborder(c),
        "data" => crate::data_cmd::data(c),
        "function" | "return" => Ok(0),
        "schedule" => crate::schedule::schedule(c),
        "reload" => crate::reload::reload(c),
        "datapack" => crate::datapack_cmd::datapack(c),
        "stopwatch" => crate::stopwatch::stopwatch(c),
        "forceload" => crate::forceload::forceload(c),
        "clone" => crate::clone::clone(c),
        "rotate" => crate::rotate::rotate(c),
        "playsound" => crate::playsound::playsound(c),
        "stopsound" => crate::stopsound::stopsound(c),
        "particle" => crate::particle::particle(c),
        "advancement" => crate::advancement_cmd::advancement(c),
        "fillbiome" => crate::fillbiome::fillbiome(c),
        "locate" => crate::locate::locate(c),
        "environmentattribute" => crate::environmentattribute::environmentattribute(c),
        "loot" => crate::loot::loot(c),
        "place" => crate::place::place(c),
        "posteffect" => crate::posteffect::posteffect(c),
        "dialog" => crate::dialog::dialog(c),
        "compute" => crate::compute::compute(c),
        "waypoint" => crate::waypoint::waypoint(c),
        "enchant" => crate::enchant::enchant(c),
        "swing" => crate::swing::swing(c),
        "spectate" => crate::spectate::spectate(c),
        "ride" => crate::ride::ride(c),
        "teammsg" | "tm" => crate::teammsg::teammsg(c),
        "fetchprofile" => crate::fetchprofile::fetchprofile(c),
        "spreadplayers" => crate::spreadplayers::spreadplayers(c),
        "debug" => crate::profile::debug(c),
        "perf" => crate::profile::perf(c),
        "jfr" => crate::profile::jfr(c),
        "test" => {
            Err(text("/test needs the GameTest framework, which Magnetite does not include").into())
        }
        other => Err(text(format!("Magnetite does not support /{other} yet")).into()),
    }
}

fn name_list(names: &[String]) -> Component {
    text(names.join(", "))
}

fn help(c: &mut Ctx) -> Result<i32, CommandError> {
    let tree = c.tree();
    match c.arg("command") {
        None => {
            let lines = tree.usage(tree.root, "/");
            let n = lines.len() as i32;
            for l in lines {
                c.send(text(l));
            }
            Ok(n)
        }
        Some(cmd) => {
            let w = crate::walk::walk(tree, cmd);
            let Some(last) = w.steps.last().filter(|_| w.consumed) else {
                return Err(tr("commands.help.failed", vec![]).into());
            };
            let lines = tree.usage(last.node, &format!("/{cmd} "));
            if lines.is_empty() {
                c.send(text(format!("/{cmd}")));
            }
            let n = lines.len().max(1) as i32;
            for l in lines {
                c.send(text(l));
            }
            Ok(n)
        }
    }
}

fn list(c: &mut Ctx) -> Result<i32, CommandError> {
    let players = c.server.players();
    let shown: Vec<String> = players
        .iter()
        .map(|p| {
            if c.has("uuids") {
                render(&tr(
                    "commands.list.nameAndId",
                    vec![text(&p.name), text(p.uuid.to_string())],
                ))
            } else {
                p.name.clone()
            }
        })
        .collect();
    let max = c.server.max_players();
    c.ok(
        tr(
            "commands.list.players",
            vec![num(players.len()), num(max), name_list(&shown)],
        ),
        false,
    );
    Ok(players.len() as i32)
}

// Replaces selectors in a message with the names they match.
fn expand(c: &Ctx, message: &str) -> String {
    if c.source.level < 2 || !message.contains('@') {
        return message.to_owned();
    }
    message
        .split(' ')
        .map(|w| {
            if !w.starts_with('@') {
                return w.to_owned();
            }
            let Ok(sel) = crate::selector::Selector::parse(w) else {
                return w.to_owned();
            };
            let all = crate::dispatch::candidates(&*c.server, &sel, false, &c.env.dim);
            let names: Vec<String> = sel
                .resolve(c.source, &all, 7)
                .into_iter()
                .map(|t| t.name)
                .collect();
            if names.is_empty() {
                w.to_owned()
            } else {
                names.join(", ")
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn broadcast(c: &mut Ctx, msg: Component) {
    for p in c.server.players() {
        c.server.tell(p.id, msg.clone());
    }
    c.server.console(render(&msg));
}

/// The message of a chat command after plugins decorated it.
pub(crate) fn said(c: &Ctx, arg: &str) -> Component {
    let message = text(expand(c, c.arg(arg).unwrap_or("")));
    crate::events::decorated(c.source.player, message)
}

fn me(c: &mut Ctx) -> Result<i32, CommandError> {
    let action = said(c, "action");
    let msg = tr("chat.type.emote", vec![text(&c.source.name), action]);
    broadcast(c, msg);
    Ok(1)
}

fn say(c: &mut Ctx) -> Result<i32, CommandError> {
    let message = said(c, "message");
    let msg = tr(
        "chat.type.announcement",
        vec![text(&c.source.name), message],
    );
    broadcast(c, msg);
    Ok(1)
}

fn msg(c: &mut Ctx) -> Result<i32, CommandError> {
    let targets = c.targets("targets", true, false)?;
    let message = said(c, "message");
    for t in &targets {
        let incoming = tr(
            "commands.message.display.incoming",
            vec![text(&c.source.name), message.clone()],
        )
        .color(NamedColor::Gray)
        .italic(true);
        c.server.tell(t.id, incoming);
        let outgoing = tr(
            "commands.message.display.outgoing",
            vec![text(&t.name), message.clone()],
        )
        .color(NamedColor::Gray)
        .italic(true);
        c.send(outgoing);
    }
    Ok(targets.len() as i32)
}

fn kick(c: &mut Ctx) -> Result<i32, CommandError> {
    let targets = c.targets("targets", true, false)?;
    let reason = match c.arg("reason") {
        Some(r) => text(expand(c, r)),
        None => tr("multiplayer.disconnect.kicked", vec![]),
    };
    for t in &targets {
        c.server.kick(t.id, reason.clone(), "KICKED");
        c.ok(
            tr("commands.kick.success", vec![text(&t.name), reason.clone()]),
            true,
        );
    }
    Ok(targets.len() as i32)
}

fn op(c: &mut Ctx, add: bool) -> Result<i32, CommandError> {
    let profiles = c.profiles("targets")?;
    let mut n = 0;
    for p in profiles {
        let changed = if add {
            c.server.lists().op(p.clone())
        } else {
            c.server.lists().deop(p.uuid)
        };
        if changed {
            n += 1;
            c.server.permissions_changed(p.uuid);
            let key = if add {
                "commands.op.success"
            } else {
                "commands.deop.success"
            };
            c.ok(tr(key, vec![text(&p.name)]), true);
        }
    }
    if n == 0 {
        return Err(tr(
            if add {
                "commands.op.failed"
            } else {
                "commands.deop.failed"
            },
            vec![],
        )
        .into());
    }
    if !add {
        c.server.kick_unlisted();
    }
    Ok(n)
}

fn ban(c: &mut Ctx) -> Result<i32, CommandError> {
    let profiles = c.profiles("targets")?;
    let reason = c.arg("reason").map(|r| expand(c, r));
    let mut n = 0;
    for p in profiles {
        let entry = Ban {
            profile: Some(p.clone()),
            ip: None,
            created: now(),
            source: c.source.name.clone(),
            reason: reason
                .clone()
                .unwrap_or_else(|| "Banned by an operator.".into()),
            expires: None,
        };
        if !c.server.lists().ban(entry.clone()) {
            continue;
        }
        n += 1;
        c.ok(
            tr(
                "commands.ban.success",
                vec![text(&p.name), text(&entry.reason)],
            ),
            true,
        );
        if let Some(online) = c.server.players().into_iter().find(|o| o.uuid == p.uuid) {
            let reason = tr("multiplayer.disconnect.banned", vec![]);
            c.server.kick(online.id, reason, "BANNED");
        }
    }
    if n == 0 {
        return Err(tr("commands.ban.failed", vec![]).into());
    }
    Ok(n)
}

fn ban_ip(c: &mut Ctx) -> Result<i32, CommandError> {
    let target = c.arg("target").unwrap_or("");
    let ip = if target.parse::<std::net::IpAddr>().is_ok() {
        target.to_owned()
    } else {
        let p = c
            .server
            .players()
            .into_iter()
            .find(|p| p.name.eq_ignore_ascii_case(target));
        match p.and_then(|p| c.server.ip(p.id)) {
            Some(ip) => ip,
            None => return Err(tr("commands.banip.invalid", vec![]).into()),
        }
    };
    let reason = c
        .arg("reason")
        .map_or_else(|| "Banned by an operator.".into(), |r| expand(c, r));
    let entry = Ban {
        profile: None,
        ip: Some(ip.clone()),
        created: now(),
        source: c.source.name.clone(),
        reason: reason.clone(),
        expires: None,
    };
    if !c.server.lists().ban(entry) {
        return Err(tr("commands.banip.failed", vec![]).into());
    }
    c.ok(
        tr("commands.banip.success", vec![text(&ip), text(&reason)]),
        true,
    );
    let affected: Vec<_> = c
        .server
        .players()
        .into_iter()
        .filter(|p| c.server.ip(p.id).as_deref() == Some(ip.as_str()))
        .collect();
    if !affected.is_empty() {
        let names: Vec<String> = affected.iter().map(|p| p.name.clone()).collect();
        c.ok(
            tr(
                "commands.banip.info",
                vec![num(affected.len()), name_list(&names)],
            ),
            true,
        );
        for p in &affected {
            let reason = tr("multiplayer.disconnect.ip_banned", vec![]);
            c.server.kick(p.id, reason, "IP_BANNED");
        }
    }
    Ok(affected.len() as i32)
}

fn banlist(c: &mut Ctx) -> Result<i32, CommandError> {
    let (ips, players) = (c.has("ips"), c.has("players"));
    let mut entries: Vec<Ban> = Vec::new();
    {
        let lists = c.server.lists();
        if !ips {
            entries.extend(lists.bans.iter().cloned());
        }
        if !players {
            entries.extend(lists.ip_bans.iter().cloned());
        }
    }
    if entries.is_empty() {
        c.ok(tr("commands.banlist.none", vec![]), false);
        return Ok(0);
    }
    c.ok(tr("commands.banlist.list", vec![num(entries.len())]), false);
    for b in &entries {
        let who = b
            .profile
            .as_ref()
            .map_or_else(|| b.ip.clone().unwrap_or_default(), |p| p.name.clone());
        c.ok(
            tr(
                "commands.banlist.entry",
                vec![text(who), text(&b.source), text(&b.reason)],
            ),
            false,
        );
    }
    Ok(entries.len() as i32)
}

fn pardon(c: &mut Ctx) -> Result<i32, CommandError> {
    let profiles = c.profiles("targets")?;
    let mut n = 0;
    for p in profiles {
        let found = c.server.lists().pardon(&p.name);
        if let Some(found) = found {
            n += 1;
            c.ok(tr("commands.pardon.success", vec![text(found.name)]), true);
        }
    }
    if n == 0 {
        return Err(tr("commands.pardon.failed", vec![]).into());
    }
    Ok(n)
}

fn pardon_ip(c: &mut Ctx) -> Result<i32, CommandError> {
    let ip = c.arg("target").unwrap_or("").to_owned();
    if ip.parse::<std::net::IpAddr>().is_err() {
        return Err(tr("commands.pardonip.invalid", vec![]).into());
    }
    if !c.server.lists().pardon_ip(&ip) {
        return Err(tr("commands.pardonip.failed", vec![]).into());
    }
    c.ok(tr("commands.pardonip.success", vec![text(ip)]), true);
    Ok(1)
}

fn whitelist(c: &mut Ctx) -> Result<i32, CommandError> {
    if c.has("on") || c.has("off") {
        let on = c.has("on");
        if c.server.lists().whitelist_on == on {
            return Err(tr(
                if on {
                    "commands.whitelist.alreadyOn"
                } else {
                    "commands.whitelist.alreadyOff"
                },
                vec![],
            )
            .into());
        }
        crate::events::whitelist_toggle(on);
        c.server.lists().whitelist_on = on;
        c.server
            .set_property("white-list", if on { "true" } else { "false" });
        c.ok(
            tr(
                if on {
                    "commands.whitelist.enabled"
                } else {
                    "commands.whitelist.disabled"
                },
                vec![],
            ),
            true,
        );
        if on {
            c.server.kick_unlisted();
        }
        return Ok(1);
    }
    if c.has("list") {
        let names: Vec<String> = c
            .server
            .lists()
            .whitelist
            .iter()
            .map(|p| p.name.clone())
            .collect();
        if names.is_empty() {
            c.ok(tr("commands.whitelist.none", vec![]), false);
        } else {
            c.ok(
                tr(
                    "commands.whitelist.list",
                    vec![num(names.len()), name_list(&names)],
                ),
                false,
            );
        }
        return Ok(names.len() as i32);
    }
    if c.has("reload") {
        c.server.lists().reload();
        c.ok(tr("commands.whitelist.reloaded", vec![]), true);
        c.server.kick_unlisted();
        return Ok(1);
    }
    let add = c.has("add");
    let profiles = c.profiles("targets")?;
    let mut n = 0;
    for p in profiles {
        let listed = c.server.lists().whitelisted(p.uuid);
        let done = listed != add
            && crate::events::whitelist_allows(&p, add)
            && if add {
                c.server.lists().whitelist_add(p.clone())
            } else {
                c.server.lists().whitelist_remove(p.uuid)
            };
        if done {
            n += 1;
            let key = if add {
                "commands.whitelist.add.success"
            } else {
                "commands.whitelist.remove.success"
            };
            c.ok(tr(key, vec![text(&p.name)]), true);
        }
    }
    if n == 0 {
        return Err(tr(
            if add {
                "commands.whitelist.add.failed"
            } else {
                "commands.whitelist.remove.failed"
            },
            vec![],
        )
        .into());
    }
    if !add {
        c.server.kick_unlisted();
    }
    Ok(n)
}

fn gamemode(c: &mut Ctx) -> Result<i32, CommandError> {
    let raw = c.arg("gamemode").unwrap_or("");
    let mode =
        GameMode::parse(raw).ok_or_else(|| tr("argument.gamemode.invalid", vec![text(raw)]))?;
    let targets = if c.arg("target").is_some() {
        c.targets("target", true, false)?
    } else {
        vec![c.player()?]
    };
    let mut n = 0;
    for t in targets {
        if t.game_mode == Some(mode) {
            continue;
        }
        if let ModeChange::Refused(message) = c.server.set_game_mode(t.id, mode) {
            if let Some(message) = message {
                c.ok(message, true);
            }
            continue;
        }
        n += 1;
        if Some(t.id) == c.source.player {
            c.ok(
                tr("commands.gamemode.success.self", vec![mode.display()]),
                true,
            );
        } else {
            if c.server.world().feedback {
                c.server
                    .tell(t.id, tr("gameMode.changed", vec![mode.display()]));
            }
            c.ok(
                tr(
                    "commands.gamemode.success.other",
                    vec![text(&t.name), mode.display()],
                ),
                true,
            );
        }
    }
    Ok(n)
}

fn default_gamemode(c: &mut Ctx) -> Result<i32, CommandError> {
    let raw = c.arg("gamemode").unwrap_or("");
    let mode =
        GameMode::parse(raw).ok_or_else(|| tr("argument.gamemode.invalid", vec![text(raw)]))?;
    c.server.world().default_game_mode = mode;
    c.server.set_property("gamemode", mode.name());
    let count = c.server.enforce_game_mode();
    c.ok(
        tr("commands.defaultgamemode.success", vec![mode.display()]),
        true,
    );
    Ok(count)
}

fn difficulty(c: &mut Ctx) -> Result<i32, CommandError> {
    let current = c.server.world().difficulty;
    let display = |d: Difficulty| tr(&format!("options.difficulty.{}", d.name()), vec![]);
    let Some(d) = Difficulty::ALL.into_iter().find(|d| c.has(d.name())) else {
        c.ok(
            tr("commands.difficulty.query", vec![display(current)]),
            false,
        );
        return Ok(current as i32);
    };
    if d == current {
        return Err(tr("commands.difficulty.failure", vec![text(d.name())]).into());
    }
    crate::events::difficulty_change(c.source.player, d as i32);
    let w = c.server.world();
    w.difficulty = d;
    w.changed |= changed::DIFFICULTY | changed::MONSTERS;
    c.ok(tr("commands.difficulty.success", vec![display(d)]), true);
    Ok(0)
}

fn seed(c: &mut Ctx) -> Result<i32, CommandError> {
    let seed = c.server.world().seed;
    let mut value = text(format!("[{seed}]")).color(NamedColor::Green);
    value.style.insertion = Some(seed.to_string());
    c.ok(tr("commands.seed.success", vec![value]), false);
    Ok(seed as i32)
}

fn version(c: &mut Ctx) -> Result<i32, CommandError> {
    use magnetite_data::version::{DATA_VERSION, PROTOCOL_VERSION, VERSION_NAME};
    c.send(tr("commands.version.header", vec![]));
    let lines = [
        tr("commands.version.id", vec![text(VERSION_NAME)]),
        tr("commands.version.name", vec![text(VERSION_NAME)]),
        tr("commands.version.data", vec![num(DATA_VERSION)]),
        tr("commands.version.series", vec![text("main")]),
        tr(
            "commands.version.protocol",
            vec![
                num(PROTOCOL_VERSION),
                text(format!("0x{PROTOCOL_VERSION:x}")),
            ],
        ),
        tr("commands.version.stable.yes", vec![]),
        text(format!("server = Magnetite {}", env!("CARGO_PKG_VERSION"))),
    ];
    for l in lines {
        c.send(l);
    }
    Ok(1)
}

fn coord_text(v: f64) -> Component {
    text(format!("{v:.6}"))
}

fn teleport(c: &mut Ctx) -> Result<i32, CommandError> {
    let has_targets = c.arg("targets").is_some();
    let targets = if has_targets {
        c.targets("targets", false, false)?
    } else {
        vec![c.player()?]
    };
    if c.arg("destination").is_some() {
        let dest = c.targets("destination", false, true)?.remove(0);
        let dest_dim = c.server.dimension_of(dest.id);
        for t in &targets {
            if c.server.dimension_of(t.id) != dest_dim {
                c.server
                    .teleport_to_dimension(t.id, &dest_dim, dest.pos, Some(dest.rot));
            } else {
                c.server.teleport(t.id, dest.pos, Some(dest.rot));
            }
        }
        let msg = if targets.len() == 1 {
            tr(
                "commands.teleport.success.entity.single",
                vec![text(&targets[0].name), text(&dest.name)],
            )
        } else {
            tr(
                "commands.teleport.success.entity.multiple",
                vec![num(targets.len()), text(&dest.name)],
            )
        };
        c.ok(msg, true);
        return Ok(targets.len() as i32);
    }
    let raw = c.arg("location").unwrap_or("");
    let pos = args::position(raw, c.source.pos, c.source.rot, true)?;
    let rot = match (
        c.arg("rotation"),
        c.arg("facingLocation"),
        c.arg("facingEntity"),
    ) {
        (Some(r), _, _) => Some(args::rotation(r, c.source.rot)?),
        (_, Some(f), _) => Some(facing(
            pos,
            args::position(f, c.source.pos, c.source.rot, true)?,
        )),
        (_, _, Some(_)) => {
            let e = c.targets("facingEntity", false, true)?.remove(0);
            let eyes = if c.arg("facingAnchor") == Some("eyes") {
                1.62
            } else {
                0.0
            };
            Some(facing(pos, [e.pos[0], e.pos[1] + eyes, e.pos[2]]))
        }
        _ => None,
    };
    let wanted = c.env.dim.to_string();
    let turns = match (c.arg("rotation"), rot) {
        (Some(r), _) => args::relative_turns(r),
        (None, rot) => [rot.is_none(); 2],
    };
    let axes = args::relative_axes(raw);
    c.server.relative_teleport(axes, turns);
    for t in &targets {
        if c.server.dimension_of(t.id) != wanted {
            c.server.teleport_to_dimension(t.id, &wanted, pos, rot);
        } else {
            c.server.teleport(t.id, pos, rot);
        }
    }
    c.server.relative_teleport([false; 3], [false; 2]);
    let msg = if targets.len() == 1 {
        tr(
            "commands.teleport.success.location.single",
            vec![
                text(&targets[0].name),
                coord_text(pos[0]),
                coord_text(pos[1]),
                coord_text(pos[2]),
            ],
        )
    } else {
        tr(
            "commands.teleport.success.location.multiple",
            vec![
                num(targets.len()),
                coord_text(pos[0]),
                coord_text(pos[1]),
                coord_text(pos[2]),
            ],
        )
    };
    c.ok(msg, true);
    Ok(targets.len() as i32)
}

// Yaw and pitch that look from one point to another.
fn facing(from: [f64; 3], to: [f64; 3]) -> [f32; 2] {
    let (dx, dy, dz) = (to[0] - from[0], to[1] - (from[1] + 1.62), to[2] - from[2]);
    let flat = (dx * dx + dz * dz).sqrt();
    let yaw = (dz.atan2(dx).to_degrees() - 90.0) as f32;
    let pitch = (-dy.atan2(flat).to_degrees()) as f32;
    [yaw, pitch]
}

fn kill(c: &mut Ctx) -> Result<i32, CommandError> {
    let targets = if c.arg("targets").is_some() {
        c.targets("targets", false, false)?
    } else {
        vec![c.player()?]
    };
    for t in &targets {
        c.server.kill(t.id);
    }
    let msg = if targets.len() == 1 {
        tr("commands.kill.success.single", vec![text(&targets[0].name)])
    } else {
        tr("commands.kill.success.multiple", vec![num(targets.len())])
    };
    c.ok(msg, true);
    Ok(targets.len() as i32)
}

fn summon(c: &mut Ctx) -> Result<i32, CommandError> {
    let raw = c.arg("entity").unwrap_or("");
    let kind = if raw.contains(':') {
        raw.to_owned()
    } else {
        format!("minecraft:{raw}")
    };
    let pos = match c.arg("pos") {
        Some(p) => args::position(p, c.source.pos, c.source.rot, true)?,
        None => c.source.pos,
    };
    if !(-30_000_000.0..30_000_000.0).contains(&pos[0])
        || !(-30_000_000.0..30_000_000.0).contains(&pos[2])
    {
        return Err(tr("commands.summon.invalidPosition", vec![]).into());
    }
    if c.server.world().difficulty == Difficulty::Peaceful
        && !magnetite_entity::mob::allowed_in_peaceful(&kind)
    {
        return Err(tr("commands.summon.failed.peaceful", vec![]).into());
    }
    let nbt = match c.arg("nbt") {
        Some(n) => crate::snbt::parse_compound(n)
            .map_err(|_| CommandError::from(tr("argument.nbt.invalid", vec![text("")])))?,
        None => Default::default(),
    };
    let named = nbt.contains_key("CustomName");
    let made = c.server.summon_with(&kind, pos, &nbt)?;
    let name = if named {
        text(&made.name)
    } else {
        tr(&format!("entity.{}", kind.replace(':', ".")), vec![])
    };
    c.ok(tr("commands.summon.success", vec![name]), true);
    // A summon counts once whatever it made.
    Ok(1)
}

fn time(c: &mut Ctx) -> Result<i32, CommandError> {
    let clock = match c.arg("clock") {
        Some(id) => {
            let id = if id.contains(':') {
                id.to_owned()
            } else {
                format!("minecraft:{id}")
            };
            if id != "minecraft:overworld" {
                return Err(text(format!(
                    "Magnetite only runs the minecraft:overworld clock, not {id}"
                ))
                .into());
            }
            id
        }
        None => "minecraft:overworld".to_owned(),
    };
    let clock_text = || text("minecraft:overworld");
    if c.has("query") {
        let w = c.server.world().clone();
        if c.has("gametime") {
            c.ok(
                tr("commands.time.query.gametime", vec![num(w.game_time)]),
                false,
            );
            return Ok(w.game_time as i32);
        }
        if let Some(tl) = c.arg("timeline") {
            let id = if tl.contains(':') {
                tl.to_owned()
            } else {
                format!("minecraft:{tl}")
            };
            let period = crate::clock::timelines()
                .into_iter()
                .find(|(k, _)| *k == id)
                .ok_or_else(|| {
                    tr(
                        "commands.time.wrong_timeline_for_clock",
                        vec![text(&id), clock_text()],
                    )
                })?
                .1;
            let (at, reps) = match period {
                Some(p) => (w.day_time % p, w.day_time / p),
                None => (w.day_time, 0),
            };
            if c.has("repetition") {
                c.ok(
                    tr(
                        "commands.time.query.timeline.repetitions",
                        vec![text(&id), num(reps)],
                    ),
                    false,
                );
                return Ok(reps as i32);
            }
            c.ok(
                tr("commands.time.query.timeline", vec![text(&id), num(at)]),
                false,
            );
            return Ok(at as i32);
        }
        c.ok(
            tr(
                "commands.time.query.absolute",
                vec![text(&clock), num(w.day_time)],
            ),
            false,
        );
        return Ok(w.day_time as i32);
    }
    if c.has("pause") || c.has("resume") {
        let pause = c.has("pause");
        let w = c.server.world();
        if w.clock_paused == pause {
            let key = if pause {
                "commands.time.pause.already_paused"
            } else {
                "commands.time.pause.already_running"
            };
            return Err(tr(key, vec![clock_text()]).into());
        }
        w.clock_paused = pause;
        w.changed |= changed::TIME;
        c.ok(
            tr(
                if pause {
                    "commands.time.pause"
                } else {
                    "commands.time.resume"
                },
                vec![clock_text()],
            ),
            true,
        );
        return Ok(1);
    }
    if c.has("rate") {
        let rate: f32 = c.arg("rate").and_then(|r| r.parse().ok()).unwrap_or(1.0);
        let w = c.server.world();
        if w.clock_rate == rate {
            return Err(tr(
                "commands.time.rate.already_same",
                vec![clock_text(), num(rate)],
            )
            .into());
        }
        w.clock_rate = rate;
        w.changed |= changed::TIME;
        c.ok(
            tr("commands.time.rate", vec![clock_text(), num(rate)]),
            true,
        );
        return Ok(1);
    }
    if let Some(marker) = c.arg("timemarker") {
        let id = if marker.contains(':') {
            marker.to_owned()
        } else {
            format!("minecraft:{marker}")
        };
        let (ticks, period) = crate::clock::markers()
            .into_iter()
            .find(|(k, _)| *k == id)
            .map(|(_, v)| v)
            .ok_or_else(|| {
                tr(
                    "commands.time.no_time_marker_found",
                    vec![text(&id), clock_text()],
                )
            })?;
        let w = c.server.world();
        let at = match period {
            Some(p) => w.day_time % p == ticks,
            None => w.day_time == ticks,
        };
        if at {
            return Err(tr(
                "commands.time.set.already_at_time_marker",
                vec![clock_text(), text(&id)],
            )
            .into());
        }
        let now = w.day_time;
        let target = match period {
            Some(p) => {
                let d = ticks - now % p;
                now + if d > 0 { d } else { p + d }
            }
            None => ticks,
        };
        // A cancelled skip keeps the clock.
        if let Some(skip) = c.server.time_skip(target - now) {
            let w = c.server.world();
            w.day_time += skip;
            w.changed |= changed::TIME;
        }
        c.ok(
            tr(
                "commands.time.set.time_marker",
                vec![clock_text(), text(&id)],
            ),
            true,
        );
        return Ok(1);
    }
    let ticks = c.arg("time").and_then(args::ticks).unwrap_or(0) as i64;
    let add = c.has("add");
    let w = c.server.world();
    let now = w.day_time;
    let total = if add { now + ticks } else { ticks };
    if !add && total == now {
        return Err(tr(
            "commands.time.set.already_at_time",
            vec![clock_text(), num(total)],
        )
        .into());
    }
    // A cancelled skip keeps the clock.
    if let Some(skip) = c.server.time_skip(total - now) {
        let w = c.server.world();
        w.day_time = now + skip;
        w.changed |= changed::TIME;
    }
    c.ok(
        tr("commands.time.set.absolute", vec![clock_text(), num(total)]),
        true,
    );
    Ok(total as i32)
}

// Sets the weather.
fn weather(c: &mut Ctx) -> Result<i32, CommandError> {
    use crate::server::{RAIN_DELAY, RAIN_DURATION, THUNDER_DURATION};
    let (kind, key, range) = if c.has("rain") {
        (Weather::Rain, "commands.weather.set.rain", RAIN_DURATION)
    } else if c.has("thunder") {
        (
            Weather::Thunder,
            "commands.weather.set.thunder",
            THUNDER_DURATION,
        )
    } else {
        (Weather::Clear, "commands.weather.set.clear", RAIN_DELAY)
    };
    let duration = match c.arg("duration").and_then(args::ticks) {
        Some(d) => d,
        None => {
            let t = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.subsec_nanos());
            range.0 + (t % (range.1 - range.0 + 1) as u32) as i32
        }
    };
    let w = c.server.world();
    match kind {
        Weather::Clear => w.weather.set_parameters(duration, 0, false, false),
        Weather::Rain => w.weather.set_parameters(0, duration, true, false),
        Weather::Thunder => w.weather.set_parameters(0, duration, true, true),
    }
    w.changed |= changed::WEATHER;
    c.ok(tr(key, vec![]), true);
    Ok(duration)
}

fn set_world_spawn(c: &mut Ctx) -> Result<i32, CommandError> {
    let pos = match c.arg("pos") {
        Some(p) => args::block_pos(p, c.source.pos, c.source.rot)?,
        None => {
            let p = c.source.pos;
            [
                p[0].floor() as i32,
                p[1].floor() as i32,
                p[2].floor() as i32,
            ]
        }
    };
    let rot = match c.arg("rotation") {
        Some(r) => args::rotation(r, c.source.rot)?,
        None => [0.0, 0.0],
    };
    let dim = c.env.dim.to_string();
    let w = c.server.world();
    if dim == "minecraft:overworld" {
        w.spawn = pos;
        w.spawn_rot = rot;
        w.respawn = None;
    } else {
        let dim = dim.clone();
        w.respawn = Some(SpawnPlace { dim, pos, rot });
    }
    w.changed |= changed::SPAWN;
    c.ok(
        tr(
            "commands.setworldspawn.success",
            vec![
                num(pos[0]),
                num(pos[1]),
                num(pos[2]),
                num(rot[0]),
                num(rot[1]),
                text(&dim),
            ],
        ),
        true,
    );
    Ok(1)
}

fn spawnpoint(c: &mut Ctx) -> Result<i32, CommandError> {
    let targets = if c.arg("targets").is_some() {
        c.targets("targets", true, false)?
    } else {
        vec![c.player()?]
    };
    let pos = match c.arg("pos") {
        Some(p) => args::block_pos(p, c.source.pos, c.source.rot)?,
        None => {
            let p = c.source.pos;
            [
                p[0].floor() as i32,
                p[1].floor() as i32,
                p[2].floor() as i32,
            ]
        }
    };
    let rot = match c.arg("rotation") {
        Some(r) => args::rotation(r, c.source.rot)?,
        None => [0.0, 0.0],
    };
    for t in &targets {
        c.server.set_spawn(t.id, pos, rot);
    }
    let mut a = vec![
        num(pos[0]),
        num(pos[1]),
        num(pos[2]),
        num(rot[0]),
        num(rot[1]),
        text("minecraft:overworld"),
    ];
    let key = if targets.len() == 1 {
        a.push(text(&targets[0].name));
        "commands.spawnpoint.success.single"
    } else {
        a.push(num(targets.len()));
        "commands.spawnpoint.success.multiple"
    };
    c.ok(tr(key, a), true);
    Ok(targets.len() as i32)
}

// Parses a block state such as stone or oak_log with axis set to y.
fn block_state(raw: &str) -> Result<u32, CommandError> {
    let (id, props) = match raw.split_once('[') {
        Some((id, rest)) => (id, rest.trim_end_matches(']')),
        None => (raw, ""),
    };
    let name = id.strip_prefix("minecraft:").unwrap_or(id);
    let block = magnetite_data::blocks::by_name(name)
        .ok_or_else(|| tr("argument.block.id.invalid", vec![text(id)]))?;
    let mut pairs = Vec::new();
    for kv in props.split(',').filter(|s| !s.trim().is_empty()) {
        let (k, v) = kv
            .split_once('=')
            .ok_or_else(|| tr("argument.block.property.unclosed", vec![]))?;
        let (k, v) = (k.trim(), v.trim());
        if !block.properties.iter().any(|(n, _)| *n == k) {
            return Err(tr("argument.block.property.unknown", vec![text(id), text(k)]).into());
        }
        pairs.push((k, v));
    }
    let state = block.state_with(&pairs).ok_or_else(|| {
        tr(
            "argument.block.property.invalid",
            vec![text(id), text(props), text("")],
        )
    })?;
    Ok(state)
}

/// A block argument with its state and the block entity data after it.
pub(crate) fn block_input(
    raw: &str,
) -> Result<(u32, Option<magnetite_nbt::Compound>), CommandError> {
    match raw.find('{') {
        Some(i) => {
            let tag = crate::snbt::parse_compound(&raw[i..])
                .map_err(|e| tr("argument.nbt.invalid", vec![text(e)]))?;
            Ok((block_state(&raw[..i])?, Some(tag)))
        }
        None => Ok((block_state(raw)?, None)),
    }
}

/// Loads block entity data into the block entity at a position.
pub(crate) fn apply_block_nbt(
    server: &mut dyn Server,
    pos: [i32; 3],
    tag: &magnetite_nbt::Compound,
) {
    let mut data = server.block_entity_nbt(pos).unwrap_or_default();
    for (k, v) in tag {
        data.insert(k.clone(), v.clone());
    }
    server.set_block_entity_nbt(pos, &data);
}

// Puts a block with its data down. True when anything changed.
fn put(c: &mut Ctx, pos: [i32; 3], block: &Placed, strict: bool) -> bool {
    let mut changed = c.server.place_block(pos, block.0, strict);
    if let Some(tag) = &block.1
        && c.server.block_entity_nbt(pos).is_some()
    {
        apply_block_nbt(&mut *c.server, pos, tag);
        changed = true;
    }
    changed
}

// A block state with its block entity data.
type Placed = (u32, Option<magnetite_nbt::Compound>);

fn empty_at(c: &Ctx, pos: [i32; 3]) -> bool {
    let state = c.server.block(pos);
    state.is_some_and(magnetite_data::blocks::is_air_state)
}

fn setblock(c: &mut Ctx) -> Result<i32, CommandError> {
    let pos = c.loaded_pos("pos")?;
    let block = block_input(c.arg("block").unwrap_or(""))?;
    let failed = || Err(tr("commands.setblock.failed", vec![]).into());
    let strict = c.has("strict");
    if c.has("keep") && !empty_at(c, pos) {
        return failed();
    }
    let mut affected = true;
    if c.has("destroy") {
        c.server.destroy_block(pos);
        affected = !magnetite_data::blocks::is_air_state(block.0) || !empty_at(c, pos);
    }
    let old = c.server.block(pos).unwrap_or(0);
    if affected && !put(c, pos, &block, strict) {
        return failed();
    }
    if !strict {
        c.server.block_placed(pos, old);
    }
    c.ok(
        tr(
            "commands.setblock.success",
            vec![num(pos[0]), num(pos[1]), num(pos[2])],
        ),
        true,
    );
    Ok(1)
}

fn fill(c: &mut Ctx) -> Result<i32, CommandError> {
    let a = c.loaded_pos("from")?;
    let b = c.loaded_pos("to")?;
    let block = block_input(c.arg("block").unwrap_or(""))?;
    let lo = [a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2])];
    let hi = [a[0].max(b[0]), a[1].max(b[1]), a[2].max(b[2])];
    let volume = (0..3).map(|i| (hi[i] - lo[i] + 1) as i64).product::<i64>();
    let limit = c
        .server
        .cmd()
        .rules
        .int(crate::rules::id::MAX_BLOCK_MODIFICATIONS);
    if volume > i64::from(limit) {
        return Err(tr("commands.fill.toobig", vec![num(limit), num(volume)]).into());
    }
    let filter = match c.arg("filter") {
        Some(f) => Some(crate::cond::BlockPred::parse(f)?),
        None => None,
    };
    let (keep, strict, destroy) = (c.has("keep"), c.has("strict"), c.has("destroy"));
    let (hollow, outline) = (c.has("hollow"), c.has("outline"));
    let core: Placed = (0, None);
    let mut placed = Vec::new();
    let mut n = 0;
    for z in lo[2]..=hi[2] {
        for y in lo[1]..=hi[1] {
            for x in lo[0]..=hi[0] {
                let p = [x, y, z];
                let wanted = match &filter {
                    Some(f) => crate::cond::block_matches(&*c.server, f, p),
                    None => !keep || empty_at(c, p),
                };
                if !wanted {
                    continue;
                }
                let old = c.server.block(p).unwrap_or(0);
                let broke = destroy && c.server.destroy_block(p);
                let inside = (0..3).all(|i| p[i] != lo[i] && p[i] != hi[i]);
                let set = match inside && (hollow || outline) {
                    true if outline => false,
                    true => put(c, p, &core, strict),
                    false => put(c, p, &block, strict),
                };
                if set && !strict {
                    placed.push((p, old));
                }
                n += i32::from(set || broke);
            }
        }
    }
    // The blocks around hear of it once everything stands.
    for (p, old) in placed {
        c.server.block_placed(p, old);
    }
    if n == 0 {
        return Err(tr("commands.fill.failed", vec![]).into());
    }
    c.ok(tr("commands.fill.success", vec![num(n)]), true);
    Ok(n)
}

fn tellraw(c: &mut Ctx) -> Result<i32, CommandError> {
    let targets = c.targets("targets", true, false)?;
    let msg = crate::util::component(c.arg("message").unwrap_or(""));
    for t in &targets {
        c.server.tell(t.id, msg.clone());
    }
    Ok(targets.len() as i32)
}

fn title(c: &mut Ctx) -> Result<i32, CommandError> {
    let targets = c.targets("targets", true, false)?;
    let (kind, key) = if c.has("clear") {
        (TitleKind::Clear, "commands.title.cleared")
    } else if c.has("reset") {
        (TitleKind::Reset, "commands.title.reset")
    } else if c.has("times") {
        let t = |n: &str| c.arg(n).and_then(args::ticks).unwrap_or(0);
        (
            TitleKind::Times(t("fadeIn"), t("stay"), t("fadeOut")),
            "commands.title.times",
        )
    } else {
        let comp = crate::util::component(c.arg("title").unwrap_or(""));
        if c.has("subtitle") {
            (TitleKind::Subtitle(comp), "commands.title.show.subtitle")
        } else if c.has("actionbar") {
            (TitleKind::ActionBar(comp), "commands.title.show.actionbar")
        } else {
            (TitleKind::Title(comp), "commands.title.show.title")
        }
    };
    for t in &targets {
        c.server.title(t.id, kind.clone());
    }
    let (suffix, arg) = if targets.len() == 1 {
        (".single", text(&targets[0].name))
    } else {
        (".multiple", num(targets.len()))
    };
    c.ok(tr(&format!("{key}{suffix}"), vec![arg]), true);
    Ok(targets.len() as i32)
}

fn transfer(c: &mut Ctx) -> Result<i32, CommandError> {
    let host = c.arg("hostname").unwrap_or("").to_owned();
    let port: i32 = c.arg("port").and_then(|p| p.parse().ok()).unwrap_or(25565);
    let targets = if c.arg("players").is_some() {
        c.targets("players", true, false)?
    } else {
        vec![c.player()?]
    };
    for t in &targets {
        c.server.transfer(t.id, &host, port);
    }
    let (key, arg) = if targets.len() == 1 {
        ("commands.transfer.success.single", text(&targets[0].name))
    } else {
        ("commands.transfer.success.multiple", num(targets.len()))
    };
    c.ok(tr(key, vec![arg, text(&host), num(port)]), true);
    Ok(targets.len() as i32)
}

fn random(c: &mut Ctx) -> Result<i32, CommandError> {
    if c.has("reset") {
        return random_reset(c);
    }
    let raw = c.arg("range").unwrap_or("1..6");
    let bound = |t: &str| -> Result<Option<i64>, CommandError> {
        if t.is_empty() {
            return Ok(None);
        }
        match t.parse::<i64>() {
            Ok(v) if i32::try_from(v).is_ok() => Ok(Some(v)),
            _ => Err(tr("parsing.int.invalid", vec![text(t)]).into()),
        }
    };
    let (lo, hi) = match raw.split_once("..") {
        Some((a, b)) => (bound(a)?, bound(b)?),
        None => {
            let v = bound(raw)?.ok_or_else(|| tr("argument.range.empty", vec![]))?;
            (Some(v), Some(v))
        }
    };
    let min = lo.unwrap_or(i64::from(i32::MIN));
    let max = hi.unwrap_or(i64::from(i32::MAX));
    if max < min {
        return Err(tr("argument.range.swapped", vec![]).into());
    }
    let span = max - min;
    if span == 0 {
        return Err(tr("commands.random.error.range_too_small", vec![]).into());
    }
    if span >= i64::from(i32::MAX) {
        return Err(tr("commands.random.error.range_too_large", vec![]).into());
    }
    let (min, max) = (min as i32, max as i32);
    let seed = c.server.world_ref().seed;
    let v = match c.arg("sequence") {
        Some(id) => {
            let id = crate::state::normalize(id);
            c.server.cmd().seq().get(&id, seed).between(min, max)
        }
        None => c.server.cmd().seq().level.between(min, max),
    };
    if c.has("roll") {
        let msg = tr(
            "commands.random.roll",
            vec![text(&c.source.name), num(v), num(min), num(max)],
        );
        broadcast(c, msg);
    } else {
        c.ok(tr("commands.random.sample.success", vec![num(v)]), false);
    }
    Ok(v)
}

// The reset forms of the random command.
fn random_reset(c: &mut Ctx) -> Result<i32, CommandError> {
    let seed = c.server.world_ref().seed;
    let salt = match c.arg("seed") {
        Some(s) => Some(
            s.parse::<i32>()
                .map_err(|_| tr("parsing.int.invalid", vec![text(s)]))?,
        ),
        None => None,
    };
    let flag = |c: &Ctx, name: &str| c.arg(name).is_none_or(|v| v == "true");
    let world = flag(c, "includeWorldSeed");
    let id = flag(c, "includeSequenceId");
    match c.arg("sequence") {
        None => {
            let n = {
                let mut seqs = c.server.cmd().seq();
                if let Some(salt) = salt {
                    seqs.set_defaults(salt, world, id);
                }
                seqs.clear()
            };
            c.ok(tr("commands.random.reset.all.success", vec![num(n)]), false);
            Ok(n as i32)
        }
        Some(raw) => {
            let key = crate::state::normalize(raw);
            {
                let mut seqs = c.server.cmd().seq();
                match salt {
                    Some(salt) => seqs.reset_with(&key, seed, salt, world, id),
                    None => seqs.reset(&key, seed),
                }
            }
            c.ok(tr("commands.random.reset.success", vec![text(&key)]), false);
            Ok(1)
        }
    }
}
