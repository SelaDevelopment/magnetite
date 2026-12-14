use crate::lang::text;
use crate::outbox::Outbox;
use crate::util::{bracketed, component_from_nbt, format_from_nbt, format_to_nbt};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::packets::play::{
    ObjectiveInfo, ObjectiveMethod, ResetScore, ScoreNumberFormat, SetDisplayObjective,
    SetObjective, SetPlayerTeam, SetScore, TeamMethod, TeamParams,
};
use magnetite_text::{Component, NamedColor};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Display slot names in id order.
pub const SLOTS: [&str; 19] = [
    "list",
    "sidebar",
    "below_name",
    "sidebar.team.black",
    "sidebar.team.dark_blue",
    "sidebar.team.dark_green",
    "sidebar.team.dark_aqua",
    "sidebar.team.dark_red",
    "sidebar.team.dark_purple",
    "sidebar.team.gold",
    "sidebar.team.gray",
    "sidebar.team.dark_gray",
    "sidebar.team.blue",
    "sidebar.team.green",
    "sidebar.team.aqua",
    "sidebar.team.red",
    "sidebar.team.light_purple",
    "sidebar.team.yellow",
    "sidebar.team.white",
];

/// The 16 team colors in id order.
pub const COLORS: [NamedColor; 16] = [
    NamedColor::Black,
    NamedColor::DarkBlue,
    NamedColor::DarkGreen,
    NamedColor::DarkAqua,
    NamedColor::DarkRed,
    NamedColor::DarkPurple,
    NamedColor::Gold,
    NamedColor::Gray,
    NamedColor::DarkGray,
    NamedColor::Blue,
    NamedColor::Green,
    NamedColor::Aqua,
    NamedColor::Red,
    NamedColor::LightPurple,
    NamedColor::Yellow,
    NamedColor::White,
];

/// Index of a team color by name.
pub fn color_id(name: &str) -> Option<usize> {
    COLORS.iter().position(|c| c.name() == name)
}

/// Id of a display slot by name.
pub fn slot_id(name: &str) -> Option<usize> {
    SLOTS.iter().position(|s| *s == name)
}

/// How an objective renders its score.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderType {
    /// Plain number.
    Integer,
    Hearts,
}

impl RenderType {
    /// Name used in commands and saves.
    pub fn name(self) -> &'static str {
        match self {
            Self::Integer => "integer",
            Self::Hearts => "hearts",
        }
    }
}

const CUSTOM: [&str; 5] = [
    "dummy",
    "trigger",
    "deathCount",
    "playerKillCount",
    "totalKillCount",
];

/// Names of the criteria without a stat, for suggestions.
pub fn custom_criteria() -> Vec<String> {
    let mut v: Vec<String> = [
        "dummy",
        "trigger",
        "deathCount",
        "playerKillCount",
        "totalKillCount",
        "health",
        "food",
        "air",
        "armor",
        "xp",
        "level",
    ]
    .map(String::from)
    .to_vec();
    for c in COLORS {
        v.push(format!("teamkill.{}", c.name()));
        v.push(format!("killedByTeam.{}", c.name()));
    }
    v
}

/// Read only flag and default render type of a criteria, none when the name is unknown.
pub fn criteria_info(name: &str) -> Option<(bool, RenderType)> {
    if CUSTOM.contains(&name) {
        return Some((false, RenderType::Integer));
    }
    match name {
        "health" => return Some((true, RenderType::Hearts)),
        "food" | "air" | "armor" | "xp" | "level" => return Some((true, RenderType::Integer)),
        _ => {}
    }
    if let Some(c) = name
        .strip_prefix("teamkill.")
        .or_else(|| name.strip_prefix("killedByTeam."))
    {
        return color_id(c).map(|_| (false, RenderType::Integer));
    }
    let (kind, id) = name.split_once(':')?;
    let kind = kind.replace('.', ":");
    let id = id.replace('.', ":");
    stat_exists(&kind, &id).then_some((false, RenderType::Integer))
}

fn stat_exists(kind: &str, id: &str) -> bool {
    use magnetite_data::registries as r;
    match kind {
        "minecraft:mined" => r::BLOCK.id(id).is_some(),
        "minecraft:crafted"
        | "minecraft:used"
        | "minecraft:broken"
        | "minecraft:picked_up"
        | "minecraft:dropped" => r::ITEM.id(id).is_some(),
        "minecraft:killed" | "minecraft:killed_by" => r::ENTITY_TYPE.id(id).is_some(),
        "minecraft:custom" => r::CUSTOM_STAT.id(id).is_some(),
        _ => false,
    }
}

/// A scoreboard objective.
#[derive(Debug, Clone, PartialEq)]
pub struct Objective {
    /// Unique name.
    pub name: String,
    /// Criteria name.
    pub criteria: String,
    pub display_name: Component,
    /// Render type.
    pub render: RenderType,
    /// Whether score display names follow the holder.
    pub auto_update: bool,
    /// Default number format.
    pub format: Option<ScoreNumberFormat>,
}

impl Objective {
    /// The name in square brackets shown in feedback.
    pub fn formatted(&self) -> Component {
        bracketed(self.display_name.clone())
    }

    /// Whether commands may not write scores.
    pub fn read_only(&self) -> bool {
        criteria_info(&self.criteria).is_some_and(|(r, _)| r)
    }
}

/// One score entry.
#[derive(Debug, Clone, PartialEq)]
pub struct Score {
    pub value: i32,
    /// Whether a trigger is locked.
    pub locked: bool,
    /// Display name override.
    pub display: Option<Component>,
    /// Number format override.
    pub format: Option<ScoreNumberFormat>,
}

impl Default for Score {
    fn default() -> Self {
        Self {
            value: 0,
            locked: true,
            display: None,
            format: None,
        }
    }
}

/// Team name tag and death message visibility.
pub const VISIBILITY: [&str; 4] = ["always", "never", "hideForOtherTeams", "hideForOwnTeam"];
/// Team collision rules.
pub const COLLISION: [&str; 4] = ["always", "never", "pushOtherTeams", "pushOwnTeam"];

/// A scoreboard team.
#[derive(Debug, Clone, PartialEq)]
pub struct Team {
    /// Unique name.
    pub name: String,
    pub display_name: Component,
    /// Prefix of member names.
    pub prefix: Component,
    /// Suffix of member names.
    pub suffix: Component,
    /// Whether members hurt each other.
    pub friendly_fire: bool,
    /// Whether members see invisible teammates.
    pub see_invisible: bool,
    /// Name tag visibility id.
    pub name_tags: usize,
    /// Death message visibility id.
    pub death_messages: usize,
    /// Collision rule id.
    pub collision: usize,
    /// Team color index.
    pub color: Option<usize>,
    /// Member names.
    pub players: BTreeSet<String>,
}

impl Team {
    fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            display_name: text(name),
            prefix: text(""),
            suffix: text(""),
            friendly_fire: true,
            see_invisible: true,
            name_tags: 0,
            death_messages: 0,
            collision: 0,
            color: None,
            players: BTreeSet::new(),
        }
    }

    /// The team name in brackets and its color.
    pub fn formatted(&self) -> Component {
        let c = bracketed(self.display_name.clone());
        match self.color {
            Some(i) => c.color(COLORS[i]),
            None => c,
        }
    }

    fn options(&self) -> i8 {
        i8::from(self.friendly_fire) | (i8::from(self.see_invisible) << 1)
    }

    fn params(&self) -> TeamParams {
        TeamParams {
            display_name: self.display_name.clone(),
            prefix: self.prefix.clone(),
            suffix: self.suffix.clone(),
            name_tag_visibility: self.name_tags as i32,
            collision_rule: self.collision as i32,
            color: self
                .color
                .map(|c| magnetite_protocol::types::VarInt(c as i32)),
            options: self.options(),
        }
    }
}

/// Objectives, scores, display slots and teams.
#[derive(Debug, Default, Clone)]
pub struct Scoreboard {
    /// Objectives by name.
    pub objectives: BTreeMap<String, Objective>,
    /// Scores by holder name and objective name.
    pub scores: BTreeMap<String, BTreeMap<String, Score>>,
    /// Objective name per display slot.
    pub display: [Option<String>; 19],
    /// Teams by name.
    pub teams: BTreeMap<String, Team>,
    team_of: HashMap<String, String>,
    teams_version: u64,
    tracked: BTreeSet<String>,
    /// Packets to send.
    pub out: Outbox,
}

fn info(o: &Objective) -> ObjectiveInfo {
    ObjectiveInfo {
        display_name: o.display_name.clone(),
        render_type: o.render as i32,
        number_format: o.format.clone(),
    }
}

impl Scoreboard {
    /// Objective by name.
    pub fn objective(&self, name: &str) -> Option<&Objective> {
        self.objectives.get(name)
    }

    /// Adds an objective.
    pub fn add_objective(&mut self, o: Objective) {
        self.objectives.insert(o.name.clone(), o);
    }

    fn changed(&mut self, name: &str) {
        if self.tracked.contains(name)
            && let Some(o) = self.objectives.get(name)
        {
            self.out.broadcast(&SetObjective {
                name: name.to_owned(),
                method: ObjectiveMethod::Change(info(o)),
            });
        }
    }

    /// Changes an objective display name.
    pub fn set_display_name(&mut self, name: &str, c: Component) {
        if let Some(o) = self.objectives.get_mut(name) {
            o.display_name = c;
        }
        self.changed(name);
    }

    /// Changes an objective render type.
    pub fn set_render(&mut self, name: &str, r: RenderType) {
        if let Some(o) = self.objectives.get_mut(name) {
            o.render = r;
        }
        self.changed(name);
    }

    /// Changes whether scores follow holder names.
    pub fn set_auto_update(&mut self, name: &str, v: bool) {
        if let Some(o) = self.objectives.get_mut(name) {
            o.auto_update = v;
        }
        self.changed(name);
    }

    /// Changes the default number format of an objective.
    pub fn set_format(&mut self, name: &str, f: Option<ScoreNumberFormat>) {
        if let Some(o) = self.objectives.get_mut(name) {
            o.format = f;
        }
        self.changed(name);
    }

    /// Removes an objective with its scores and display slots.
    pub fn remove_objective(&mut self, name: &str) {
        if self.objectives.remove(name).is_none() {
            return;
        }
        for slot in 0..SLOTS.len() {
            if self.display[slot].as_deref() == Some(name) {
                self.set_display(slot, None);
            }
        }
        for s in self.scores.values_mut() {
            s.remove(name);
        }
        self.scores.retain(|_, s| !s.is_empty());
        if self.tracked.contains(name) {
            self.stop_tracking(name);
        }
    }

    /// Value of a score.
    pub fn get(&self, holder: &str, objective: &str) -> Option<&Score> {
        self.scores.get(holder)?.get(objective)
    }

    /// Score entry, created when missing.
    pub fn entry(&mut self, holder: &str, objective: &str) -> &mut Score {
        self.scores
            .entry(holder.to_owned())
            .or_default()
            .entry(objective.to_owned())
            .or_default()
    }

    fn send_score(&mut self, holder: &str, objective: &str) {
        let Some(s) = self.get(holder, objective).cloned() else {
            return;
        };
        if self.tracked.contains(objective) {
            self.out.broadcast(&SetScore {
                owner: holder.to_owned(),
                objective: objective.to_owned(),
                score: s.value,
                display: s.display,
                number_format: s.format,
            });
        }
    }

    /// Sets a score value, creating the entry, with the vanilla change rules.
    pub fn set_score(
        &mut self,
        holder: &str,
        objective: &str,
        value: i32,
        holder_display: Option<Component>,
    ) {
        let auto = self
            .objectives
            .get(objective)
            .is_some_and(|o| o.auto_update);
        let new = !self
            .scores
            .get(holder)
            .is_some_and(|s| s.contains_key(objective));
        let s = self.entry(holder, objective);
        let mut changed = new;
        if auto
            && let Some(d) = holder_display
            && s.display.as_ref() != Some(&d)
        {
            s.display = Some(d);
            changed = true;
        }
        if s.value != value {
            s.value = value;
            changed = true;
        }
        if changed {
            self.send_score(holder, objective);
        }
    }

    /// Current value, zero for a missing entry.
    pub fn value(&self, holder: &str, objective: &str) -> i32 {
        self.get(holder, objective).map_or(0, |s| s.value)
    }

    /// Sets the display override of a score.
    pub fn set_score_display(&mut self, holder: &str, objective: &str, d: Option<Component>) {
        let new = !self
            .scores
            .get(holder)
            .is_some_and(|s| s.contains_key(objective));
        let s = self.entry(holder, objective);
        if new || s.display != d {
            s.display = d;
            self.send_score(holder, objective);
        }
    }

    /// Sets the number format override of a score.
    pub fn set_score_format(
        &mut self,
        holder: &str,
        objective: &str,
        f: Option<ScoreNumberFormat>,
    ) {
        self.entry(holder, objective).format = f;
        self.send_score(holder, objective);
    }

    /// Locks or unlocks a trigger score.
    pub fn set_locked(&mut self, holder: &str, objective: &str, locked: bool) {
        let new = !self
            .scores
            .get(holder)
            .is_some_and(|s| s.contains_key(objective));
        self.entry(holder, objective).locked = locked;
        if new {
            self.send_score(holder, objective);
        }
    }

    /// Removes every score of a holder.
    pub fn reset_all(&mut self, holder: &str) {
        if self.scores.remove(holder).is_some() && !self.tracked.is_empty() {
            self.out.broadcast(&ResetScore {
                owner: holder.to_owned(),
                objective: None,
            });
        }
    }

    /// Removes one score of a holder.
    pub fn reset_one(&mut self, holder: &str, objective: &str) {
        let Some(s) = self.scores.get_mut(holder) else {
            return;
        };
        let removed = s.remove(objective).is_some();
        if s.is_empty() {
            self.scores.remove(holder);
            if !self.tracked.is_empty() {
                self.out.broadcast(&ResetScore {
                    owner: holder.to_owned(),
                    objective: None,
                });
            }
        } else if removed && self.tracked.contains(objective) {
            self.out.broadcast(&ResetScore {
                owner: holder.to_owned(),
                objective: Some(objective.to_owned()),
            });
        }
    }

    /// Names that have scores.
    pub fn tracked_players(&self) -> Vec<String> {
        self.scores.keys().cloned().collect()
    }

    /// Entries of an objective as holder, score pairs.
    pub fn list_scores(&self, objective: &str) -> Vec<(&String, &Score)> {
        self.scores
            .iter()
            .filter_map(|(h, s)| s.get(objective).map(|s| (h, s)))
            .collect()
    }

    /// Adds to every objective with this criteria for a holder.
    pub fn for_criteria(&mut self, criteria: &str, holder: &str, f: impl Fn(i32) -> i32) {
        let names: Vec<String> = self
            .objectives
            .values()
            .filter(|o| o.criteria == criteria)
            .map(|o| o.name.clone())
            .collect();
        for n in names {
            let cur = self.value(holder, &n);
            self.set_score(holder, &n, f(cur), None);
        }
    }

    // Packets that show an objective to a player.
    fn start_packets(&self, name: &str) -> Vec<Vec<u8>> {
        use magnetite_protocol::Packet;
        let Some(o) = self.objectives.get(name) else {
            return Vec::new();
        };
        let mut v = vec![
            SetObjective {
                name: name.to_owned(),
                method: ObjectiveMethod::Add(info(o)),
            }
            .to_bytes(),
        ];
        for (i, d) in self.display.iter().enumerate() {
            if d.as_deref() == Some(name) {
                v.push(
                    SetDisplayObjective {
                        slot: i as i32,
                        objective: name.to_owned(),
                    }
                    .to_bytes(),
                );
            }
        }
        for (h, s) in self.list_scores(name) {
            v.push(
                SetScore {
                    owner: h.clone(),
                    objective: name.to_owned(),
                    score: s.value,
                    display: s.display.clone(),
                    number_format: s.format.clone(),
                }
                .to_bytes(),
            );
        }
        v
    }

    fn start_tracking(&mut self, name: &str) {
        let p = self.start_packets(name);
        self.out.all.extend(p);
        self.tracked.insert(name.to_owned());
    }

    fn stop_tracking(&mut self, name: &str) {
        self.out.broadcast(&SetObjective {
            name: name.to_owned(),
            method: ObjectiveMethod::Remove,
        });
        for (i, d) in self.display.iter().enumerate() {
            if d.as_deref() == Some(name) {
                self.out.broadcast(&SetDisplayObjective {
                    slot: i as i32,
                    objective: String::new(),
                });
            }
        }
        self.tracked.remove(name);
    }

    fn slot_count(&self, name: &str) -> usize {
        self.display
            .iter()
            .filter(|d| d.as_deref() == Some(name))
            .count()
    }

    /// Shows an objective in a slot or clears the slot.
    pub fn set_display(&mut self, slot: usize, objective: Option<&str>) {
        let old = self.display[slot].take();
        self.display[slot] = objective.map(str::to_owned);
        if old.as_deref() != objective
            && let Some(old) = old
        {
            if self.slot_count(&old) > 0 {
                self.out.broadcast(&SetDisplayObjective {
                    slot: slot as i32,
                    objective: objective.unwrap_or("").to_owned(),
                });
            } else if self.tracked.contains(&old) {
                self.stop_tracking(&old);
            }
        }
        if let Some(o) = objective {
            if self.tracked.contains(o) {
                self.out.broadcast(&SetDisplayObjective {
                    slot: slot as i32,
                    objective: o.to_owned(),
                });
            } else {
                self.start_tracking(o);
            }
        }
    }

    /// Adds a team.
    pub fn add_team(&mut self, name: &str) -> bool {
        if self.teams.contains_key(name) {
            return false;
        }
        let t = Team::new(name);
        self.out.broadcast(&SetPlayerTeam {
            name: name.to_owned(),
            method: TeamMethod::Add(t.params(), Vec::new()),
        });
        self.teams.insert(name.to_owned(), t);
        true
    }

    /// Applies a change to a team and sends it to everyone.
    pub fn modify_team(&mut self, name: &str, f: impl FnOnce(&mut Team)) {
        self.teams_version += 1;
        if let Some(t) = self.teams.get_mut(name) {
            f(t);
            let p = t.params();
            self.out.broadcast(&SetPlayerTeam {
                name: name.to_owned(),
                method: TeamMethod::Change(p),
            });
        }
    }

    /// Removes a team and frees its members.
    pub fn remove_team(&mut self, name: &str) {
        self.teams_version += 1;
        if let Some(t) = self.teams.remove(name) {
            for p in &t.players {
                self.team_of.remove(p);
            }
            self.out.broadcast(&SetPlayerTeam {
                name: name.to_owned(),
                method: TeamMethod::Remove,
            });
        }
    }

    /// A number that changes whenever a team or its members do.
    pub fn teams_version(&self) -> u64 {
        self.teams_version
    }

    /// Team a holder is on.
    pub fn team_of(&self, holder: &str) -> Option<&Team> {
        self.teams.get(self.team_of.get(holder)?)
    }

    /// Puts a holder on a team, leaving the old one.
    pub fn join_team(&mut self, holder: &str, team: &str) -> bool {
        if !self.teams.contains_key(team) {
            return false;
        }
        if self.team_of.contains_key(holder) {
            self.leave_team(holder);
        }
        self.teams_version += 1;
        self.team_of.insert(holder.to_owned(), team.to_owned());
        let added = self
            .teams
            .get_mut(team)
            .is_some_and(|t| t.players.insert(holder.to_owned()));
        if added {
            self.out.broadcast(&SetPlayerTeam {
                name: team.to_owned(),
                method: TeamMethod::Join(vec![holder.to_owned()]),
            });
        }
        added
    }

    /// Takes a holder off its team.
    pub fn leave_team(&mut self, holder: &str) -> bool {
        let Some(team) = self.team_of.remove(holder) else {
            return false;
        };
        self.teams_version += 1;
        if let Some(t) = self.teams.get_mut(&team) {
            t.players.remove(holder);
        }
        self.out.broadcast(&SetPlayerTeam {
            name: team,
            method: TeamMethod::Leave(vec![holder.to_owned()]),
        });
        true
    }

    /// Packets that bring a joining player up to date.
    pub fn join_packets(&self) -> Vec<Vec<u8>> {
        use magnetite_protocol::Packet;
        let mut v = Vec::new();
        for t in self.teams.values() {
            v.push(
                SetPlayerTeam {
                    name: t.name.clone(),
                    method: TeamMethod::Add(t.params(), t.players.iter().cloned().collect()),
                }
                .to_bytes(),
            );
        }
        for name in &self.tracked {
            v.extend(self.start_packets(name));
        }
        v
    }

    /// Saved form in the vanilla scoreboard data layout.
    pub fn to_nbt(&self) -> Compound {
        let mut root = Compound::new();
        let objectives: Vec<Tag> = self
            .objectives
            .values()
            .map(|o| {
                let mut c = Compound::new();
                c.insert("Name".into(), Tag::String(o.name.clone()));
                c.insert("CriteriaName".into(), Tag::String(o.criteria.clone()));
                c.insert("DisplayName".into(), o.display_name.to_nbt());
                c.insert("RenderType".into(), Tag::String(o.render.name().into()));
                c.insert("display_auto_update".into(), Tag::from(o.auto_update));
                if let Some(f) = &o.format {
                    c.insert("format".into(), format_to_nbt(f));
                }
                Tag::Compound(c)
            })
            .collect();
        root.insert("Objectives".into(), Tag::List(objectives));
        let mut scores = Vec::new();
        for (h, m) in &self.scores {
            for (o, s) in m {
                let mut c = Compound::new();
                c.insert("Name".into(), Tag::String(h.clone()));
                c.insert("Objective".into(), Tag::String(o.clone()));
                c.insert("Score".into(), Tag::Int(s.value));
                c.insert("Locked".into(), Tag::from(s.locked));
                if let Some(d) = &s.display {
                    c.insert("display".into(), d.to_nbt());
                }
                if let Some(f) = &s.format {
                    c.insert("format".into(), format_to_nbt(f));
                }
                scores.push(Tag::Compound(c));
            }
        }
        root.insert("PlayerScores".into(), Tag::List(scores));
        let mut slots = Compound::new();
        for (i, d) in self.display.iter().enumerate() {
            if let Some(d) = d {
                slots.insert(SLOTS[i].into(), Tag::String(d.clone()));
            }
        }
        root.insert("DisplaySlots".into(), Tag::Compound(slots));
        let teams: Vec<Tag> = self
            .teams
            .values()
            .map(|t| {
                let mut c = Compound::new();
                c.insert("Name".into(), Tag::String(t.name.clone()));
                c.insert("DisplayName".into(), t.display_name.to_nbt());
                if let Some(i) = t.color {
                    c.insert("TeamColor".into(), Tag::String(COLORS[i].name().into()));
                }
                c.insert("AllowFriendlyFire".into(), Tag::from(t.friendly_fire));
                c.insert("SeeFriendlyInvisibles".into(), Tag::from(t.see_invisible));
                c.insert("MemberNamePrefix".into(), t.prefix.to_nbt());
                c.insert("MemberNameSuffix".into(), t.suffix.to_nbt());
                c.insert(
                    "NameTagVisibility".into(),
                    Tag::String(VISIBILITY[t.name_tags].into()),
                );
                c.insert(
                    "DeathMessageVisibility".into(),
                    Tag::String(VISIBILITY[t.death_messages].into()),
                );
                c.insert(
                    "CollisionRule".into(),
                    Tag::String(COLLISION[t.collision].into()),
                );
                c.insert(
                    "Players".into(),
                    Tag::List(t.players.iter().map(|p| Tag::String(p.clone())).collect()),
                );
                Tag::Compound(c)
            })
            .collect();
        root.insert("Teams".into(), Tag::List(teams));
        root
    }

    /// Loads the saved form, replacing the current contents and sending nothing.
    pub fn load_nbt(&mut self, root: &Compound) {
        *self = Scoreboard {
            teams_version: self.teams_version + 1,
            ..Default::default()
        };
        let list = |k: &str| match root.get(k) {
            Some(Tag::List(l)) => l.clone(),
            _ => Vec::new(),
        };
        let s = |c: &Compound, k: &str| c.get(k).and_then(Tag::as_str).map(str::to_owned);
        let b =
            |c: &Compound, k: &str, d: bool| c.get(k).and_then(Tag::as_i64).map_or(d, |v| v != 0);
        for t in list("Objectives") {
            let Some(c) = t.as_compound() else { continue };
            let Some(name) = s(c, "Name") else { continue };
            let criteria = s(c, "CriteriaName").unwrap_or_else(|| "dummy".into());
            let render = match s(c, "RenderType").as_deref() {
                Some("hearts") => RenderType::Hearts,
                _ => RenderType::Integer,
            };
            self.objectives.insert(
                name.clone(),
                Objective {
                    name: name.clone(),
                    criteria,
                    display_name: c
                        .get("DisplayName")
                        .map_or_else(|| text(&name), component_from_nbt),
                    render,
                    auto_update: b(c, "display_auto_update", false),
                    format: c.get("format").and_then(format_from_nbt),
                },
            );
        }
        for t in list("PlayerScores") {
            let Some(c) = t.as_compound() else { continue };
            let (Some(h), Some(o)) = (s(c, "Name"), s(c, "Objective")) else {
                continue;
            };
            if !self.objectives.contains_key(&o) {
                continue;
            }
            let e = self.entry(&h, &o);
            e.value = c.get("Score").and_then(Tag::as_i64).unwrap_or(0) as i32;
            e.locked = b(c, "Locked", false);
            e.display = c.get("display").map(component_from_nbt);
            e.format = c.get("format").and_then(format_from_nbt);
        }
        if let Some(Tag::Compound(slots)) = root.get("DisplaySlots") {
            for (k, v) in slots {
                if let (Some(i), Some(o)) = (slot_id(k), v.as_str())
                    && self.objectives.contains_key(o)
                {
                    self.display[i] = Some(o.to_owned());
                    self.tracked.insert(o.to_owned());
                }
            }
        }
        for t in list("Teams") {
            let Some(c) = t.as_compound() else { continue };
            let Some(name) = s(c, "Name") else { continue };
            let mut team = Team::new(&name);
            if let Some(d) = c.get("DisplayName") {
                team.display_name = component_from_nbt(d);
            }
            team.color = s(c, "TeamColor").and_then(|n| color_id(&n));
            team.friendly_fire = b(c, "AllowFriendlyFire", true);
            team.see_invisible = b(c, "SeeFriendlyInvisibles", true);
            if let Some(d) = c.get("MemberNamePrefix") {
                team.prefix = component_from_nbt(d);
            }
            if let Some(d) = c.get("MemberNameSuffix") {
                team.suffix = component_from_nbt(d);
            }
            let pick = |key: &str, names: &[&str; 4]| {
                s(c, key)
                    .and_then(|n| names.iter().position(|x| *x == n))
                    .unwrap_or(0)
            };
            team.name_tags = pick("NameTagVisibility", &VISIBILITY);
            team.death_messages = pick("DeathMessageVisibility", &VISIBILITY);
            team.collision = pick("CollisionRule", &COLLISION);
            if let Some(Tag::List(p)) = c.get("Players") {
                for n in p.iter().filter_map(Tag::as_str) {
                    team.players.insert(n.to_owned());
                    self.team_of.insert(n.to_owned(), name.clone());
                }
            }
            self.teams.insert(name, team);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dummy(name: &str) -> Objective {
        Objective {
            name: name.into(),
            criteria: "dummy".into(),
            display_name: text(name),
            render: RenderType::Integer,
            auto_update: false,
            format: None,
        }
    }

    #[test]
    fn display_slot_starts_tracking_and_sends_packets() {
        let mut sb = Scoreboard::default();
        sb.add_objective(dummy("a"));
        sb.set_score("steve", "a", 5, None);
        assert!(sb.out.all.is_empty());
        sb.set_display(1, Some("a"));
        assert_eq!(sb.out.all.len(), 3);
        sb.out.all.clear();
        sb.set_score("steve", "a", 6, None);
        assert_eq!(sb.out.all.len(), 1);
        sb.set_display(1, None);
        assert!(sb.tracked.is_empty());
    }

    #[test]
    fn teams_and_save_roundtrip() {
        let mut sb = Scoreboard::default();
        assert!(sb.add_team("red"));
        assert!(!sb.add_team("red"));
        assert!(sb.join_team("steve", "red"));
        sb.modify_team("red", |t| t.color = color_id("red"));
        sb.add_objective(dummy("kills"));
        sb.set_score("steve", "kills", 3, None);
        sb.set_display(0, Some("kills"));
        let saved = sb.to_nbt();
        let mut other = Scoreboard::default();
        other.load_nbt(&saved);
        assert_eq!(other.value("steve", "kills"), 3);
        assert_eq!(other.team_of("steve").map(|t| t.name.as_str()), Some("red"));
        assert_eq!(other.display[0].as_deref(), Some("kills"));
        assert!(other.leave_team("steve"));
        assert!(other.team_of("steve").is_none());
    }

    #[test]
    fn criteria_rules() {
        assert_eq!(criteria_info("dummy"), Some((false, RenderType::Integer)));
        assert_eq!(criteria_info("health"), Some((true, RenderType::Hearts)));
        assert!(criteria_info("teamkill.red").is_some());
        assert!(criteria_info("nope").is_none());
    }
}
