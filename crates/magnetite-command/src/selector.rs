use crate::advancement::Advancement;
use crate::args::GameMode;
use crate::dispatch::CommandError;
use crate::lang::tr;
use crate::reader::{ParseError, ReadResult, Reader};
use crate::server::{Scene, Server};
use crate::util::holder_name;
use magnetite_nbt::{Compound, Tag};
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
    /// Player entity id.
    pub player: Option<i32>,
    /// Display name.
    pub name: String,
    /// Player UUID.
    pub uuid: Option<Uuid>,
    /// Permission level from zero to four.
    pub level: u8,
    /// May use selectors below the level for them.
    pub selectors: bool,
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
            selectors: true,
            pos: [0.0; 3],
            rot: [0.0; 2],
        }
    }

    /// An entity at its own position with a permission level.
    pub fn acting(who: &Target, level: u8) -> Self {
        Self {
            player: Some(who.id),
            name: who.name.clone(),
            uuid: Some(who.uuid),
            level,
            selectors: false,
            pos: who.pos,
            rot: who.rot,
        }
    }

    /// True when the source may use entity selectors.
    pub fn may_select(&self) -> bool {
        self.level >= 2 || self.selectors
    }
}

type Bounds<T> = (Option<T>, Option<T>);

/// What the filters of a selector ask about entities.
pub trait Facts {
    /// Tags, teams and scores.
    fn cmd(&self) -> &crate::state::CommandState;
    /// Saved data of an entity.
    fn nbt(&self, id: i32) -> Option<Compound>;
    /// Lowest and highest corner of an entity.
    fn body(&self, t: &Target) -> [[f64; 3]; 2];
    /// Experience level of a player.
    fn level(&self, player: i32) -> i32;
    /// Whether a player finished an advancement or one criterion of it.
    fn earned(&self, player: i32, advancement: &Advancement, criterion: Option<&str>) -> bool;
    /// Whether a predicate holds for an entity.
    fn holds(&self, predicate: &str, t: &Target) -> Option<bool>;
}

struct Seen<'a>(&'a dyn Server);

/// A new seed for selectors that pick at random.
pub fn fresh_seed() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |d| d.as_nanos() as u64)
}

impl Facts for Seen<'_> {
    fn cmd(&self) -> &crate::state::CommandState {
        self.0.cmd()
    }

    fn nbt(&self, id: i32) -> Option<Compound> {
        self.0.entity_nbt(id)
    }

    fn body(&self, t: &Target) -> [[f64; 3]; 2] {
        self.0.body(t)
    }

    fn level(&self, player: i32) -> i32 {
        self.0.xp_level(player)
    }

    fn earned(&self, player: i32, advancement: &Advancement, criterion: Option<&str>) -> bool {
        self.0.adv_earned(player, advancement, criterion)
    }

    fn holds(&self, predicate: &str, t: &Target) -> Option<bool> {
        let condition = crate::cond::predicate(self.cmd(), predicate)?;
        let scene = Scene {
            this: Some(t.id),
            pos: t.pos,
            ..Default::default()
        };
        Some(self.0.test_condition(&condition, &scene))
    }
}

/// What a selector checks before it looks closer at an entity.
#[derive(Debug, Clone, Copy)]
pub struct Brief<'a> {
    /// Network entity id.
    pub id: i32,
    /// Entity UUID.
    pub uuid: Uuid,
    /// Namespaced entity type id.
    pub kind: &'a str,
    /// Feet position.
    pub pos: [f64; 3],
    /// Whether the entity is alive.
    pub alive: bool,
    /// Dimension id.
    pub dim: &'a str,
}

/// The order of the found entities.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Sort {
    /// As the world gives them.
    Arbitrary,
    /// The closest first.
    Nearest,
    /// The furthest first.
    Furthest,
    /// Shuffled.
    Random,
}

/// Sort orders by their option value.
pub const SORTS: [(&str, Sort); 4] = [
    ("nearest", Sort::Nearest),
    ("furthest", Sort::Furthest),
    ("random", Sort::Random),
    ("arbitrary", Sort::Arbitrary),
];

#[derive(Debug, Clone, PartialEq)]
enum Earned {
    All(bool),
    Criteria(Vec<(String, bool)>),
}

// The flag of a filter tells whether it is turned around.
#[derive(Debug, Clone, PartialEq)]
enum Filter {
    Name(String, bool),
    Level(Bounds<i32>),
    Pitch(f32, f32),
    Yaw(f32, f32),
    Mode(GameMode, bool),
    Team(String, bool),
    Kind(String, bool),
    KindTag(String, bool),
    Tag(String, bool),
    Nbt(Tag, bool),
    Scores(Vec<(String, Bounds<i32>)>),
    Advancements(Vec<(String, Earned)>),
    Predicate(String, bool),
}

/// A parsed entity argument.
#[derive(Debug, Clone, PartialEq)]
pub struct Selector {
    name: Option<String>,
    uuid: Option<Uuid>,
    entities: bool,
    current: bool,
    living: bool,
    limit: usize,
    sort: Sort,
    world_limited: bool,
    distance: Option<Bounds<f64>>,
    origin: [Option<f64>; 3],
    area: Option<[[f64; 3]; 2]>,
    filters: Vec<Filter>,
}

/// Option keys of entity selectors.
pub const OPTIONS: &[&str] = &[
    "name",
    "distance",
    "level",
    "x",
    "y",
    "z",
    "dx",
    "dy",
    "dz",
    "x_rotation",
    "y_rotation",
    "limit",
    "sort",
    "gamemode",
    "team",
    "type",
    "tag",
    "nbt",
    "scores",
    "advancements",
    "predicate",
];

/// Where the selector parser stopped.
#[derive(Debug, Clone, PartialEq)]
pub enum SelState {
    /// Nothing typed yet, names and selectors.
    NameOrSelector,
    /// Typing a name from this offset.
    Name(usize),
    /// Just after the at sign.
    Selector,
    /// The open bracket after a selector type.
    OpenOptions,
    /// Before a key.
    Key,
    /// After a value, a comma or the close bracket.
    NextOrClose,
    /// Inside the value of an option.
    Value(&'static str),
    /// Done.
    Nothing,
}

/// How often an option that can be turned around was given.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Given {
    /// Not at all.
    #[default]
    Never,
    /// Once with the one value that fits.
    Single,
    /// Only with values that rule something out and tags.
    Several,
}

impl Given {
    /// Whether a value fits after the ones before it.
    pub fn fits(self, inverted: bool) -> bool {
        self == Self::Never || inverted && self == Self::Several
    }

    fn mark(&mut self, inverted: bool) {
        *self = if inverted {
            Self::Several
        } else {
            Self::Single
        };
    }
}

/// The state of the selector parser for suggestions.
#[derive(Debug, Clone)]
pub struct Trace {
    /// Where it stopped.
    pub state: SelState,
    /// What was said about game modes.
    pub modes: Given,
    /// What was said about entity types.
    pub kinds: Given,
    /// Entity type tags already named.
    pub tags: Vec<String>,
    names: Given,
    teams: Given,
    once: Vec<&'static str>,
    current: bool,
}

impl Trace {
    fn new() -> Self {
        Self {
            state: SelState::NameOrSelector,
            modes: Given::Never,
            kinds: Given::Never,
            tags: Vec::new(),
            names: Given::Never,
            teams: Given::Never,
            once: Vec::new(),
            current: false,
        }
    }

    /// Whether an option may come next.
    pub fn usable(&self, key: &str) -> bool {
        match key {
            "name" => self.names != Given::Single,
            "gamemode" => self.modes != Given::Single,
            "team" => self.teams != Given::Single,
            "type" => self.kinds != Given::Single,
            "limit" | "sort" if self.current => false,
            _ => !self.once.contains(&key),
        }
    }
}

struct Parser<'r, 'a> {
    r: &'r mut Reader<'a>,
    trace: Trace,
    delta: [Option<f64>; 3],
    out: Selector,
}

/// Reads a name, a UUID or an at sign selector.
pub fn read(r: &mut Reader, allow: bool) -> ReadResult<Selector> {
    let mut p = Parser::new(r);
    p.run(allow)?;
    Ok(p.out)
}

/// Runs the parser from an offset and tells where it stopped.
pub fn trace(input: &str, pos: usize, allow: bool) -> (usize, Trace) {
    let mut r = Reader::new(input, pos);
    let mut p = Parser::new(&mut r);
    // The place of an error is what suggestions need.
    let _ = p.run(allow);
    let trace = p.trace;
    (r.pos, trace)
}

impl<'r, 'a> Parser<'r, 'a> {
    fn new(r: &'r mut Reader<'a>) -> Self {
        Self {
            r,
            trace: Trace::new(),
            delta: [None; 3],
            out: Selector {
                name: None,
                uuid: None,
                entities: false,
                current: false,
                living: false,
                limit: 1,
                sort: Sort::Arbitrary,
                world_limited: false,
                distance: None,
                origin: [None; 3],
                area: None,
                filters: Vec::new(),
            },
        }
    }

    fn run(&mut self, allow: bool) -> ReadResult<()> {
        if self.r.peek() != Some('@') {
            return self.name_or_uuid();
        }
        if !allow {
            return Err(self.r.error("argument.entity.selector.not_allowed"));
        }
        self.r.skip();
        self.trace.state = SelState::Selector;
        let Some(kind) = self.r.peek() else {
            return Err(self.r.error("argument.entity.selector.missing"));
        };
        let out = &mut self.out;
        match kind {
            'a' => out.limit = usize::MAX,
            'e' => (out.limit, out.entities, out.living) = (usize::MAX, true, true),
            'n' => (out.sort, out.entities, out.living) = (Sort::Nearest, true, true),
            'p' => out.sort = Sort::Nearest,
            'r' => out.sort = Sort::Random,
            's' => (out.current, out.entities) = (true, true),
            _ => {
                let shown = format!("@{kind}");
                return Err(self.r.error_with("argument.entity.selector.unknown", shown));
            }
        }
        self.trace.current = kind == 's';
        self.r.skip();
        self.trace.state = SelState::OpenOptions;
        if self.r.eat('[') {
            self.options()?;
        }
        self.finish();
        Ok(())
    }

    fn name_or_uuid(&mut self) -> ReadResult<()> {
        let start = self.r.pos;
        if self.r.can_read() {
            self.trace.state = SelState::Name(start);
        }
        let name = self.r.string()?;
        if let Some(id) = crate::args::uuid(&name) {
            self.out.uuid = Some(id);
            self.out.entities = true;
            return Ok(());
        }
        if name.is_empty() || name.encode_utf16().count() > 16 {
            self.r.pos = start;
            return Err(self.r.error("argument.entity.invalid"));
        }
        self.out.name = Some(name);
        Ok(())
    }

    fn options(&mut self) -> ReadResult<()> {
        self.trace.state = SelState::Key;
        self.r.skip_ws();
        while self.r.can_read() && self.r.peek() != Some(']') {
            self.r.skip_ws();
            let start = self.r.pos;
            let key = self.r.string()?;
            let Some(&known) = OPTIONS.iter().find(|k| **k == key) else {
                let wrong = "argument.entity.options.unknown";
                return Err(self.r.error_at(start, wrong, key));
            };
            if !self.trace.usable(known) {
                return Err(self.misplaced(start, known));
            }
            self.r.skip_ws();
            if !self.r.eat('=') {
                let wrong = "argument.entity.options.valueless";
                return Err(self.r.error_at(start, wrong, key));
            }
            self.r.skip_ws();
            self.trace.state = SelState::Value(known);
            self.value(known)?;
            self.r.skip_ws();
            self.trace.state = SelState::NextOrClose;
            if !self.r.eat(',') {
                break;
            }
            self.trace.state = SelState::Key;
        }
        if !self.r.eat(']') {
            return Err(self.r.error("argument.entity.options.unterminated"));
        }
        self.trace.state = SelState::Nothing;
        Ok(())
    }

    fn misplaced(&mut self, start: usize, key: &str) -> ParseError {
        let wrong = "argument.entity.options.inapplicable";
        self.r.error_at(start, wrong, key)
    }

    fn inverted(&mut self) -> bool {
        self.r.skip_ws();
        let found = self.r.eat('!');
        if found {
            self.r.skip_ws();
        }
        found
    }

    fn value(&mut self, key: &'static str) -> ReadResult<()> {
        let start = self.r.pos;
        let axis = |at: usize| (key.as_bytes()[at] - b'x') as usize;
        match key {
            "name" => {
                let not = self.inverted();
                let name = self.r.string()?;
                if !self.trace.names.fits(not) {
                    return Err(self.misplaced(start, key));
                }
                self.trace.names.mark(not);
                self.out.filters.push(Filter::Name(name, not));
            }
            "team" => {
                let not = self.inverted();
                let team = self.r.unquoted().to_owned();
                if !self.trace.teams.fits(not) {
                    return Err(self.misplaced(start, key));
                }
                self.trace.teams.mark(not);
                self.out.filters.push(Filter::Team(team, not));
            }
            "gamemode" => {
                let not = self.inverted();
                if !self.trace.modes.fits(not) {
                    return Err(self.misplaced(start, key));
                }
                let name = self.r.unquoted();
                let Some(mode) = GameMode::parse(name) else {
                    let wrong = "argument.entity.options.mode.invalid";
                    return Err(self.r.error_at(start, wrong, name));
                };
                self.out.entities = false;
                self.out.filters.push(Filter::Mode(mode, not));
                self.trace.modes.mark(not);
            }
            "type" => self.kind(start)?,
            "tag" => {
                let not = self.inverted();
                let tag = self.r.unquoted().to_owned();
                self.out.filters.push(Filter::Tag(tag, not));
            }
            "nbt" => {
                let not = self.inverted();
                let data = crate::snbt::read_compound(self.r)?;
                self.out.filters.push(Filter::Nbt(Tag::Compound(data), not));
            }
            "predicate" => {
                let not = self.inverted();
                let id = self.r.identifier()?;
                self.out.filters.push(Filter::Predicate(id, not));
            }
            "scores" => {
                let wanted =
                    self.map(|r| Ok(r.unquoted().to_owned()), |r| r.ordered_range("int"))?;
                if !wanted.is_empty() {
                    self.out.filters.push(Filter::Scores(wanted));
                }
            }
            "advancements" => {
                let wanted = self.map(Reader::identifier, |r| {
                    if r.peek() != Some('{') {
                        return r.bool().map(Earned::All);
                    }
                    let each = read_map(r, |r| Ok(r.unquoted().to_owned()), Reader::bool)?;
                    Ok(Earned::Criteria(each))
                })?;
                if !wanted.is_empty() {
                    self.out.entities = false;
                    self.out.filters.push(Filter::Advancements(wanted));
                }
            }
            "distance" => {
                let range = self.r.ordered_range::<f64>("double")?;
                if range.0.is_some_and(|v| v < 0.0) || range.1.is_some_and(|v| v < 0.0) {
                    self.r.pos = start;
                    return Err(self.r.error("argument.entity.options.distance.negative"));
                }
                self.out.distance = Some(range);
                self.out.world_limited = true;
            }
            "level" => {
                let range = self.r.ordered_range::<i32>("int")?;
                if range.0.is_some_and(|v| v < 0) || range.1.is_some_and(|v| v < 0) {
                    self.r.pos = start;
                    return Err(self.r.error("argument.entity.options.level.negative"));
                }
                self.out.entities = false;
                self.out.filters.push(Filter::Level(range));
            }
            "x" | "y" | "z" => {
                self.out.world_limited = true;
                self.out.origin[axis(0)] = Some(self.r.number("double")?);
            }
            "dx" | "dy" | "dz" => {
                self.out.world_limited = true;
                self.delta[axis(1)] = Some(self.r.number("double")?);
            }
            "x_rotation" | "y_rotation" => {
                let (lo, hi) = self.r.range::<f32>("float")?;
                let (lo, hi) = (wrap(lo.unwrap_or(0.0)), wrap(hi.unwrap_or(359.0)));
                self.out.filters.push(if key == "x_rotation" {
                    Filter::Pitch(lo, hi)
                } else {
                    Filter::Yaw(lo, hi)
                });
            }
            "limit" => {
                let n: i32 = self.r.number("int")?;
                if n < 1 {
                    self.r.pos = start;
                    return Err(self.r.error("argument.entity.options.limit.toosmall"));
                }
                self.out.limit = n as usize;
            }
            _ => {
                let name = self.r.unquoted();
                let Some((_, sort)) = SORTS.iter().find(|(n, _)| *n == name) else {
                    let wrong = "argument.entity.options.sort.irreversible";
                    return Err(self.r.error_at(start, wrong, name));
                };
                self.out.sort = *sort;
            }
        }
        if !matches!(
            key,
            "name" | "team" | "gamemode" | "type" | "tag" | "nbt" | "predicate"
        ) {
            self.trace.once.push(key);
        }
        Ok(())
    }

    fn kind(&mut self, start: usize) -> ReadResult<()> {
        let not = self.inverted();
        self.r.skip_ws();
        if self.r.eat('#') {
            self.r.skip_ws();
            let tag = self.r.identifier()?;
            if self.trace.tags.contains(&tag) {
                return Err(self.misplaced(start, "type"));
            }
            self.trace.kinds = Given::Several;
            self.trace.tags.push(tag.clone());
            self.out.filters.push(Filter::KindTag(tag, not));
            return Ok(());
        }
        if !self.trace.kinds.fits(not) {
            return Err(self.misplaced(start, "type"));
        }
        let id = self.r.identifier()?;
        if magnetite_data::registries::ENTITY_TYPE.id(&id).is_none() {
            let wrong = "argument.entity.options.type.invalid";
            return Err(self.r.error_at(start, wrong, id));
        }
        if !not && id == "minecraft:player" {
            self.out.entities = false;
        }
        self.trace.kinds.mark(not);
        self.out.filters.push(Filter::Kind(id, not));
        Ok(())
    }

    fn map<K: PartialEq, V>(
        &mut self,
        key: impl Fn(&mut Reader<'a>) -> ReadResult<K>,
        value: impl Fn(&mut Reader<'a>) -> ReadResult<V>,
    ) -> ReadResult<Vec<(K, V)>> {
        read_map(self.r, key, value)
    }

    // The box around the origin that the entity has to touch.
    fn finish(&mut self) {
        let d = self.delta;
        self.out.area = if d.iter().any(Option::is_some) {
            let d = d.map(|v| v.unwrap_or(0.0));
            Some([d.map(|v| v.min(0.0)), d.map(|v| v.max(0.0) + 1.0)])
        } else {
            let far = self.out.distance.and_then(|(_, hi)| hi);
            far.map(|far| [[-far; 3], [far + 1.0; 3]])
        };
    }
}

// Reads values by key between braces where the last value of a key counts.
fn read_map<'a, K: PartialEq, V>(
    r: &mut Reader<'a>,
    key: impl Fn(&mut Reader<'a>) -> ReadResult<K>,
    value: impl Fn(&mut Reader<'a>) -> ReadResult<V>,
) -> ReadResult<Vec<(K, V)>> {
    let mut out: Vec<(K, V)> = Vec::new();
    r.expect('{')?;
    r.skip_ws();
    while r.can_read() && r.peek() != Some('}') {
        r.skip_ws();
        let k = key(r)?;
        r.skip_ws();
        r.expect('=')?;
        r.skip_ws();
        let v = value(r)?;
        out.retain(|(old, _)| *old != k);
        out.push((k, v));
        r.skip_ws();
        r.eat(',');
    }
    r.expect('}')?;
    Ok(out)
}

impl Selector {
    /// Parses a name, UUID or at sign selector.
    pub fn parse(t: &str) -> ReadResult<Selector> {
        let mut r = Reader::new(t, 0);
        let found = read(&mut r, true)?;
        if r.can_read() {
            return Err(r.error("command.expected.separator"));
        }
        Ok(found)
    }

    /// Whether this can match more than one entity.
    pub fn multiple(&self) -> bool {
        self.limit > 1
    }

    /// Whether this only matches players.
    pub fn players_only(&self) -> bool {
        !self.entities
    }

    /// Whether this is the self selector.
    pub fn is_self(&self) -> bool {
        self.current
    }

    /// Whether a position filter limits this to the world of the source.
    pub fn world_limited(&self) -> bool {
        self.world_limited
    }

    /// Finds the matching entities for a source in a world.
    pub fn find(
        &self,
        server: &dyn Server,
        source: &Source,
        dim: &str,
    ) -> Result<Vec<Target>, CommandError> {
        self.allowed(source)?;
        let all = server.look(!self.entities, &|b| self.may_match(b, source, dim));
        Ok(self.resolve(source, &all, fresh_seed(), &Seen(server)))
    }

    /// Fails when the source may not use this selector.
    pub fn allowed(&self, source: &Source) -> Result<(), CommandError> {
        let by_name = self.name.is_some() || self.uuid.is_some();
        if !source.may_select() && !by_name {
            return Err(tr("argument.entity.selector.not_allowed", vec![]).into());
        }
        Ok(())
    }

    fn center(&self, source: &Source) -> [f64; 3] {
        std::array::from_fn(|i| self.origin[i].unwrap_or(source.pos[i]))
    }

    fn in_reach(&self, pos: [f64; 3], center: [f64; 3]) -> bool {
        self.distance.is_none_or(|(lo, hi)| {
            let d = dist_sq(pos, center);
            lo.is_none_or(|v| d >= v * v) && hi.is_none_or(|v| d <= v * v)
        })
    }

    /// Whether a closer look at an entity can be worth it.
    pub fn may_match(&self, b: &Brief, source: &Source, dim: &str) -> bool {
        if self.name.is_some() {
            return b.kind == "minecraft:player";
        }
        if let Some(id) = self.uuid {
            return b.uuid == id;
        }
        if self.current && Some(b.id) != source.player {
            return false;
        }
        if self.living && !b.alive || self.world_limited && !self.current && b.dim != dim {
            return false;
        }
        let kinds = self.filters.iter().all(|f| match f {
            Filter::Kind(kind, not) => (b.kind == kind) != *not,
            Filter::KindTag(tag, not) => crate::cond::in_tag("entity_type", tag, b.kind) != *not,
            _ => true,
        });
        kinds && self.in_reach(b.pos, self.center(source))
    }

    /// Finds the matching entities among the ones worth a closer look.
    pub fn resolve(
        &self,
        source: &Source,
        all: &[Target],
        seed: u64,
        facts: &dyn Facts,
    ) -> Vec<Target> {
        if let Some(name) = &self.name {
            let hit = |t: &&Target| t.is_player() && t.name.eq_ignore_ascii_case(name);
            return all.iter().find(hit).cloned().into_iter().collect();
        }
        if let Some(id) = self.uuid {
            let hit = all.iter().find(|t| t.uuid == id);
            return hit.cloned().into_iter().collect();
        }
        let center = self.center(source);
        let mut out: Vec<Target> = all
            .iter()
            .filter(|t| !self.current || Some(t.id) == source.player)
            .filter(|t| self.entities || t.is_player())
            .filter(|t| self.in_reach(t.pos, center) && self.in_area(t, center, facts))
            .filter(|t| self.filters.iter().all(|f| f.passes(t, facts)))
            .cloned()
            .collect();
        let near = |t: &Target| dist_sq(t.pos, center);
        match self.sort {
            Sort::Arbitrary => {}
            Sort::Nearest => out.sort_by(|a, b| near(a).total_cmp(&near(b))),
            Sort::Furthest => out.sort_by(|a, b| near(b).total_cmp(&near(a))),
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

    fn in_area(&self, t: &Target, center: [f64; 3], facts: &dyn Facts) -> bool {
        self.area.is_none_or(|[lo, hi]| {
            let [low, high] = facts.body(t);
            (0..3).all(|i| center[i] + lo[i] < high[i] && center[i] + hi[i] > low[i])
        })
    }
}

impl Filter {
    fn passes(&self, t: &Target, facts: &dyn Facts) -> bool {
        match self {
            Self::Name(name, not) => (t.name == *name) != *not,
            Self::Level((lo, hi)) => {
                let level = facts.level(t.id);
                t.is_player() && lo.is_none_or(|v| level >= v) && hi.is_none_or(|v| level <= v)
            }
            Self::Pitch(lo, hi) => turned(t.rot[1], *lo, *hi),
            Self::Yaw(lo, hi) => turned(t.rot[0], *lo, *hi),
            Self::Mode(mode, not) => t.game_mode.is_some_and(|m| (m == *mode) != *not),
            Self::Team(team, not) => {
                let board = &facts.cmd().scoreboard;
                let own = board.team_of(&holder_name(t));
                (own.map_or("", |x| x.name.as_str()) == team) != *not
            }
            Self::Kind(kind, not) => (t.kind == *kind) != *not,
            Self::KindTag(tag, not) => crate::cond::in_tag("entity_type", tag, &t.kind) != *not,
            Self::Tag(tag, not) => {
                let own = facts.cmd().tags_of(&t.uuid);
                let has = if tag.is_empty() {
                    own.is_empty()
                } else {
                    own.contains(tag)
                };
                has != *not
            }
            Self::Nbt(wanted, not) => {
                let have = facts.nbt(t.id).map(Tag::Compound);
                crate::snbt::matches(wanted, have.as_ref()) != *not
            }
            Self::Scores(wanted) => {
                let holder = holder_name(t);
                let board = &facts.cmd().scoreboard;
                wanted.iter().all(|(objective, (lo, hi))| {
                    board.get(&holder, objective).is_some_and(|s| {
                        lo.is_none_or(|v| s.value >= v) && hi.is_none_or(|v| s.value <= v)
                    })
                })
            }
            Self::Advancements(wanted) => {
                let known = crate::advancement::registry();
                let met = |(id, earned): &(String, Earned)| {
                    known
                        .map
                        .get(id)
                        .is_some_and(|a| earned.fits(t.id, a, facts))
                };
                t.is_player() && wanted.iter().all(met)
            }
            Self::Predicate(id, not) => facts.holds(id, t).is_some_and(|v| v != *not),
        }
    }
}

impl Earned {
    fn fits(&self, player: i32, a: &Advancement, facts: &dyn Facts) -> bool {
        match self {
            Self::All(done) => facts.earned(player, a, None) == *done,
            Self::Criteria(each) => each.iter().all(|(name, done)| {
                a.criteria.iter().any(|c| c.name == *name)
                    && facts.earned(player, a, Some(name)) == *done
            }),
        }
    }
}

fn wrap(v: f32) -> f32 {
    let mut d = v % 360.0;
    if d >= 180.0 {
        d -= 360.0;
    }
    if d < -180.0 {
        d += 360.0;
    }
    d
}

// Whether an angle is between two others on the circle.
fn turned(angle: f32, lo: f32, hi: f32) -> bool {
    let v = wrap(angle);
    if lo > hi {
        v >= lo || v <= hi
    } else {
        v >= lo && v <= hi
    }
}

fn dist_sq(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum()
}

#[cfg(test)]
#[path = "selector_tests.rs"]
mod tests;
