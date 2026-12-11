use crate::args::GameMode;
use crate::dispatch::CommandError;
use crate::lang::{text, tr};
use uuid::Uuid;

/// An entity a command can target.
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    /// Network entity id.
    pub id: i32,
    /// Entity UUID.
    pub uuid: Uuid,
    /// Name shown in messages.
    pub name: String,
    /// Namespaced entity type id.
    pub kind: String,
    /// Feet position.
    pub pos: [f64; 3],
    /// Yaw and pitch.
    pub rot: [f32; 2],
    /// Game mode for players.
    pub game_mode: Option<GameMode>,
}

impl Target {
    /// Whether this is a player.
    pub fn is_player(&self) -> bool {
        self.kind == "minecraft:player"
    }
}

/// Who runs a command.
#[derive(Debug, Clone, PartialEq)]
pub struct Source {
    /// Player entity id, none for the console.
    pub player: Option<i32>,
    /// Display name.
    pub name: String,
    /// Player UUID.
    pub uuid: Option<Uuid>,
    /// Permission level from zero to four.
    pub level: u8,
    /// Position.
    pub pos: [f64; 3],
    /// Yaw and pitch.
    pub rot: [f32; 2],
}

impl Source {
    /// The server console.
    pub fn console() -> Self {
        Self {
            player: None,
            name: "Server".into(),
            uuid: None,
            level: 4,
            pos: [0.0; 3],
            rot: [0.0; 2],
        }
    }
}

type IntRange = (Option<i64>, Option<i64>);

/// What tag, team, score and data filters read, for callers without a full command server.
#[derive(Clone, Copy)]
pub struct Lookup<'a> {
    /// Tags, teams and scores.
    pub cmd: &'a crate::state::CommandState,
    /// Saved data of an entity by id.
    pub nbt: &'a dyn Fn(i32) -> Option<magnetite_nbt::Compound>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Sort {
    Arbitrary,
    Nearest,
    Furthest,
    Random,
}

/// A parsed entity argument.
#[derive(Debug, Clone, PartialEq)]
pub struct Selector {
    name: Option<String>,
    uuid: Option<Uuid>,
    kind: Option<char>,
    limit: usize,
    sort: Sort,
    players_only: bool,
    names: Vec<(String, bool)>,
    types: Vec<(String, bool)>,
    modes: Vec<(GameMode, bool)>,
    distance: Option<(Option<f64>, Option<f64>)>,
    origin: [Option<f64>; 3],
    tags: Vec<(String, bool)>,
    teams: Vec<(String, bool)>,
    scores: Vec<(String, IntRange)>,
    nbt: Vec<(magnetite_nbt::Tag, bool)>,
    x_rot: Option<(Option<f64>, Option<f64>)>,
    y_rot: Option<(Option<f64>, Option<f64>)>,
    delta: [Option<f64>; 3],
}

impl Selector {
    /// Parses a name, UUID or at sign selector.
    pub fn parse(t: &str) -> Result<Selector, CommandError> {
        let mut s = Selector {
            name: None,
            uuid: None,
            kind: None,
            limit: usize::MAX,
            sort: Sort::Arbitrary,
            players_only: false,
            names: Vec::new(),
            types: Vec::new(),
            modes: Vec::new(),
            distance: None,
            origin: [None; 3],
            tags: Vec::new(),
            teams: Vec::new(),
            scores: Vec::new(),
            nbt: Vec::new(),
            x_rot: None,
            y_rot: None,
            delta: [None; 3],
        };
        let Some(body) = t.strip_prefix('@') else {
            if let Ok(u) = Uuid::parse_str(t) {
                s.uuid = Some(u);
                s.limit = 1;
            } else if !t.is_empty() && t.len() <= 16 {
                s.name = Some(t.to_owned());
                s.limit = 1;
                s.players_only = true;
            } else {
                return Err(tr("argument.entity.invalid", vec![]).into());
            }
            return Ok(s);
        };
        let mut chars = body.chars();
        let kind = chars
            .next()
            .ok_or_else(|| tr("argument.entity.selector.missing", vec![]))?;
        match kind {
            'p' => (s.limit, s.sort, s.players_only) = (1, Sort::Nearest, true),
            'r' => (s.limit, s.sort, s.players_only) = (1, Sort::Random, true),
            'a' => s.players_only = true,
            's' => s.limit = 1,
            'e' => {}
            'n' => (s.limit, s.sort) = (1, Sort::Nearest),
            _ => {
                return Err(tr(
                    "argument.entity.selector.unknown",
                    vec![text(format!("@{kind}"))],
                )
                .into());
            }
        }
        s.kind = Some(kind);
        let rest = chars.as_str();
        if rest.is_empty() {
            return Ok(s);
        }
        let inner = rest
            .strip_prefix('[')
            .and_then(|r| r.strip_suffix(']'))
            .ok_or_else(|| tr("argument.entity.options.unterminated", vec![]))?;
        for opt in inner.split(',').map(str::trim).filter(|o| !o.is_empty()) {
            let (key, value) = opt
                .split_once('=')
                .ok_or_else(|| tr("argument.entity.options.valueless", vec![text(opt)]))?;
            let (value, negated) = match value.trim().strip_prefix('!') {
                Some(v) => (v.trim(), true),
                None => (value.trim(), false),
            };
            let bad = || tr("argument.entity.options.unknown", vec![text(key)]);
            match key.trim() {
                "name" => s.names.push((value.trim_matches('"').to_owned(), negated)),
                "type" => {
                    let id = if value.contains(':') {
                        value.to_owned()
                    } else {
                        format!("minecraft:{value}")
                    };
                    if id == "minecraft:player" && !negated {
                        s.players_only = true;
                    }
                    s.types.push((id, negated));
                }
                "gamemode" => {
                    let m = GameMode::parse(value).ok_or_else(|| {
                        tr("argument.entity.options.mode.invalid", vec![text(value)])
                    })?;
                    s.modes.push((m, negated));
                }
                "limit" => {
                    let n: i64 = value.parse().map_err(|_| bad())?;
                    if n < 1 {
                        return Err(tr("argument.entity.options.limit.toosmall", vec![]).into());
                    }
                    s.limit = n as usize;
                }
                "sort" => {
                    s.sort = match value {
                        "nearest" => Sort::Nearest,
                        "furthest" => Sort::Furthest,
                        "random" => Sort::Random,
                        "arbitrary" => Sort::Arbitrary,
                        _ => {
                            return Err(tr(
                                "argument.entity.options.sort.irreversible",
                                vec![text(value)],
                            )
                            .into());
                        }
                    }
                }
                "distance" => {
                    let range = parse_range(value).ok_or_else(bad)?;
                    s.distance = Some(range);
                }
                "x" | "y" | "z" => {
                    let i = (key.trim().as_bytes()[0] - b'x') as usize;
                    s.origin[i] = Some(value.parse().map_err(|_| bad())?);
                }
                "tag" => s.tags.push((value.to_owned(), negated)),
                "team" => s.teams.push((value.to_owned(), negated)),
                "scores" => {
                    let body = value
                        .strip_prefix('{')
                        .and_then(|v| v.strip_suffix('}'))
                        .ok_or_else(bad)?;
                    for pair in body.split(',').filter(|p| !p.trim().is_empty()) {
                        let (k, r) = pair.split_once('=').ok_or_else(bad)?;
                        let (a, b) = match crate::cond::int_range(r.trim()) {
                            Some(r) => r,
                            None => return Err(bad().into()),
                        };
                        s.scores.push((k.trim().to_owned(), (a, b)));
                    }
                }
                "nbt" => {
                    let t = crate::snbt::parse(value).map_err(|_| bad())?;
                    s.nbt.push((t, negated));
                }
                "x_rotation" => s.x_rot = Some(parse_range(value).ok_or_else(bad)?),
                "y_rotation" => s.y_rot = Some(parse_range(value).ok_or_else(bad)?),
                "dx" | "dy" | "dz" => {
                    let i = (key.trim().as_bytes()[1] - b'x') as usize;
                    s.delta[i] = Some(value.parse().map_err(|_| bad())?);
                }
                _ => return Err(bad().into()),
            }
        }
        Ok(s)
    }

    /// Whether this can match more than one entity.
    pub fn multiple(&self) -> bool {
        self.limit > 1
    }

    /// Whether this only matches players.
    pub fn players_only(&self) -> bool {
        self.players_only
    }

    /// Whether this is the self selector, which player arguments accept.
    pub fn is_self(&self) -> bool {
        self.kind == Some('s')
    }

    /// Whether a position filter limits this to the world of the source, like vanilla.
    pub fn world_limited(&self) -> bool {
        self.distance.is_some()
            || self.origin.iter().any(Option::is_some)
            || self.delta.iter().any(Option::is_some)
    }

    /// Finds the matching entities.
    pub fn resolve(&self, source: &Source, all: &[Target], seed: u64) -> Vec<Target> {
        self.resolve_inner(source, all, seed, None)
    }

    /// Finds the matching entities, also checking tags, scores, teams and data.
    pub fn resolve_with(
        &self,
        source: &Source,
        all: &[Target],
        seed: u64,
        server: &dyn crate::server::Server,
    ) -> Vec<Target> {
        let nbt = |id| server.entity_nbt(id);
        let lookup = Lookup {
            cmd: server.cmd(),
            nbt: &nbt,
        };
        self.resolve_inner(source, all, seed, Some(lookup))
    }

    /// Finds the matching entities, with tags, scores, teams and data read through a lookup.
    pub fn resolve_in(
        &self,
        source: &Source,
        all: &[Target],
        seed: u64,
        lookup: Lookup<'_>,
    ) -> Vec<Target> {
        self.resolve_inner(source, all, seed, Some(lookup))
    }

    fn resolve_inner(
        &self,
        source: &Source,
        all: &[Target],
        seed: u64,
        server: Option<Lookup<'_>>,
    ) -> Vec<Target> {
        if let Some(name) = &self.name {
            return all
                .iter()
                .filter(|t| t.is_player() && t.name.eq_ignore_ascii_case(name))
                .take(1)
                .cloned()
                .collect();
        }
        if let Some(u) = self.uuid {
            return all
                .iter()
                .filter(|t| t.uuid == u)
                .take(1)
                .cloned()
                .collect();
        }
        if self.kind == Some('s') {
            return all
                .iter()
                .filter(|t| Some(t.id) == source.player)
                .filter(|t| self.accepts(t, source) && self.accepts_more(t, server))
                .cloned()
                .collect();
        }
        let origin = std::array::from_fn(|i| self.origin[i].unwrap_or(source.pos[i]));
        let mut out: Vec<Target> = all
            .iter()
            .filter(|t| !self.players_only || t.is_player())
            .filter(|t| self.accepts(t, source) && self.accepts_more(t, server))
            .filter(|t| {
                self.distance.is_none_or(|(lo, hi)| {
                    let d = dist(t.pos, origin);
                    lo.is_none_or(|l| d >= l) && hi.is_none_or(|h| d <= h)
                })
            })
            .cloned()
            .collect();
        match self.sort {
            Sort::Arbitrary => {}
            Sort::Nearest => {
                out.sort_by(|a, b| dist(a.pos, origin).total_cmp(&dist(b.pos, origin)))
            }
            Sort::Furthest => {
                out.sort_by(|a, b| dist(b.pos, origin).total_cmp(&dist(a.pos, origin)))
            }
            Sort::Random => {
                let mut rng = crate::numbers::Rng::from_seed(seed);
                for i in (1..out.len()).rev() {
                    out.swap(i, rng.bounded(i as u64 + 1) as usize);
                }
            }
        }
        out.truncate(self.limit);
        out
    }

    fn accepts_more(&self, t: &Target, server: Option<Lookup<'_>>) -> bool {
        if let Some((lo, hi)) = self.x_rot {
            let v = t.rot[1] as f64;
            if lo.is_some_and(|l| v < l) || hi.is_some_and(|h| v > h) {
                return false;
            }
        }
        if let Some((lo, hi)) = self.y_rot {
            let mut v = (t.rot[0] as f64) % 360.0;
            if v < 0.0 {
                v += 360.0;
            }
            if v >= 180.0 {
                v -= 360.0;
            }
            if lo.is_some_and(|l| v < l) || hi.is_some_and(|h| v > h) {
                return false;
            }
        }
        for i in 0..3 {
            if let Some(d) = self.delta[i] {
                let base = self.origin[i].unwrap_or(t.pos[i]);
                let (lo, hi) = (base.min(base + d), base.max(base + d));
                if t.pos[i] < lo - 0.6 || t.pos[i] > hi + 1.0 {
                    return false;
                }
            }
        }
        let Some(server) = server else {
            return true;
        };
        if !self.tags.is_empty() {
            let tags = server.cmd.tags_of(&t.uuid);
            for (name, neg) in &self.tags {
                let has = if name.is_empty() {
                    !tags.is_empty()
                } else {
                    tags.contains(name)
                };
                if has == *neg {
                    return false;
                }
            }
        }
        if !self.teams.is_empty() || !self.scores.is_empty() {
            let holder = crate::util::holder_name(t);
            let sb = &server.cmd.scoreboard;
            for (name, neg) in &self.teams {
                let team = sb.team_of(&holder).map(|x| x.name.as_str());
                let ok = if name.is_empty() {
                    team.is_none()
                } else {
                    team == Some(name.as_str())
                };
                if ok == *neg {
                    return false;
                }
            }
            for (obj, r) in &self.scores {
                let Some(s) = sb.get(&holder, obj) else {
                    return false;
                };
                if !crate::cond::in_range(*r, s.value as i64) {
                    return false;
                }
            }
        }
        if !self.nbt.is_empty() {
            let have = (server.nbt)(t.id).map(magnetite_nbt::Tag::Compound);
            for (pat, neg) in &self.nbt {
                if crate::snbt::matches(pat, have.as_ref()) == *neg {
                    return false;
                }
            }
        }
        true
    }

    fn accepts(&self, t: &Target, _source: &Source) -> bool {
        self.names.iter().all(|(n, neg)| (t.name == *n) != *neg)
            && self.types.iter().all(|(k, neg)| {
                let hit = match k.strip_prefix("minecraft:#") {
                    Some(tag) => crate::cond::in_tag("entity_type", tag, &t.kind),
                    None => t.kind == *k,
                };
                hit != *neg
            })
            && self
                .modes
                .iter()
                .all(|(m, neg)| (t.game_mode == Some(*m)) != *neg)
    }
}

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

fn parse_range(v: &str) -> Option<(Option<f64>, Option<f64>)> {
    let num = |s: &str| {
        if s.is_empty() {
            Ok(None)
        } else {
            s.parse().map(Some)
        }
    };
    match v.split_once("..") {
        Some((a, b)) => Some((num(a).ok()?, num(b).ok()?)),
        None => {
            let x: f64 = v.parse().ok()?;
            Some((Some(x), Some(x)))
        }
    }
}

#[cfg(test)]
mod lookup_tests {
    use super::*;

    fn target(id: i32, kind: &str, x: f64) -> Target {
        Target {
            id,
            uuid: Uuid::from_u128(id as u128),
            name: kind.into(),
            kind: kind.into(),
            pos: [x, 64.0, 0.0],
            rot: [0.0; 2],
            game_mode: None,
        }
    }

    #[test]
    fn lookups_answer_tag_filters_without_a_server() {
        let all = [
            target(1, "minecraft:pig", 1.0),
            target(2, "minecraft:cow", 2.0),
        ];
        let mut cmd = crate::state::CommandState::default();
        cmd.set_tags(all[1].uuid, ["marked".to_owned()].into());
        let nbt = |_| None;
        let lookup = Lookup {
            cmd: &cmd,
            nbt: &nbt,
        };
        let src = Source::console();
        let sel = Selector::parse("@e[tag=marked]").unwrap();
        let hit = sel.resolve_in(&src, &all, 1, lookup);
        assert_eq!(hit.iter().map(|t| t.id).collect::<Vec<_>>(), [2]);
        assert!(!sel.world_limited());
        assert!(Selector::parse("@e[distance=..5]").unwrap().world_limited());
        assert!(Selector::parse("@e[x=1,dx=2]").unwrap().world_limited());
    }
}
