use crate::dispatch::Suggestions;
use crate::selector::Source;
use crate::server::Server;
use crate::tree::Tree;
use magnetite_protocol::types::command::{
    ArgumentParser, CommandNodeKind, ContextKind, CustomSuggestion, PlainParser, StringKind,
};

/// One suggestion with its byte range in the line.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Suggestion {
    /// Start byte offset.
    pub start: usize,
    /// End byte offset.
    pub end: usize,
    /// Text that replaces the range.
    pub text: String,
    /// Tooltip as JSON text.
    pub tooltip: Option<String>,
}

/// Suggestions merged to one shared range, sorted like Brigadier.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    /// Start byte offset.
    pub start: usize,
    /// End byte offset.
    pub end: usize,
    /// Candidates.
    pub list: Vec<Suggestion>,
}

/// Collects suggestions from one start offset, like the Brigadier SuggestionsBuilder.
pub struct Builder<'a> {
    /// Whole input up to the cursor.
    pub input: &'a str,
    /// Where replaced text starts.
    pub start: usize,
    /// Suggestions so far.
    pub out: Vec<Suggestion>,
}

impl<'a> Builder<'a> {
    /// Builder at a byte offset.
    pub fn new(input: &'a str, start: usize) -> Self {
        Self {
            input,
            start,
            out: Vec::new(),
        }
    }

    /// Text after the start.
    pub fn remaining(&self) -> &'a str {
        &self.input[self.start.min(self.input.len())..]
    }

    /// Text after the start in lower case.
    pub fn lower(&self) -> String {
        self.remaining().to_lowercase()
    }

    /// Adds a suggestion unless it equals what is typed.
    pub fn suggest(&mut self, text: &str) {
        self.tip(text, None);
    }

    /// Adds a suggestion with a tooltip unless it equals what is typed.
    pub fn tip(&mut self, text: &str, tooltip: Option<String>) {
        if text == self.remaining() {
            return;
        }
        self.out.push(Suggestion {
            start: self.start,
            end: self.input.len(),
            text: text.to_owned(),
            tooltip,
        });
    }

    /// A new empty builder on the same input at another start.
    pub fn offset(&self, start: usize) -> Builder<'a> {
        Builder::new(self.input, start)
    }

    /// Takes the suggestions of another builder.
    pub fn add(&mut self, other: Builder<'_>) {
        self.out.extend(other.out);
    }
}

/// Tooltip JSON of a translatable message.
pub fn tr_tip(key: &str) -> Option<String> {
    Some(crate::lang::tr(key, vec![]).to_json().to_string())
}

/// Vanilla matchesSubStr, matching at the start or after a dot, underscore or slash.
pub fn matches_sub_str(pattern: &str, input: &str) -> bool {
    let mut index = 0;
    loop {
        if input[index..].starts_with(pattern) {
            return true;
        }
        match input[index..].find(['.', '_', '/']) {
            Some(i) => index += i + 1,
            None => return false,
        }
    }
}

/// Vanilla suggest, keeping values that match the typed text in lower case.
pub fn suggest<S: AsRef<str>>(values: impl IntoIterator<Item = S>, b: &mut Builder) {
    let lower = b.lower();
    for v in values {
        let v = v.as_ref();
        if matches_sub_str(&lower, &v.to_lowercase()) {
            b.suggest(v);
        }
    }
}

/// Full id with the default namespace.
pub fn full_id_of(id: &str) -> String {
    full_id(id).into_owned()
}

// Full id with the default namespace.
fn full_id(id: &str) -> std::borrow::Cow<'_, str> {
    if id.contains(':') {
        id.into()
    } else {
        format!("minecraft:{id}").into()
    }
}

/// Vanilla filterResources over full ids.
pub fn filter_resources<'v>(
    ids: impl IntoIterator<Item = &'v str>,
    contents: &str,
    mut f: impl FnMut(&'v str),
) {
    let has_ns = contents.contains(':');
    for id in ids {
        let full = full_id(id);
        if has_ns {
            if matches_sub_str(contents, &full) {
                f(id);
            }
        } else {
            let (ns, path) = full.split_once(':').unwrap_or(("minecraft", &full));
            if matches_sub_str(contents, ns) || matches_sub_str(contents, path) {
                f(id);
            }
        }
    }
}

/// Vanilla suggestResource, suggesting full ids.
pub fn suggest_resource<S: AsRef<str>>(ids: &[S], b: &mut Builder) {
    let contents = b.lower();
    let mut hits = Vec::new();
    filter_resources(ids.iter().map(|s| s.as_ref()), &contents, |id| {
        hits.push(full_id(id).into_owned())
    });
    for h in hits {
        b.suggest(&h);
    }
}

/// Vanilla suggestResource with a prefix such as the hash sign of tags.
pub fn suggest_resource_prefixed<S: AsRef<str>>(ids: &[S], b: &mut Builder, prefix: &str) {
    let contents = b.lower();
    let mut hits = Vec::new();
    if contents.is_empty() {
        hits.extend(ids.iter().map(|s| full_id(s.as_ref()).into_owned()));
    } else {
        let common = contents
            .chars()
            .zip(prefix.chars())
            .take_while(|(a, b)| a == b)
            .map(|(a, _)| a.len_utf8())
            .sum::<usize>();
        if common == 0 {
            return;
        }
        filter_resources(ids.iter().map(|s| s.as_ref()), &contents[common..], |id| {
            hits.push(full_id(id).into_owned())
        });
    }
    for h in hits {
        b.suggest(&format!("{prefix}{h}"));
    }
}

// Java String compareToIgnoreCase.
fn cmp_ignore_case(a: &str, b: &str) -> std::cmp::Ordering {
    let fold = |c: char| {
        let u = c.to_uppercase().next().unwrap_or(c);
        u.to_lowercase().next().unwrap_or(u)
    };
    let mut x = a.chars();
    let mut y = b.chars();
    loop {
        match (x.next(), y.next()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (Some(c), Some(d)) if c != d => {
                let (c, d) = (fold(c), fold(d));
                if c != d {
                    return c.cmp(&d);
                }
            }
            _ => {}
        }
    }
}

/// Brigadier Suggestions.create, every suggestion widened to the shared range, deduplicated and sorted.
pub fn merge(input: &str, all: Vec<Suggestion>) -> Found {
    if all.is_empty() {
        return Found::default();
    }
    let start = all.iter().map(|s| s.start).min().unwrap_or(0);
    let end = all.iter().map(|s| s.end).max().unwrap_or(0);
    let mut seen = std::collections::HashSet::new();
    let mut list = Vec::new();
    for s in all {
        let s = if s.start == start && s.end == end {
            s
        } else {
            let mut text = String::new();
            text.push_str(&input[start..s.start]);
            text.push_str(&s.text);
            text.push_str(&input[s.end.min(end)..end]);
            Suggestion {
                start,
                end,
                text,
                tooltip: s.tooltip,
            }
        };
        if seen.insert(s.clone()) {
            list.push(s);
        }
    }
    list.sort_by(|a, b| cmp_ignore_case(&a.text, &b.text));
    Found { start, end, list }
}

/// The packet form of merged suggestions, offsets in UTF-16 units, at most a thousand like vanilla.
pub fn to_packet(line: &str, found: &Found) -> Suggestions {
    let units = |b: usize| line[..b.min(line.len())].encode_utf16().count();
    let start = units(found.start);
    let list: Vec<&Suggestion> = found.list.iter().take(1000).collect();
    Suggestions {
        start,
        length: units(found.end) - start,
        list: list.iter().map(|s| s.text.clone()).collect(),
        tooltips: list.iter().map(|s| s.tooltip.clone()).collect(),
    }
}

/// Byte offset of a UTF-16 offset in a string, clamped to its end.
pub fn byte_of_units(s: &str, units: usize) -> usize {
    let mut n = 0;
    for (i, c) in s.char_indices() {
        if n >= units {
            return i;
        }
        n += c.len_utf16();
    }
    s.len()
}

// One parsed node and its byte range.
#[derive(Debug, Clone)]
struct Step {
    node: usize,
    start: usize,
    end: usize,
}

// A Brigadier context builder. A redirect starts a child context at its target.
#[derive(Debug, Clone)]
struct Ctx {
    root: usize,
    start: usize,
    end: usize,
    nodes: Vec<Step>,
    child: Option<Box<Ctx>>,
    label: Option<usize>,
}

impl Ctx {
    fn new(root: usize, start: usize, label: Option<usize>) -> Self {
        Self {
            root,
            start,
            end: start,
            nodes: Vec::new(),
            child: None,
            label,
        }
    }

    fn push(&mut self, tree: &Tree, node: usize, start: usize, end: usize) {
        if self.root == tree.root && self.nodes.is_empty() {
            self.label = Some(start);
        }
        self.nodes.push(Step { node, start, end });
        self.start = self.start.min(start);
        self.end = self.end.max(end);
    }
}

struct Parse {
    ctx: Ctx,
    pos: usize,
    errors: bool,
}

/// What argument parsers and providers read.
pub struct Env<'a> {
    /// The game, read while parsing.
    pub server: &'a dyn Server,
    pub tree: &'a Tree,
    /// Whole input with its slash.
    pub input: &'a str,
    /// Whether the source may use selectors.
    pub selectors: bool,
}

fn relevant(tree: &Tree, node: usize, input: &str, pos: usize) -> Vec<usize> {
    let kids = &tree.nodes[node].children;
    let is_lit = |c: usize| matches!(tree.nodes[c].kind, CommandNodeKind::Literal(_));
    if kids.iter().any(|&c| is_lit(c as usize)) {
        let end = input[pos..].find(' ').map_or(input.len(), |i| pos + i);
        let text = &input[pos..end];
        if let Some(&c) = kids.iter().find(
            |&&c| matches!(&tree.nodes[c as usize].kind, CommandNodeKind::Literal(l) if l == text),
        ) {
            return vec![c as usize];
        }
    }
    kids.iter()
        .map(|&c| c as usize)
        .filter(|&c| matches!(tree.nodes[c].kind, CommandNodeKind::Argument { .. }))
        .collect()
}

fn parse_node(env: &Env, node: usize, pos: usize) -> Option<usize> {
    match &env.tree.nodes[node].kind {
        CommandNodeKind::Root => None,
        CommandNodeKind::Literal(l) => {
            let rest = &env.input[pos..];
            (rest.starts_with(l.as_str())
                && matches!(rest.as_bytes().get(l.len()), None | Some(b' ')))
            .then(|| pos + l.len())
        }
        CommandNodeKind::Argument { parser, .. } => arg_end(env, parser, pos),
    }
}

fn parse_nodes(env: &Env, node: usize, pos: usize, ctx: &Ctx) -> Parse {
    let input = env.input;
    let mut potentials: Vec<Parse> = Vec::new();
    let mut errors = false;
    for child in relevant(env.tree, node, input, pos) {
        let Some(end) = parse_node(env, child, pos) else {
            errors = true;
            continue;
        };
        if end < input.len() && !input[end..].starts_with(' ') {
            errors = true;
            continue;
        }
        let mut c = ctx.clone();
        c.push(env.tree, child, pos, end);
        let redirect = env.tree.nodes[child].redirect.map(|r| r as usize);
        let need = if redirect.is_some() { 1 } else { 2 };
        if input[end..].chars().take(need).count() >= need {
            let next = end + 1;
            if let Some(r) = redirect {
                let inner = Ctx::new(r, next, c.label);
                let p = parse_nodes(env, r, next, &inner);
                c.child = Some(Box::new(p.ctx));
                return Parse {
                    ctx: c,
                    pos: p.pos,
                    errors: p.errors,
                };
            }
            potentials.push(parse_nodes(env, child, next, &c));
        } else {
            potentials.push(Parse {
                ctx: c,
                pos: end,
                errors: false,
            });
        }
    }
    if potentials.is_empty() {
        return Parse {
            ctx: ctx.clone(),
            pos,
            errors,
        };
    }
    potentials.sort_by_key(|p| (p.pos < input.len(), p.errors));
    potentials.swap_remove(0)
}

// Brigadier findSuggestionContext, the context and node whose children complete the cursor.
fn find(ctx: &Ctx, cursor: usize) -> (&Ctx, usize, usize) {
    if ctx.end < cursor {
        if let Some(child) = &ctx.child {
            return find(child, cursor);
        }
        if let Some(last) = ctx.nodes.last() {
            return (ctx, last.node, last.end + 1);
        }
        return (ctx, ctx.root, ctx.start);
    }
    let mut prev = ctx.root;
    for n in &ctx.nodes {
        if n.start <= cursor && cursor <= n.end {
            return (ctx, prev, n.start);
        }
        prev = n.node;
    }
    (ctx, prev, ctx.start)
}

// Brigadier StringReader reads over the input.
struct Sr<'a> {
    s: &'a str,
    pos: usize,
}

impl<'a> Sr<'a> {
    fn can_read(&self) -> bool {
        self.pos < self.s.len()
    }

    fn peek(&self) -> Option<char> {
        self.s[self.pos..].chars().next()
    }

    fn skip(&mut self) {
        if let Some(c) = self.peek() {
            self.pos += c.len_utf8();
        }
    }

    fn eat(&mut self, c: char) -> bool {
        if self.peek() == Some(c) {
            self.skip();
            return true;
        }
        false
    }

    fn read_while(&mut self, f: impl Fn(char) -> bool) -> &'a str {
        let start = self.pos;
        while let Some(c) = self.peek() {
            if !f(c) {
                break;
            }
            self.skip();
        }
        &self.s[start..self.pos]
    }

    fn number(&mut self) -> &'a str {
        self.read_while(|c| c.is_ascii_digit() || c == '.' || c == '-')
    }

    fn unquoted(&mut self) -> &'a str {
        self.read_while(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '+'))
    }

    fn quoted(&mut self) -> Option<String> {
        let q = self.peek()?;
        self.skip();
        let mut out = String::new();
        let mut escaped = false;
        while let Some(c) = self.peek() {
            self.skip();
            if escaped {
                if c != q && c != '\\' {
                    return None;
                }
                out.push(c);
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == q {
                return Some(out);
            } else {
                out.push(c);
            }
        }
        None
    }

    fn string(&mut self) -> Option<String> {
        match self.peek() {
            None => Some(String::new()),
            Some('"' | '\'') => self.quoted(),
            _ => Some(self.unquoted().to_owned()),
        }
    }

    fn skip_ws(&mut self) {
        self.read_while(char::is_whitespace);
    }

    // Reads a bracketed section with nested brackets and quoted strings.
    fn balanced(&mut self) -> bool {
        let mut stack = Vec::new();
        loop {
            let Some(c) = self.peek() else {
                return false;
            };
            match c {
                '"' | '\'' => {
                    if self.quoted().is_none() {
                        return false;
                    }
                    continue;
                }
                '[' | '{' | '(' => stack.push(c),
                ']' | '}' | ')' => {
                    let open = match c {
                        ']' => '[',
                        '}' => '{',
                        _ => '(',
                    };
                    if stack.pop() != Some(open) {
                        return false;
                    }
                }
                _ => {}
            }
            self.skip();
            if stack.is_empty() {
                return true;
            }
        }
    }
}

fn ident_char(c: char) -> bool {
    c.is_ascii_digit() || c.is_ascii_lowercase() || matches!(c, '_' | ':' | '/' | '.' | '-')
}

/// Whether text is a valid identifier the way Identifier.parse accepts it.
pub fn valid_identifier(raw: &str) -> bool {
    let (ns, path) = raw.split_once(':').unwrap_or(("minecraft", raw));
    let ns_ok =
        |c: char| c.is_ascii_digit() || c.is_ascii_lowercase() || matches!(c, '_' | '.' | '-');
    ns.chars().all(ns_ok) && path.chars().all(|c| ns_ok(c) || c == '/')
}

fn identifier(r: &mut Sr) -> Option<String> {
    let raw = r.read_while(ident_char);
    valid_identifier(raw).then(|| full_id(raw).into_owned())
}

fn bounded<T: PartialOrd + std::str::FromStr>(t: &str, min: Option<T>, max: Option<T>) -> bool {
    !t.is_empty()
        && t.parse::<T>()
            .is_ok_and(|v| min.is_none_or(|m| v >= m) && max.is_none_or(|m| v <= m))
}

fn coord(r: &mut Sr, int: bool, local: bool) -> bool {
    let relative = if local {
        if !r.eat('^') {
            return false;
        }
        true
    } else {
        if !r.can_read() || r.peek() == Some('^') {
            return false;
        }
        r.eat('~')
    };
    if r.peek().is_none_or(|c| c == ' ') {
        return true;
    }
    let t = r.number();
    if int && !relative {
        t.parse::<i32>().is_ok()
    } else {
        !t.is_empty() && t.parse::<f64>().is_ok()
    }
}

fn coords(r: &mut Sr, n: usize, int: bool) -> bool {
    let local = r.peek() == Some('^');
    if local && n != 3 {
        return false;
    }
    for i in 0..n {
        if i > 0 && !r.eat(' ') {
            return false;
        }
        if !coord(r, int, local) {
            return false;
        }
    }
    true
}

fn snbt_value(r: &mut Sr) -> bool {
    match r.peek() {
        Some('{' | '[') => r.balanced(),
        Some('"' | '\'') => r.quoted().is_some(),
        Some(_) => {
            let t = r.unquoted();
            if r.peek() == Some('(') {
                return r.balanced();
            }
            !t.is_empty()
        }
        None => false,
    }
}

// Reads up to a space outside brackets and quotes, like the extent of an nbt path.
fn token(r: &mut Sr) -> bool {
    let start = r.pos;
    while let Some(c) = r.peek() {
        match c {
            ' ' => break,
            '"' | '\'' => {
                if r.quoted().is_none() {
                    return false;
                }
            }
            '[' | '{' | '(' => {
                if !r.balanced() {
                    return false;
                }
            }
            _ => r.skip(),
        }
    }
    r.pos > start
}

fn block_like(r: &mut Sr, tags: bool) -> bool {
    if tags && r.eat('*') {
    } else {
        if tags {
            r.eat('#');
        }
        if identifier(r).is_none() {
            return false;
        }
    }
    while matches!(r.peek(), Some('[' | '{')) {
        if !r.balanced() {
            return false;
        }
    }
    true
}

fn one_of(t: &str, values: &[&str]) -> bool {
    values.contains(&t)
}

/// Names of the vanilla team colors.
pub const TEAM_COLORS: &[&str] = &[
    "black",
    "dark_blue",
    "dark_green",
    "dark_aqua",
    "dark_red",
    "dark_purple",
    "gold",
    "gray",
    "dark_gray",
    "blue",
    "green",
    "aqua",
    "red",
    "light_purple",
    "yellow",
    "white",
];

/// Names of the scoreboard display slots.
pub fn display_slots() -> Vec<String> {
    let mut v: Vec<String> = ["list", "sidebar", "below_name"].map(String::from).to_vec();
    v.extend(TEAM_COLORS.iter().map(|c| format!("sidebar.team.{c}")));
    v
}

/// Names of every slot range and of single slots, like SlotRanges.
pub fn slot_names(single_only: bool) -> Vec<String> {
    let mut v = vec!["contents".to_owned()];
    let range = |v: &mut Vec<String>, prefix: &str, size: usize| {
        for i in 0..size {
            v.push(format!("{prefix}{i}"));
        }
        if !single_only {
            v.push(format!("{prefix}*"));
        }
    };
    range(&mut v, "container.", 54);
    range(&mut v, "hotbar.", 9);
    range(&mut v, "inventory.", 27);
    range(&mut v, "enderchest.", 27);
    range(&mut v, "mob.inventory.", 8);
    range(&mut v, "horse.", 15);
    v.extend(["weapon", "weapon.mainhand", "weapon.offhand"].map(String::from));
    if !single_only {
        v.push("weapon.*".into());
    }
    v.extend(
        [
            "armor.head",
            "armor.chest",
            "armor.legs",
            "armor.feet",
            "armor.body",
        ]
        .map(String::from),
    );
    if !single_only {
        v.push("armor.*".into());
    }
    v.extend(["saddle", "horse.chest", "player.cursor"].map(String::from));
    range(&mut v, "player.crafting.", 4);
    v
}

/// The operations of scoreboard players operation.
pub const OPERATIONS: &[&str] = &["=", "+=", "-=", "*=", "/=", "%=", "<", ">", "><"];

/// Heightmaps the heightmap argument accepts.
pub const HEIGHTMAPS: &[&str] = &[
    "world_surface",
    "ocean_floor",
    "motion_blocking",
    "motion_blocking_no_leaves",
];

/// Game mode names.
pub const GAME_MODES: &[&str] = &["survival", "creative", "adventure", "spectator"];

fn range(r: &mut Sr, int: bool) -> bool {
    let t = r.read_while(|c| c.is_ascii_digit() || c == '-' || c == '.');
    let num = |s: &str| {
        s.is_empty()
            || if int {
                s.parse::<i32>().is_ok()
            } else {
                s.parse::<f64>().is_ok()
            }
    };
    match t.split_once("..") {
        Some((a, b)) => !(a.is_empty() && b.is_empty()) && num(a) && num(b),
        None => !t.is_empty() && num(t),
    }
}

fn uuid(r: &mut Sr) -> bool {
    let t = r.read_while(|c| c.is_ascii_hexdigit() || c == '-');
    let parts: Vec<&str> = t.split('-').collect();
    parts.len() == 5
        && parts
            .iter()
            .zip([8, 4, 4, 4, 12])
            .all(|(p, max)| !p.is_empty() && p.len() <= max)
}

// End of an argument that starts at pos, none when vanilla would fail to parse it.
fn arg_end(env: &Env, parser: &ArgumentParser, pos: usize) -> Option<usize> {
    let mut r = Sr { s: env.input, pos };
    let ok = match parser {
        ArgumentParser::Integer { min, max } => bounded(r.number(), *min, *max),
        ArgumentParser::Long { min, max } => bounded(r.number(), *min, *max),
        ArgumentParser::Float { min, max } => bounded(r.number(), *min, *max),
        ArgumentParser::Double { min, max } => bounded(r.number(), *min, *max),
        ArgumentParser::String(StringKind::SingleWord) => {
            r.unquoted();
            true
        }
        ArgumentParser::String(StringKind::QuotablePhrase) => r.string().is_some(),
        ArgumentParser::String(StringKind::GreedyPhrase) => {
            r.pos = r.s.len();
            true
        }
        ArgumentParser::Entity {
            single,
            players_only,
        } => match selector(&mut r, env.selectors) {
            Ok(s) => (!*single || s.max <= 1) && (!*players_only || !s.entities || s.is_self),
            Err(_) => false,
        },
        ArgumentParser::ScoreHolder { multiple } => {
            if r.peek() == Some('@') {
                selector(&mut r, env.selectors).is_ok_and(|s| *multiple || s.max <= 1)
            } else {
                !r.read_while(|c| c != ' ').is_empty()
            }
        }
        ArgumentParser::Time { min, max } => {
            let v = r.number().parse::<f32>().ok();
            let unit = r.unquoted();
            let factor = match unit {
                "d" => 24000.0,
                "s" => 20.0,
                "t" | "" => 1.0,
                _ => 0.0,
            };
            v.is_some_and(|v| {
                let ticks = (v * factor).round() as i32;
                factor > 0.0 && min.is_none_or(|m| ticks >= m) && max.is_none_or(|m| ticks <= m)
            })
        }
        ArgumentParser::ResourceOrTag(reg) => {
            let tag = r.eat('#');
            identifier(&mut r).is_some_and(|id| {
                let (ids, tags) = crate::providers::registry(env.server, reg);
                if tag {
                    tags.contains(&id)
                } else {
                    ids.contains(&id)
                }
            })
        }
        ArgumentParser::Resource(reg) => identifier(&mut r).is_some_and(|id| {
            let (ids, _) = crate::providers::registry(env.server, reg);
            ids.is_empty() || ids.contains(&id)
        }),
        ArgumentParser::ResourceSelector(reg) => {
            let pattern = r.read_while(|c| ident_char(c) || c == '*' || c == '?');
            let pattern = full_id(pattern);
            let (ids, _) = crate::providers::registry(env.server, reg);
            ids.iter().any(|id| glob(&pattern, id))
        }
        ArgumentParser::Coords { kind, .. } => coords(&mut r, kind.dims(), false),
        ArgumentParser::Contextual { kind, .. } => {
            let start = r.pos;
            let word = r.read_while(|c| c != ' ');
            // A slot source may be a bare slot range such as container.*, like SlotSourceArgument.
            if *kind == ContextKind::SlotSource
                && magnetite_entity::slot_source::slot_range(word).is_some()
            {
                true
            } else {
                r.pos = start;
                match r.peek() {
                    Some('{' | '[' | '"' | '\'') => snbt_value(&mut r),
                    _ => identifier(&mut r).is_some(),
                }
            }
        }
        // The client checks the expression itself, the server only takes one word.
        ArgumentParser::Pattern { .. } => !r.read_while(|c| c != ' ').is_empty(),
        ArgumentParser::Plain(p) => plain(env, &mut r, *p),
    };
    ok.then_some(r.pos)
}

// Wildcard match with star and question mark, like the resource selector.
fn glob(pattern: &str, id: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let s: Vec<char> = id.chars().collect();
    let (mut i, mut j, mut star, mut mark) = (0, 0, None, 0);
    while j < s.len() {
        if i < p.len() && (p[i] == '?' || p[i] == s[j]) {
            i += 1;
            j += 1;
        } else if i < p.len() && p[i] == '*' {
            star = Some(i);
            mark = j;
            i += 1;
        } else if let Some(st) = star {
            i = st + 1;
            mark += 1;
            j = mark;
        } else {
            return false;
        }
    }
    while i < p.len() && p[i] == '*' {
        i += 1;
    }
    i == p.len()
}

fn plain(env: &Env, r: &mut Sr, p: PlainParser) -> bool {
    match p {
        PlainParser::Bool => matches!(r.string().as_deref(), Some("true" | "false")),
        PlainParser::GameProfile => {
            if r.peek() == Some('@') {
                selector(r, env.selectors).is_ok_and(|s| !s.entities)
            } else {
                r.read_while(|c| c != ' ');
                true
            }
        }
        PlainParser::BlockPos => coords(r, 3, true),
        PlainParser::Rotation => coords(r, 2, false),
        PlainParser::ColumnPos => coords(r, 2, true),
        PlainParser::BlockState | PlainParser::ItemStack => block_like(r, false),
        PlainParser::BlockPredicate | PlainParser::ItemPredicate => block_like(r, true),
        PlainParser::TeamColor => one_of(r.unquoted(), TEAM_COLORS),
        PlainParser::HexColor => {
            let t = r.unquoted();
            matches!(t.len(), 3 | 6) && t.chars().all(|c| c.is_ascii_hexdigit())
        }
        PlainParser::Component | PlainParser::Style | PlainParser::NbtTag => snbt_value(r),
        PlainParser::NbtCompoundTag => r.peek() == Some('{') && r.balanced(),
        PlainParser::Message => {
            r.pos = r.s.len();
            true
        }
        PlainParser::NbtPath => token(r),
        PlainParser::Objective | PlainParser::Team => {
            r.unquoted();
            true
        }
        PlainParser::ObjectiveCriteria => !r.read_while(|c| c != ' ').is_empty(),
        PlainParser::Operation => r.can_read() && one_of(r.read_while(|c| c != ' '), OPERATIONS),
        PlainParser::Particle => identifier(r).is_some() && (r.peek() != Some('{') || r.balanced()),
        PlainParser::Angle => {
            if !r.can_read() {
                return false;
            }
            r.eat('~');
            r.peek().is_none_or(|c| c == ' ') || r.number().parse::<f32>().is_ok_and(f32::is_finite)
        }
        PlainParser::ScoreboardSlot => display_slots().iter().any(|s| s == r.unquoted()),
        PlainParser::Swizzle => {
            let t = r.read_while(|c| c != ' ');
            !t.is_empty()
                && t.chars().all(|c| matches!(c, 'x' | 'y' | 'z'))
                && t.len() == t.chars().collect::<std::collections::BTreeSet<_>>().len()
        }
        PlainParser::ItemSlot => slot_names(true)
            .iter()
            .any(|s| s == r.read_while(|c| c != ' ')),
        PlainParser::ItemSlots => slot_names(false)
            .iter()
            .any(|s| s == r.read_while(|c| c != ' ')),
        PlainParser::ResourceLocation | PlainParser::Dimension => identifier(r).is_some(),
        PlainParser::Function => {
            r.eat('#');
            identifier(r).is_some()
        }
        PlainParser::EntityAnchor => one_of(r.unquoted(), &["feet", "eyes"]),
        PlainParser::IntRange => range(r, true),
        PlainParser::FloatRange => range(r, false),
        PlainParser::Gamemode => one_of(r.unquoted(), GAME_MODES),
        PlainParser::TemplateMirror => one_of(r.unquoted(), &["none", "left_right", "front_back"]),
        PlainParser::TemplateRotation => one_of(
            r.unquoted(),
            &["none", "clockwise_90", "180", "counterclockwise_90"],
        ),
        PlainParser::Heightmap => one_of(r.unquoted(), HEIGHTMAPS),
        PlainParser::SwingAnimation => one_of(r.unquoted(), &["none", "whack", "stab"]),
        PlainParser::Uuid => uuid(r),
        PlainParser::Dialog | PlainParser::Feature => match r.peek() {
            Some('{' | '[' | '"' | '\'') => snbt_value(r),
            _ => identifier(r).is_some(),
        },
    }
}

/// What an entity selector parse found.
#[derive(Debug, Clone, Default)]
pub struct Sel {
    /// Most entities it can match.
    pub max: usize,
    /// Whether it may match entities other than players.
    pub entities: bool,
    /// Whether it is the at s selector.
    pub is_self: bool,
}

/// Where the selector parser stopped, deciding what it suggests, like EntitySelectorParser.
#[derive(Debug, Clone, PartialEq)]
pub enum SelState {
    /// Nothing typed yet, names and selectors.
    NameOrSelector,
    /// Typing a name from this offset.
    Name(usize),
    /// Just after the at sign.
    Selector,
    /// After a selector type, the open bracket.
    OpenOptions,
    /// Inside the brackets before a key, or the close bracket.
    KeyOrClose,
    /// Before a key.
    Key,
    /// After a value, a comma or the close bracket.
    NextOrClose,
    /// Inside the value of an option.
    Value(String),
    /// Done, nothing to suggest.
    Nothing,
}

/// Option keys of entity selectors.
pub const SELECTOR_OPTIONS: &[&str] = &[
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

/// Runs the entity selector parser and returns where it stopped, the cursor and its state.
pub fn selector_state(input: &str, pos: usize, allow: bool) -> (usize, SelState, Vec<String>) {
    let mut r = Sr { s: input, pos };
    let mut st = SelState::NameOrSelector;
    let mut used = Vec::new();
    let _ = selector_with(&mut r, allow, &mut st, &mut used);
    (r.pos, st, used)
}

fn selector(r: &mut Sr, allow: bool) -> Result<Sel, ()> {
    let mut st = SelState::NameOrSelector;
    selector_with(r, allow, &mut st, &mut Vec::new())
}

fn selector_with(
    r: &mut Sr,
    allow: bool,
    st: &mut SelState,
    used: &mut Vec<String>,
) -> Result<Sel, ()> {
    let start = r.pos;
    *st = SelState::NameOrSelector;
    if r.peek() == Some('@') {
        if !allow {
            return Err(());
        }
        r.skip();
        *st = SelState::Selector;
        let ty = r.peek().ok_or(())?;
        let mut sel = match ty {
            'a' => Sel {
                max: usize::MAX,
                ..Sel::default()
            },
            'e' => Sel {
                max: usize::MAX,
                entities: true,
                ..Sel::default()
            },
            'n' => Sel {
                max: 1,
                entities: true,
                ..Sel::default()
            },
            'p' | 'r' => Sel {
                max: 1,
                ..Sel::default()
            },
            's' => Sel {
                max: 1,
                entities: true,
                is_self: true,
            },
            _ => return Err(()),
        };
        r.skip();
        *st = SelState::OpenOptions;
        if r.eat('[') {
            *st = SelState::KeyOrClose;
            options(r, st, used, &mut sel)?;
        }
        return Ok(sel);
    }
    if r.can_read() {
        *st = SelState::Name(start);
    }
    let name = r.string().ok_or(())?;
    let is_uuid = uuid(&mut Sr { s: &name, pos: 0 });
    if !is_uuid && (name.is_empty() || name.chars().count() > 16) {
        r.pos = start;
        return Err(());
    }
    Ok(Sel {
        max: 1,
        entities: is_uuid,
        is_self: false,
    })
}

fn options(r: &mut Sr, st: &mut SelState, used: &mut Vec<String>, sel: &mut Sel) -> Result<(), ()> {
    *st = SelState::Key;
    r.skip_ws();
    while r.can_read() && r.peek() != Some(']') {
        r.skip_ws();
        let start = r.pos;
        let key = r.string().ok_or(())?;
        if !SELECTOR_OPTIONS.contains(&key.as_str()) {
            r.pos = start;
            return Err(());
        }
        r.skip_ws();
        if !r.eat('=') {
            r.pos = start;
            return Err(());
        }
        r.skip_ws();
        *st = SelState::Value(key.clone());
        let value = r.pos;
        let negated = r.eat('!');
        let back = |r: &mut Sr| {
            r.pos = value;
            Err(())
        };
        match key.as_str() {
            "sort" => {
                if !one_of(
                    r.unquoted(),
                    &["nearest", "furthest", "random", "arbitrary"],
                ) {
                    return back(r);
                }
            }
            "gamemode" => {
                if !one_of(r.unquoted(), GAME_MODES) {
                    return back(r);
                }
            }
            "limit" => {
                let n = r.number().parse::<i32>().map_err(|_| ())?;
                if n < 1 {
                    return Err(());
                }
                sel.max = n as usize;
            }
            "type" => {
                let tag = r.eat('#');
                let Some(id) = identifier(r) else {
                    return back(r);
                };
                if !tag && magnetite_data::registries::ENTITY_TYPE.id(&id).is_none() {
                    return back(r);
                }
                if !tag && !negated && id == "minecraft:player" {
                    sel.entities = false;
                }
            }
            "nbt" | "scores" | "advancements" => {
                if r.peek() != Some('{') || !r.balanced() {
                    return Err(());
                }
            }
            "predicate" => {
                identifier(r).ok_or(())?;
            }
            "name" => {
                r.string().ok_or(())?;
            }
            "team" | "tag" => {
                r.unquoted();
            }
            _ => {
                if r.number().is_empty() {
                    return Err(());
                }
            }
        }
        used.push(key);
        r.skip_ws();
        *st = SelState::NextOrClose;
        if r.can_read() {
            if r.peek() != Some(',') {
                if r.peek() != Some(']') {
                    return Err(());
                }
                break;
            }
            r.skip();
            *st = SelState::Key;
        }
    }
    if r.can_read() {
        r.skip();
        *st = SelState::Nothing;
        Ok(())
    } else {
        Err(())
    }
}

/// Whether coordinates parse like the vanilla validator of coordinate suggestions.
pub fn coords_valid(text: &str, n: usize, int: bool) -> bool {
    coords(&mut Sr { s: text, pos: 0 }, n, int)
}

// Names along the path of a context up to a node count, with the command first.
fn path<'a>(tree: &'a Tree, ctx: &Ctx, upto: usize) -> Vec<&'a str> {
    let mut out = Vec::new();
    if ctx.root != tree.root {
        out.push(tree.node_name(ctx.root));
    }
    out.extend(ctx.nodes[..upto].iter().map(|s| tree.node_name(s.node)));
    out
}

/// Completes a command line like the vanilla suggestion request, with plugin nodes via a hook.
pub fn complete(
    server: &mut dyn Server,
    source: &Source,
    tree: &Tree,
    line: &str,
    own: usize,
    plugin: &mut dyn FnMut(&str, usize) -> Option<Vec<Suggestion>>,
) -> Found {
    let begin = usize::from(line.starts_with('/'));
    let parsed = {
        let env = Env {
            server: &*server,
            tree,
            input: line,
            selectors: source.level >= 2,
        };
        let ctx = Ctx::new(tree.root, begin, None);
        parse_nodes(&env, tree.root, begin, &ctx)
    };
    let cursor = line.len();
    let (ctx, parent, start) = find(&parsed.ctx, cursor);
    let start = start.min(cursor);
    let upto = ctx
        .nodes
        .iter()
        .position(|n| n.start >= start)
        .unwrap_or(ctx.nodes.len());
    let mut all = Vec::new();
    let mut asked = false;
    for child in tree.children(parent) {
        let mut b = Builder::new(line, start);
        match &tree.nodes[child].kind {
            CommandNodeKind::Literal(l) => {
                if l.to_lowercase().starts_with(&b.lower()) {
                    b.suggest(l);
                }
            }
            CommandNodeKind::Argument {
                parser,
                suggestions,
                name,
            } => match suggestions {
                Some(CustomSuggestion::AskServer) if child >= own => {
                    if !asked {
                        asked = true;
                        if let Some(label) = ctx.label
                            && let Some(found) = plugin(line, label)
                        {
                            b.out.extend(found);
                        }
                    }
                }
                Some(CustomSuggestion::AskServer) => {
                    let mut names = path(tree, ctx, upto);
                    names.push(name);
                    let values = ctx.nodes[..upto]
                        .iter()
                        .filter_map(|s| match &tree.nodes[s.node].kind {
                            CommandNodeKind::Argument { name, .. } => {
                                Some((name.as_str(), &line[s.start..s.end]))
                            }
                            _ => None,
                        })
                        .collect();
                    let args = crate::providers::Args {
                        input: line,
                        path: names,
                        values,
                    };
                    crate::providers::custom(server, source, &args, parser, &mut b);
                }
                Some(other) => crate::providers::named(&*server, other, &mut b),
                None => crate::providers::by_type(server, source, parser, &mut b),
            },
            CommandNodeKind::Root => {}
        }
        all.extend(b.out);
    }
    merge(line, all)
}
