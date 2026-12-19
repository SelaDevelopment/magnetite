use crate::dispatch::{CommandError, Ctx};
use crate::lang::{text, tr};
use crate::selector::{Selector, Source, Target};
use crate::server::Server;
use crate::util::{err, join, num};
use magnetite_protocol::packets::play::ScoreNumberFormat;
use magnetite_text::{Component, HoverEvent};

type R = Result<i32, CommandError>;

#[derive(Clone)]
pub(crate) struct Holder {
    pub(crate) name: String,
    /// The name feedback shows.
    pub(crate) display: Component,
    /// The display name of an entity.
    pub(crate) shown: Option<Component>,
}

impl Holder {
    /// A holder that is only a name.
    pub(crate) fn plain(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            display: text(name),
            shown: None,
        }
    }

    /// An entity as a score holder.
    pub(crate) fn of(server: &dyn Server, who: &Target) -> Self {
        let name = crate::util::holder_name(who);
        let shown = server.shown_name(who);
        let mut display = shown.clone();
        display.style.hover = Some(Box::new(HoverEvent::Text(text(&name))));
        Self {
            name,
            display,
            shown: Some(shown),
        }
    }
}

/// Score holders an argument names.
pub(crate) fn find_holders(
    server: &dyn Server,
    source: &Source,
    dim: &str,
    t: &str,
    wildcard: bool,
) -> Result<Vec<Holder>, CommandError> {
    if t == "*" {
        if !wildcard {
            return Ok(vec![Holder::plain("*")]);
        }
        let all = server.cmd().scoreboard.tracked_players();
        if all.is_empty() {
            return Err(err("argument.scoreHolder.empty"));
        }
        return Ok(all.iter().map(|n| Holder::plain(n)).collect());
    }
    if t.starts_with('@') {
        let list = Selector::parse(t)?.find(server, source, dim)?;
        if list.is_empty() {
            return Err(err("argument.entity.notfound.entity"));
        }
        return Ok(list.iter().map(|e| Holder::of(server, e)).collect());
    }
    if t.starts_with('#') {
        return Ok(vec![Holder::plain(t)]);
    }
    let known = match uuid::Uuid::parse_str(t) {
        Ok(id) => server.look(false, &|b| b.uuid == id).into_iter().next(),
        Err(_) => server
            .players()
            .into_iter()
            .find(|p| p.name.eq_ignore_ascii_case(t)),
    };
    let holder = known.map_or_else(|| Holder::plain(t), |e| Holder::of(server, &e));
    Ok(vec![holder])
}

pub(crate) fn holders(c: &mut Ctx, arg: &str, wildcard: bool) -> Result<Vec<Holder>, CommandError> {
    let t = c.arg(arg).unwrap_or("");
    find_holders(&*c.server, c.source, &c.env.dim, t, wildcard)
}

pub(crate) fn objective(
    c: &Ctx,
    arg: &str,
    writable: bool,
) -> Result<crate::score::Objective, CommandError> {
    let n = c.arg(arg).unwrap_or("");
    let o = c
        .server
        .cmd()
        .scoreboard
        .objective(n)
        .cloned()
        .ok_or_else(|| CommandError::from(tr("arguments.objective.notFound", vec![text(n)])))?;
    if writable && o.read_only() {
        return Err(tr("arguments.objective.readonly", vec![text(n)]).into());
    }
    Ok(o)
}

// The response rule of vanilla for counting elements.
pub(crate) struct Tracker {
    pub(crate) total: i32,
    pub(crate) count: i32,
    pub(crate) only: Option<usize>,
    pub(crate) nz: i32,
    pub(crate) only_nz: Option<usize>,
}

impl Tracker {
    pub(crate) fn new() -> Self {
        Self {
            total: 0,
            count: 0,
            only: None,
            nz: 0,
            only_nz: None,
        }
    }

    pub(crate) fn track(&mut self, index: usize, v: i32) {
        self.total = self.total.wrapping_add(v);
        self.count += 1;
        self.only = if self.count == 1 { Some(index) } else { None };
        if v != 0 {
            self.nz += 1;
            self.only_nz = if self.nz == 1 { Some(index) } else { None };
        }
    }

    pub(crate) fn pick(&self, any: bool) -> (Option<usize>, i32) {
        if any {
            (self.only, self.count)
        } else {
            (self.only_nz, self.nz)
        }
    }
}

fn parse_format(c: &Ctx) -> Result<Option<ScoreNumberFormat>, CommandError> {
    let lits = c.lits();
    Ok(if lits.contains(&"blank") {
        Some(ScoreNumberFormat::Blank)
    } else if lits.contains(&"fixed") {
        Some(ScoreNumberFormat::Fixed(c.filled("contents")?))
    } else if lits.contains(&"styled") {
        crate::util::parse_style(c.last()).map(ScoreNumberFormat::Styled)
    } else {
        None
    })
}

pub fn scoreboard(c: &mut Ctx) -> R {
    let lits = c.lits();
    if lits.get(1) == Some(&"objectives") {
        return objectives(c, &lits);
    }
    players(c, &lits)
}

fn objectives(c: &mut Ctx, lits: &[&str]) -> R {
    match lits.get(2).copied().unwrap_or("") {
        "list" => {
            let list: Vec<Component> = c
                .server
                .cmd()
                .scoreboard
                .objectives
                .values()
                .map(|o| o.formatted())
                .collect();
            let n = list.len() as i32;
            if list.is_empty() {
                c.ok(
                    tr("commands.scoreboard.objectives.list.empty", vec![]),
                    false,
                );
            } else {
                c.ok(
                    tr(
                        "commands.scoreboard.objectives.list.success",
                        vec![num(n), join(list)],
                    ),
                    false,
                );
            }
            Ok(n)
        }
        "add" => {
            let name = c.arg("objective").unwrap_or("").to_owned();
            let crit = c.arg("criteria").unwrap_or("").to_owned();
            let (_, render) = crate::score::criteria_info(&crit).ok_or_else(|| {
                CommandError::from(tr("argument.criteria.invalid", vec![text(&crit)]))
            })?;
            if c.server.cmd().scoreboard.objective(&name).is_some() {
                return Err(err("commands.scoreboard.objectives.add.duplicate"));
            }
            let display = c
                .arg("displayName")
                .map_or_else(|| Ok(text(&name)), |_| c.filled("displayName"))?;
            c.server
                .cmd_mut()
                .scoreboard
                .add_objective(crate::score::Objective {
                    name: name.clone(),
                    criteria: crit,
                    display_name: display,
                    render,
                    auto_update: false,
                    format: None,
                });
            let o = objective(c, "objective", false)?;
            c.ok(
                tr(
                    "commands.scoreboard.objectives.add.success",
                    vec![o.formatted()],
                ),
                true,
            );
            Ok(c.server.cmd().scoreboard.objectives.len() as i32)
        }
        "remove" => {
            let o = objective(c, "objective", false)?;
            c.server.cmd_mut().scoreboard.remove_objective(&o.name);
            c.ok(
                tr(
                    "commands.scoreboard.objectives.remove.success",
                    vec![o.formatted()],
                ),
                true,
            );
            Ok(c.server.cmd().scoreboard.objectives.len() as i32)
        }
        "setdisplay" => {
            let slot_name = c.arg("slot").unwrap_or("");
            let slot = crate::score::slot_id(slot_name).ok_or_else(|| {
                CommandError::from(tr(
                    "argument.scoreboardDisplaySlot.invalid",
                    vec![text(slot_name)],
                ))
            })?;
            let current = c.server.cmd().scoreboard.display[slot].clone();
            if c.arg("objective").is_none() {
                if current.is_none() {
                    return Err(err("commands.scoreboard.objectives.display.alreadyEmpty"));
                }
                c.server.cmd_mut().scoreboard.set_display(slot, None);
                c.ok(
                    tr(
                        "commands.scoreboard.objectives.display.cleared",
                        vec![text(slot_name)],
                    ),
                    true,
                );
                return Ok(0);
            }
            let o = objective(c, "objective", false)?;
            if current.as_deref() == Some(o.name.as_str()) {
                return Err(err("commands.scoreboard.objectives.display.alreadySet"));
            }
            c.server
                .cmd_mut()
                .scoreboard
                .set_display(slot, Some(&o.name));
            c.ok(
                tr(
                    "commands.scoreboard.objectives.display.set",
                    vec![text(slot_name), o.display_name.clone()],
                ),
                true,
            );
            Ok(0)
        }
        _ => modify_objective(c, lits),
    }
}

fn modify_objective(c: &mut Ctx, lits: &[&str]) -> R {
    let o = objective(c, "objective", false)?;
    match lits.get(3).copied().unwrap_or("") {
        "displayname" => {
            let d = c.filled("displayName")?;
            if o.display_name != d {
                c.server.cmd_mut().scoreboard.set_display_name(&o.name, d);
                let n = c.server.cmd().scoreboard.objective(&o.name).cloned();
                if let Some(n) = n {
                    c.ok(
                        tr(
                            "commands.scoreboard.objectives.modify.displayname",
                            vec![text(&n.name), n.formatted()],
                        ),
                        true,
                    );
                }
            }
        }
        "rendertype" => {
            let r = if c.last() == "hearts" {
                crate::score::RenderType::Hearts
            } else {
                crate::score::RenderType::Integer
            };
            if o.render != r {
                c.server.cmd_mut().scoreboard.set_render(&o.name, r);
                c.ok(
                    tr(
                        "commands.scoreboard.objectives.modify.rendertype",
                        vec![o.formatted()],
                    ),
                    true,
                );
            }
        }
        "displayautoupdate" => {
            let v = c.last() == "true";
            if o.auto_update != v {
                c.server.cmd_mut().scoreboard.set_auto_update(&o.name, v);
                let key = if v {
                    "commands.scoreboard.objectives.modify.displayAutoUpdate.enable"
                } else {
                    "commands.scoreboard.objectives.modify.displayAutoUpdate.disable"
                };
                c.ok(tr(key, vec![text(&o.name), o.formatted()]), true);
            }
        }
        _ => {
            let f = parse_format(c)?;
            let set = f.is_some();
            c.server.cmd_mut().scoreboard.set_format(&o.name, f);
            let key = if set {
                "commands.scoreboard.objectives.modify.objectiveFormat.set"
            } else {
                "commands.scoreboard.objectives.modify.objectiveFormat.clear"
            };
            c.ok(tr(key, vec![text(&o.name)]), true);
        }
    }
    Ok(0)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn feedback(
    c: &mut Ctx,
    t: &Tracker,
    hs: &[Holder],
    any: bool,
    key: &str,
    pre: Vec<Component>,
    post: Vec<Component>,
    single_total: bool,
) -> R {
    let (only, count) = t.pick(any);
    let mut a = pre;
    let suffix = match only {
        Some(i) => {
            a.push(hs[i].display.clone());
            if single_total {
                a.push(num(t.total));
            }
            "single"
        }
        None => {
            a.push(num(count));
            "multiple"
        }
    };
    a.extend(post);
    c.ok(tr(&format!("{key}.{suffix}"), a), true);
    Ok(t.total)
}

fn players(c: &mut Ctx, lits: &[&str]) -> R {
    let sub = lits.get(2).copied().unwrap_or("");
    match sub {
        "list" => {
            if c.arg("target").is_none() {
                let list = c.server.cmd().scoreboard.tracked_players();
                let n = list.len() as i32;
                if list.is_empty() {
                    c.ok(tr("commands.scoreboard.players.list.empty", vec![]), false);
                } else {
                    let names = join(list.iter().map(text).collect());
                    c.ok(
                        tr(
                            "commands.scoreboard.players.list.success",
                            vec![num(n), names],
                        ),
                        false,
                    );
                }
                return Ok(n);
            }
            let h = holders(c, "target", false)?.remove(0);
            let entries: Vec<(String, i32)> = c
                .server
                .cmd()
                .scoreboard
                .scores
                .get(&h.name)
                .map(|m| m.iter().map(|(o, s)| (o.clone(), s.value)).collect())
                .unwrap_or_default();
            if entries.is_empty() {
                c.ok(
                    tr(
                        "commands.scoreboard.players.list.entity.empty",
                        vec![h.display],
                    ),
                    false,
                );
            } else {
                c.ok(
                    tr(
                        "commands.scoreboard.players.list.entity.success",
                        vec![h.display, num(entries.len())],
                    ),
                    false,
                );
                for (o, v) in &entries {
                    let f = c
                        .server
                        .cmd()
                        .scoreboard
                        .objective(o)
                        .map_or_else(|| text(o), |x| x.formatted());
                    c.ok(
                        tr(
                            "commands.scoreboard.players.list.entity.entry",
                            vec![f, num(v)],
                        ),
                        false,
                    );
                }
            }
            Ok(entries.len() as i32)
        }
        "get" => {
            let h = holders(c, "target", false)?.remove(0);
            let o = objective(c, "objective", false)?;
            let Some(v) = c
                .server
                .cmd()
                .scoreboard
                .get(&h.name, &o.name)
                .map(|s| s.value)
            else {
                return Err(tr(
                    "commands.scoreboard.players.get.null",
                    vec![text(&o.name), h.display],
                )
                .into());
            };
            c.ok(
                tr(
                    "commands.scoreboard.players.get.success",
                    vec![h.display, num(v), o.formatted()],
                ),
                false,
            );
            Ok(v)
        }
        "set" | "add" | "remove" => {
            let hs = holders(c, "targets", true)?;
            let o = objective(c, "objective", true)?;
            let value: i32 = c.arg("score").and_then(|s| s.parse().ok()).unwrap_or(0);
            let mut t = Tracker::new();
            for (i, h) in hs.iter().enumerate() {
                let cur = c.server.cmd().scoreboard.value(&h.name, &o.name);
                let new = match sub {
                    "set" => value,
                    "add" => cur.wrapping_add(value),
                    _ => cur.wrapping_sub(value),
                };
                c.server
                    .cmd_mut()
                    .scoreboard
                    .set_score(&h.name, &o.name, new, h.shown.clone());
                t.track(i, if sub == "set" { value } else { new });
            }
            let key = format!("commands.scoreboard.players.{sub}.success");
            if sub == "set" {
                if t.nz == 0 && hs.is_empty() {
                    return Ok(0);
                }
                return feedback(
                    c,
                    &t,
                    &hs,
                    false,
                    &key,
                    vec![o.formatted()],
                    vec![num(value)],
                    false,
                );
            }
            let (only, count) = t.pick(true);
            match only {
                Some(i) => c.ok(
                    tr(
                        &format!("{key}.single"),
                        vec![
                            num(value),
                            o.formatted(),
                            hs[i].display.clone(),
                            num(t.total),
                        ],
                    ),
                    true,
                ),
                None => c.ok(
                    tr(
                        &format!("{key}.multiple"),
                        vec![num(value), o.formatted(), num(count)],
                    ),
                    true,
                ),
            }
            Ok(t.total)
        }
        "reset" => {
            let hs = holders(c, "targets", true)?;
            let mut t = Tracker::new();
            let one = c.arg("objective").is_some();
            let o = if one {
                Some(objective(c, "objective", false)?)
            } else {
                None
            };
            for (i, h) in hs.iter().enumerate() {
                match &o {
                    Some(o) => c.server.cmd_mut().scoreboard.reset_one(&h.name, &o.name),
                    None => c.server.cmd_mut().scoreboard.reset_all(&h.name),
                }
                t.track(i, 1);
            }
            match &o {
                Some(o) => feedback(
                    c,
                    &t,
                    &hs,
                    false,
                    "commands.scoreboard.players.reset.specific",
                    vec![o.formatted()],
                    vec![],
                    false,
                )
                .map(|_| t.total),
                None => feedback(
                    c,
                    &t,
                    &hs,
                    false,
                    "commands.scoreboard.players.reset.all",
                    vec![],
                    vec![],
                    false,
                )
                .map(|_| t.total),
            }
        }
        "enable" => {
            let hs = holders(c, "targets", true)?;
            let o = objective(c, "objective", false)?;
            if o.criteria != "trigger" {
                return Err(err("commands.scoreboard.players.enable.invalid"));
            }
            let mut t = Tracker::new();
            for (i, h) in hs.iter().enumerate() {
                let locked = c
                    .server
                    .cmd()
                    .scoreboard
                    .get(&h.name, &o.name)
                    .is_none_or(|s| s.locked);
                if locked {
                    c.server
                        .cmd_mut()
                        .scoreboard
                        .set_locked(&h.name, &o.name, false);
                    t.track(i, 1);
                } else {
                    t.track(i, 0);
                }
            }
            if t.nz == 0 {
                return Err(err("commands.scoreboard.players.enable.failed"));
            }
            feedback(
                c,
                &t,
                &hs,
                false,
                "commands.scoreboard.players.enable.success",
                vec![o.formatted()],
                vec![],
                false,
            )
        }
        "display" => display(c, lits),
        "operation" => {
            let hs = holders(c, "targets", true)?;
            let src = holders(c, "source", true)?;
            let to = objective(c, "targetObjective", true)?;
            let so = objective(c, "sourceObjective", false)?;
            let op = c.arg("operation").unwrap_or("=").to_owned();
            let mut t = Tracker::new();
            for (i, h) in hs.iter().enumerate() {
                let mut a = c.server.cmd().scoreboard.value(&h.name, &to.name);
                c.server
                    .cmd_mut()
                    .scoreboard
                    .set_score(&h.name, &to.name, a, h.shown.clone());
                for s in &src {
                    let b = c.server.cmd().scoreboard.value(&s.name, &so.name);
                    c.server
                        .cmd_mut()
                        .scoreboard
                        .set_score(&s.name, &so.name, b, s.shown.clone());
                    match op.as_str() {
                        "=" => a = b,
                        "+=" => a = a.wrapping_add(b),
                        "-=" => a = a.wrapping_sub(b),
                        "*=" => a = a.wrapping_mul(b),
                        "/=" | "%=" => {
                            if b == 0 {
                                return Err(err("arguments.operation.div0"));
                            }
                            a = if op == "/=" {
                                floor_div(a, b)
                            } else {
                                floor_mod(a, b)
                            };
                        }
                        "<" => a = a.min(b),
                        ">" => a = a.max(b),
                        "><" => {
                            c.server.cmd_mut().scoreboard.set_score(
                                &s.name,
                                &so.name,
                                a,
                                s.shown.clone(),
                            );
                            a = b;
                        }
                        _ => return Err(err("arguments.operation.invalid")),
                    }
                    c.server
                        .cmd_mut()
                        .scoreboard
                        .set_score(&h.name, &to.name, a, h.shown.clone());
                }
                t.track(i, a);
            }
            let (only, count) = t.pick(true);
            match only {
                Some(i) => c.ok(
                    tr(
                        "commands.scoreboard.players.operation.success.single",
                        vec![to.formatted(), hs[i].display.clone(), num(t.total)],
                    ),
                    true,
                ),
                None => c.ok(
                    tr(
                        "commands.scoreboard.players.operation.success.multiple",
                        vec![to.formatted(), num(count)],
                    ),
                    true,
                ),
            }
            Ok(t.total)
        }
        _ => Err(err("command.unknown.command")),
    }
}

fn display(c: &mut Ctx, lits: &[&str]) -> R {
    let hs = holders(c, "targets", true)?;
    let o = objective(c, "objective", false)?;
    let mut t = Tracker::new();
    let mut post = vec![];
    let key = if lits.get(3) == Some(&"name") {
        let d = c.arg("name").map(|_| c.filled("name")).transpose()?;
        for (i, h) in hs.iter().enumerate() {
            c.server
                .cmd_mut()
                .scoreboard
                .set_score_display(&h.name, &o.name, d.clone());
            t.track(i, 1);
        }
        if d.is_some() {
            post.push(d.clone().unwrap_or_default());
            "commands.scoreboard.players.display.name.set.success"
        } else {
            "commands.scoreboard.players.display.name.clear.success"
        }
    } else {
        let f = parse_format(c)?;
        for (i, h) in hs.iter().enumerate() {
            c.server
                .cmd_mut()
                .scoreboard
                .set_score_format(&h.name, &o.name, f.clone());
            t.track(i, 1);
        }
        if f.is_some() {
            "commands.scoreboard.players.display.numberFormat.set.success"
        } else {
            "commands.scoreboard.players.display.numberFormat.clear.success"
        }
    };
    let (only, count) = t.pick(false);
    let mut a: Vec<Component> = Vec::new();
    if key.contains("name.set") {
        a.extend(post);
    }
    match only {
        Some(i) => a.push(hs[i].display.clone()),
        None => a.push(num(count)),
    }
    a.push(o.formatted());
    let suffix = if only.is_some() { "single" } else { "multiple" };
    c.ok(tr(&format!("{key}.{suffix}"), a), true);
    Ok(t.total)
}

fn floor_div(a: i32, b: i32) -> i32 {
    let q = a.wrapping_div(b);
    if a.wrapping_rem(b) != 0 && ((a < 0) != (b < 0)) {
        q - 1
    } else {
        q
    }
}

fn floor_mod(a: i32, b: i32) -> i32 {
    a.wrapping_sub(floor_div(a, b).wrapping_mul(b))
}
