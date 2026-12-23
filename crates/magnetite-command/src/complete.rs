use crate::argument::{Rules, TEAM_COLORS};
use crate::dispatch::Suggestions;
use crate::reader::Reader;
use crate::selector::Source;
use crate::server::Server;
use crate::tree::Tree;
use crate::walk::MAX_STEPS;
use magnetite_protocol::types::command::{CommandNodeKind, CustomSuggestion};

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

/// Suggestions merged to one shared range.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    /// Start byte offset.
    pub start: usize,
    /// End byte offset.
    pub end: usize,
    /// Candidates.
    pub list: Vec<Suggestion>,
}

/// Collects suggestions from one start offset.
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

/// Matching at the start or after a dot.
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

/// Keeping values that match the typed text in lower case.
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

/// Suggesting full ids.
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

/// Brigadier Suggestions.create.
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

/// The packet form of merged suggestions.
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

/// Byte offset of a UTF-16 offset in a string.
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

// What argument parsers read.
struct Env<'a> {
    rules: Rules<'a>,
    tree: &'a Tree,
    // Whole input with its slash.
    input: &'a str,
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
        CommandNodeKind::Argument { parser, .. } => {
            let mut r = Reader::new(env.input, pos);
            let found = crate::argument::read(&env.rules, parser, &mut r);
            found.is_ok().then_some(r.pos)
        }
    }
}

fn parse_nodes(env: &Env, node: usize, pos: usize, ctx: &Ctx, depth: usize) -> Parse {
    let input = env.input;
    if depth >= MAX_STEPS {
        return Parse {
            ctx: ctx.clone(),
            pos,
            errors: true,
        };
    }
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
                let p = parse_nodes(env, r, next, &inner, depth + 1);
                c.child = Some(Box::new(p.ctx));
                return Parse {
                    ctx: c,
                    pos: p.pos,
                    errors: p.errors,
                };
            }
            potentials.push(parse_nodes(env, child, next, &c, depth + 1));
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

// The context and node whose children complete the cursor.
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

/// Names of the scoreboard display slots.
pub fn display_slots() -> Vec<String> {
    let mut v: Vec<String> = ["list", "sidebar", "below_name"].map(String::from).to_vec();
    v.extend(TEAM_COLORS.iter().map(|c| format!("sidebar.team.{c}")));
    v
}

/// Names of every slot range and of single slots.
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

// Names along the path of a context up to a node count.
fn path<'a>(tree: &'a Tree, ctx: &Ctx, upto: usize) -> Vec<&'a str> {
    let mut out = Vec::new();
    if ctx.root != tree.root {
        out.push(tree.node_name(ctx.root));
    }
    out.extend(ctx.nodes[..upto].iter().map(|s| tree.node_name(s.node)));
    out
}

/// Completes a command line.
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
            rules: Rules {
                server: Some(&*server),
                selectors: source.may_select(),
            },
            tree,
            input: line,
        };
        let ctx = Ctx::new(tree.root, begin, None);
        parse_nodes(&env, tree.root, begin, &ctx, 0)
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
