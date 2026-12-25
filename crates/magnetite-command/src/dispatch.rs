use crate::argument::Rules;
use crate::lang::{render, text, tr};
use crate::lists::Profile;
use crate::reader::ParseError;
use crate::resolve::Resolver;
use crate::selector::{Selector, Source, Target};
use crate::server::Server;
use crate::tree::Tree;
use crate::usercache::NameLookup;
use crate::walk::{Walk, walk};
use magnetite_protocol::packets::play::Commands;
use magnetite_protocol::types::command::{CommandNode, CommandNodeKind};
use magnetite_text::{Component, NamedColor};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// Commands Magnetite adds next to vanilla ones. Any operator may use them.
const EXTRA: &[(&str, u8, &str, &str)] = &[
    ("tps", 1, "bukkit.command.tps", "spigot"),
    ("memory", 1, "magnetite.command.memory", "magnetite"),
];

/// Commands the JVM side brings and Rust answers while no JVM runs.
const WITHOUT_JVM: &[(&str, u8, &str, &str)] = &[
    ("plugins", 1, "bukkit.command.plugins", "bukkit"),
    ("restart", 4, "bukkit.command.restart", "spigot"),
];

/// Short names the JVM side brings with the command Rust runs for them while no JVM runs.
const SHORT: &[(&str, &str)] = &[
    ("ver", "version"),
    ("about", "version"),
    ("pl", "plugins"),
    ("?", "help"),
];

/// Error a command returns.
#[derive(Debug, Clone, PartialEq)]
pub struct CommandError(pub Box<Component>);

impl From<Component> for CommandError {
    fn from(c: Component) -> Self {
        Self(Box::new(c))
    }
}

/// How a top level command is allowed while plugins run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gate {
    /// A vanilla command and its level. Level zero ones need a permission everyone has by default.
    Vanilla(u8),
    /// A Bukkit style command only its permission allows.
    Permission,
    /// Everyone may use it.
    Open,
}

/// A top level command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RootCommand {
    pub label: String,
    /// Node index in every tree of the dispatcher.
    pub node: usize,
    /// How it is allowed.
    pub gate: Gate,
    /// Permission the way Paper names it.
    pub permission: String,
}

/// Top level commands one player may use.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct RootSet(Vec<u64>);

impl RootSet {
    /// Adds a root by position.
    pub fn insert(&mut self, i: usize) {
        if self.0.len() <= i / 64 {
            self.0.resize(i / 64 + 1, 0);
        }
        self.0[i / 64] |= 1 << (i % 64);
    }

    /// Whether a root position is in the set.
    pub fn contains(&self, i: usize) -> bool {
        self.0.get(i / 64).is_some_and(|w| w & (1 << (i % 64)) != 0)
    }
}

/// Runs commands against the vanilla trees plus Magnetite commands.
pub struct Dispatcher {
    base: Tree,
    // Level each node needs.
    required: Vec<u8>,
    roots: Vec<RootCommand>,
    root_pos: Vec<usize>,
    labels: HashMap<String, usize>,
    trees: Vec<Arc<Tree>>,
    encoded: Vec<Arc<Vec<u8>>>,
    custom: Mutex<HashMap<(u8, RootSet), Arc<Tree>>>,
    with_labels: Mutex<HashMap<LabelKey, Arc<Tree>>>,
}

type LabelKey = (u8, Option<RootSet>, Vec<String>);

impl Default for Dispatcher {
    fn default() -> Self {
        Self::new()
    }
}

/// Suggestions for a partial command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestions {
    /// Start offset in the line.
    pub start: usize,
    /// Length of the replaced text.
    pub length: usize,
    /// Candidates.
    pub list: Vec<String>,
    /// Tooltip of each candidate as JSON text.
    pub tooltips: Vec<Option<String>>,
}

// Lowest level at which each node of the level four vanilla tree shows up.
fn vanilla_levels() -> &'static [u8] {
    static LEVELS: OnceLock<Vec<u8>> = OnceLock::new();
    LEVELS.get_or_init(|| {
        let base = Tree::vanilla(4);
        let mut out = vec![4u8; base.nodes.len()];
        for level in 0..4u8 {
            let other = Tree::vanilla(level);
            let mut seen = vec![false; base.nodes.len()];
            mark(base, base.root, other, other.root, &mut seen);
            for (i, s) in seen.iter().enumerate() {
                if *s {
                    out[i] = out[i].min(level);
                }
            }
        }
        out
    })
}

/// The vanilla tree of a level with the node indices of the level four tree.
pub fn level_tree(level: u8) -> &'static Tree {
    static TREES: OnceLock<Vec<Tree>> = OnceLock::new();
    let trees = TREES.get_or_init(|| {
        let base = Tree::vanilla(4);
        let required = relative_levels(base, vanilla_levels());
        (0..=4u8)
            .map(|level| {
                let mut t = base.clone();
                for n in &mut t.nodes {
                    n.children.retain(|&c| required[c as usize] <= level);
                }
                t
            })
            .collect()
    });
    &trees[level.min(4) as usize]
}

// Levels where nodes below the root count only a level above the level of their parent.
fn relative_levels(base: &Tree, absolute: &[u8]) -> Vec<u8> {
    let mut own = absolute.to_vec();
    for (n, node) in base.nodes.iter().enumerate() {
        if n == base.root {
            continue;
        }
        for &c in &node.children {
            let c = c as usize;
            if absolute[c] <= absolute[n] {
                own[c] = 0;
            }
        }
    }
    own
}

// Marks the nodes of the full tree that a smaller tree also holds.
fn mark(base: &Tree, b: usize, other: &Tree, o: usize, seen: &mut [bool]) {
    if seen[b] {
        return;
    }
    seen[b] = true;
    for oc in other.children(o) {
        if let Some(bc) = base.child_named(b, other.node_name(oc)) {
            mark(base, bc, other, oc, seen);
        }
    }
}

// The node a redirect chain ends at.
fn flatten(tree: &Tree, mut node: usize) -> usize {
    while let Some(r) = tree.nodes[node].redirect {
        if r as usize == tree.root || r as usize == node {
            break;
        }
        node = r as usize;
    }
    node
}

// Adds the root the last added top level node stands for.
fn add_root(
    base: &Tree,
    required: &mut Vec<u8>,
    roots: &mut Vec<RootCommand>,
    level: u8,
    root: RootCommand,
) {
    required.resize(base.nodes.len(), level);
    let node = base.nodes[base.root]
        .children
        .last()
        .map_or(0, |&n| n as usize);
    required[node] = level;
    roots.push(RootCommand { node, ..root });
}

impl Dispatcher {
    /// Builds the trees for every permission level.
    pub fn new() -> Self {
        Self::with_options(true, false, true)
    }

    /// Builds the trees.
    pub fn with_ping(ping: bool) -> Self {
        Self::with_options(ping, false, true)
    }

    /// Builds the trees. Namespaced adds the prefixed aliases Paper sends.
    pub fn with_options(ping: bool, namespaced: bool, jvm: bool) -> Self {
        let mut base = Tree::vanilla(4).clone();
        let mut required = vanilla_levels().to_vec();
        let mut roots = Vec::new();
        let vanilla: Vec<usize> = base.children(base.root).collect();
        for &c in &vanilla {
            let target = flatten(&base, c);
            roots.push(RootCommand {
                label: base.node_name(c).to_owned(),
                node: c,
                gate: Gate::Vanilla(required[c]),
                permission: format!("minecraft.command.{}", base.node_name(target)),
            });
        }
        let without = if jvm { &[] } else { WITHOUT_JVM };
        let extra = || EXTRA.iter().chain(without);
        for (name, level, perm, _) in extra() {
            base.add_literals(name, &[]);
            let root = RootCommand {
                label: (*name).to_owned(),
                node: 0,
                gate: Gate::Permission,
                permission: (*perm).to_owned(),
            };
            add_root(&base, &mut required, &mut roots, *level, root);
        }
        for (name, target) in if jvm { &[] } else { SHORT } {
            let Some(known) = roots.iter().find(|r| r.label == *target).cloned() else {
                continue;
            };
            let level = required[known.node];
            let spaced = namespaced.then(|| format!("bukkit:{name}"));
            for label in std::iter::once((*name).to_owned()).chain(spaced) {
                base.add_alias(&label, known.node);
                let root = RootCommand {
                    label,
                    ..known.clone()
                };
                add_root(&base, &mut required, &mut roots, level, root);
            }
        }
        // Vanilla registers this only in debug builds.
        base.add_environment_attribute();
        let root = RootCommand {
            label: "environmentattribute".into(),
            node: 0,
            gate: Gate::Vanilla(2),
            permission: "minecraft.command.environmentattribute".into(),
        };
        add_root(&base, &mut required, &mut roots, 2, root);
        if ping {
            base.add_player_arg("ping", "target");
            let root = RootCommand {
                label: "ping".into(),
                node: 0,
                gate: Gate::Open,
                permission: String::new(),
            };
            add_root(&base, &mut required, &mut roots, 0, root);
        }
        if namespaced {
            for &c in &vanilla {
                let target = flatten(&base, c);
                let level = required[c];
                let label = format!("minecraft:{}", base.node_name(c));
                let permission = format!("minecraft.command.{}", base.node_name(target));
                base.add_alias(&label, target);
                let root = RootCommand {
                    label,
                    node: 0,
                    gate: Gate::Vanilla(level),
                    permission,
                };
                add_root(&base, &mut required, &mut roots, level, root);
            }
            for (name, level, perm, namespace) in extra() {
                let Some(target) = base.literal(base.root, name) else {
                    continue;
                };
                base.add_alias(&format!("{namespace}:{name}"), target);
                let root = RootCommand {
                    label: format!("{namespace}:{name}"),
                    node: 0,
                    gate: Gate::Permission,
                    permission: (*perm).to_owned(),
                };
                add_root(&base, &mut required, &mut roots, *level, root);
            }
        }
        required.resize(base.nodes.len(), 0);
        let required = relative_levels(&base, &required);
        let mut root_pos = vec![usize::MAX; base.nodes.len()];
        let mut labels = HashMap::new();
        for (i, r) in roots.iter().enumerate() {
            root_pos[r.node] = i;
            labels.insert(r.label.clone(), i);
        }
        let mut d = Self {
            base,
            required,
            roots,
            root_pos,
            labels,
            trees: Vec::new(),
            encoded: Vec::new(),
            custom: Mutex::default(),
            with_labels: Mutex::default(),
        };
        d.trees = (0..=4u8).map(|l| Arc::new(d.filtered(l, None))).collect();
        d.encoded = d
            .trees
            .iter()
            .map(|t| Arc::new(magnetite_protocol::Packet::to_bytes(&t.packet())))
            .collect();
        d
    }

    // The full tree with unusable children detached. Node indices stay the same in every tree.
    fn filtered(&self, level: u8, roots: Option<&RootSet>) -> Tree {
        let mut t = self.base.clone();
        let root = t.root;
        for (i, n) in t.nodes.iter_mut().enumerate() {
            if i == root {
                n.children.retain(|&c| match roots {
                    Some(set) => set.contains(self.root_pos[c as usize]),
                    None => self.required[c as usize] <= level,
                });
            } else {
                n.children.retain(|&c| self.required[c as usize] <= level);
            }
        }
        t
    }

    /// Top level commands with how each is allowed.
    pub fn roots(&self) -> &[RootCommand] {
        &self.roots
    }

    /// The set of top level commands with these labels.
    pub fn root_set<'a>(&self, labels: impl IntoIterator<Item = &'a str>) -> RootSet {
        let mut set = RootSet::default();
        for l in labels {
            if let Some(&i) = self.labels.get(l) {
                set.insert(i);
            }
        }
        set
    }

    /// Tree for a level.
    pub fn player_tree(&self, level: u8, roots: Option<&RootSet>) -> Arc<Tree> {
        let level = level.min(4);
        let Some(set) = roots else {
            return self.trees[level as usize].clone();
        };
        let mut custom = self.custom.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(t) = custom.get(&(level, set.clone())) {
            return t.clone();
        }
        if custom.len() > 256 {
            custom.clear();
        }
        let t = Arc::new(self.filtered(level, Some(set)));
        custom.insert((level, set.clone()), t.clone());
        t
    }

    /// A player tree with plugin labels as greedy commands.
    pub fn player_tree_with(
        &self,
        level: u8,
        roots: Option<&RootSet>,
        labels: &[String],
    ) -> Arc<Tree> {
        let tree = self.player_tree(level, roots);
        if labels.is_empty() {
            return tree;
        }
        let key = (level.min(4), roots.cloned(), labels.to_vec());
        let mut cache = self.with_labels.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(t) = cache.get(&key) {
            return t.clone();
        }
        if cache.len() > 64 {
            cache.clear();
        }
        let t = Arc::new(self.merged(&tree, labels, None));
        cache.insert(key, t.clone());
        t
    }

    /// Encoded commands packet for a level without plugin commands.
    pub fn packet_bytes(&self, level: u8) -> Arc<Vec<u8>> {
        self.encoded[level.min(4) as usize].clone()
    }

    /// Tree for a permission level.
    pub fn tree(&self, level: u8) -> &Tree {
        &self.trees[level.min(4) as usize]
    }

    /// Commands packet for a player.
    pub fn packet(&self, level: u8, plugins: &[String]) -> Commands {
        if plugins.is_empty() {
            return self.tree(level).packet();
        }
        self.packet_in(self.tree(level), plugins, None)
    }

    /// Commands packet of a tree with plugin labels as greedy commands and plugin nodes grafted.
    pub fn packet_in(
        &self,
        tree: &Tree,
        plugins: &[String],
        graft: Option<(&[CommandNode], &[usize])>,
    ) -> Commands {
        self.merged(tree, plugins, graft).packet()
    }

    /// A tree with plugin labels as greedy commands and plugin nodes grafted on top.
    pub fn merged(
        &self,
        tree: &Tree,
        plugins: &[String],
        graft: Option<(&[CommandNode], &[usize])>,
    ) -> Tree {
        let mut t = tree.clone();
        for p in plugins {
            t.add_greedy(p);
        }
        if let Some((nodes, roots)) = graft {
            t.graft(nodes, roots);
        }
        t
    }

    /// Runs a line for a full source.
    pub fn execute_as(
        &self,
        server: &mut dyn Server,
        source: crate::exec::ExecSource,
        line: &str,
    ) -> i32 {
        let tree = self.tree(source.src.level);
        let w = parse(&*server, &source.src, tree, line);
        if let Some(e) = w.error() {
            let env = source.env.clone();
            let shown = crate::events::unknown_command(source.src.player, line, shown(line, &e));
            let mut ctx = Ctx::build(server, &source.src, env, tree, &w, line);
            shown.into_iter().for_each(|m| ctx.fail(m));
            return 0;
        }
        self.run_line(server, source, line)
    }

    /// Runs a command line without its slash and returns the vanilla result value.
    pub fn execute(&self, server: &mut dyn Server, source: &Source, line: &str) -> i32 {
        self.execute_in(server, source, line, self.tree(source.level))
    }

    /// Runs a command line against a tree from this dispatcher.
    pub fn execute_in(
        &self,
        server: &mut dyn Server,
        source: &Source,
        line: &str,
        tree: &Tree,
    ) -> i32 {
        let w = parse(&*server, source, tree, line);
        if let Some(e) = w.error() {
            let shown = crate::events::unknown_command(source.player, line, shown(line, &e));
            let mut ctx = Ctx::build(server, source, Default::default(), tree, &w, line);
            shown.into_iter().for_each(|m| ctx.fail(m));
            return 0;
        }
        let parsed = std::rc::Rc::new(crate::exec::Parsed {
            input: std::rc::Rc::from(line),
            walk: w,
            level: source.level,
        });
        self.run_parsed(server, crate::exec::ExecSource::new(source.clone()), parsed)
    }

    /// Suggestions for a command line.
    pub fn suggest(&self, server: &mut dyn Server, source: &Source, line: &str) -> Suggestions {
        self.suggest_in(server, source, line, self.tree(source.level))
    }

    /// Suggestions for a command line against a tree such as a player tree.
    pub fn suggest_in(
        &self,
        server: &mut dyn Server,
        source: &Source,
        line: &str,
        tree: &Tree,
    ) -> Suggestions {
        let found = self.complete(server, source, tree, line, &mut |_, _| None);
        crate::complete::to_packet(line, &found)
    }

    /// Completes a line against a tree.
    pub fn complete(
        &self,
        server: &mut dyn Server,
        source: &Source,
        tree: &Tree,
        line: &str,
        plugin: &mut dyn FnMut(&str, usize) -> Option<Vec<crate::complete::Suggestion>>,
    ) -> crate::complete::Found {
        crate::complete::complete(server, source, tree, line, self.base.nodes.len(), plugin)
    }
}

fn parse(server: &dyn Server, source: &Source, tree: &Tree, line: &str) -> Walk {
    let rules = Rules {
        server: Some(server),
        selectors: source.may_select(),
    };
    crate::walk::walk_for(&rules, tree, line)
}

// The message of a problem and the line that points at its place.
fn shown(line: &str, e: &ParseError) -> Vec<Component> {
    let place = e.at.map(|at| context(line, at));
    std::iter::once((*e.message).clone()).chain(place).collect()
}

// The vanilla error context line ending in here.
fn context(input: &str, cursor: usize) -> Component {
    let cursor = cursor.min(input.len());
    let mut c = text("").color(NamedColor::Gray);
    let (cut, before) = crate::reader::before(input, cursor);
    if cut {
        c = c.append(text("..."));
    }
    c = c.append(text(before));
    if cursor < input.len() {
        let mut rest = text(&input[cursor..]).color(NamedColor::Red);
        rest.style.underlined = Some(true);
        c = c.append(rest);
    }
    c.append(
        tr("command.context.here", vec![])
            .color(NamedColor::Red)
            .italic(true),
    )
}

/// Name of a source as messages show it.
pub(crate) fn own_name(server: &dyn Server, src: &Source) -> Component {
    let who = src.player.and_then(|id| server.entity(id));
    who.map_or_else(|| text(&src.name), |t| server.shown_name(&t))
}

/// State while one command runs.
pub struct Ctx<'a> {
    /// The game.
    pub server: &'a mut dyn Server,
    /// Who runs it.
    pub source: &'a Source,
    /// Dimension, anchor and silent flag of the source.
    pub env: crate::exec::Env,
    pub(crate) tree: &'a Tree,
    pub(crate) walk: &'a Walk,
    pub(crate) input: &'a str,
}

impl<'a> Ctx<'a> {
    pub(crate) fn build(
        server: &'a mut dyn Server,
        source: &'a Source,
        env: crate::exec::Env,
        tree: &'a Tree,
        walk: &'a Walk,
        input: &'a str,
    ) -> Self {
        Self {
            server,
            source,
            env,
            tree,
            walk,
            input,
        }
    }

    /// Text of an argument.
    pub fn arg(&self, name: &str) -> Option<&'a str> {
        self.walk.arg(self.tree, self.input, name)
    }

    /// Names of the matched literals in order.
    pub fn lits(&self) -> Vec<&'a str> {
        self.walk
            .steps
            .iter()
            .filter_map(|s| match &self.tree.nodes[s.node].kind {
                CommandNodeKind::Literal(l) => Some(l.as_str()),
                _ => None,
            })
            .collect()
    }

    /// Text of the last matched node.
    pub fn last(&self) -> &'a str {
        self.walk
            .steps
            .last()
            .map_or("", |s| &self.input[s.start..s.end])
    }

    /// Text of a node by position.
    pub fn at(&self, i: usize) -> &'a str {
        self.walk
            .steps
            .get(i)
            .map_or("", |s| &self.input[s.start..s.end])
    }

    /// Whether a literal was given.
    pub fn has(&self, literal: &str) -> bool {
        self.walk.has(self.tree, literal)
    }

    /// A block position argument checked.
    pub fn loaded_pos(&self, name: &str) -> Result<[i32; 3], CommandError> {
        let p = crate::args::block_pos(
            self.arg(name).unwrap_or(""),
            self.source.pos,
            self.source.rot,
        )?;
        crate::util::loaded_pos(&*self.server, &self.env.dim, p)
    }

    /// The command tree in use.
    pub fn tree(&self) -> &'a Tree {
        self.tree
    }

    /// Name of an entity as messages show it.
    pub fn named(&self, who: &Target) -> Component {
        self.server.shown_name(who)
    }

    /// Name of the source as messages show it.
    pub fn own_name(&self) -> Component {
        own_name(&*self.server, self.source)
    }

    /// Fills in the score, selector and NBT parts of a text argument.
    pub fn filled(&self, name: &str) -> Result<Component, CommandError> {
        let given = crate::util::component(self.arg(name).unwrap_or(""));
        let server: &dyn Server = &*self.server;
        Resolver::new(&server, self.source, &self.env.dim).fill(&given)
    }

    /// Fills in a text argument for one entity that stands in for any score holder.
    pub fn filled_for(&self, name: &str, who: &Target) -> Result<Component, CommandError> {
        let given = crate::util::component(self.arg(name).unwrap_or(""));
        let server: &dyn Server = &*self.server;
        Resolver::new(&server, self.source, &self.env.dim)
            .for_holder(Some(who))
            .fill(&given)
    }

    /// Sends a message to the player running the command or to who ran it.
    pub fn send(&mut self, msg: Component) {
        let me = self.source.player;
        let player = me.filter(|id| self.server.players().iter().any(|p| p.id == *id));
        self.deliver(player.or(self.env.receiver(self.source)), msg);
    }

    fn deliver(&mut self, to: Option<i32>, msg: Component) {
        if let Some(t) = &self.env.trace {
            t.borrow_mut().message(&render(&msg));
            return;
        }
        if let Some(b) = &self.env.block {
            b.borrow_mut().record(msg);
            return;
        }
        match to {
            Some(id) => self.server.tell(id, msg),
            None => self.server.console(render(&msg)),
        }
    }

    /// Sends a red error to who ran the command.
    pub fn fail(&mut self, msg: Component) {
        let to = self.env.receiver(self.source);
        self.deliver(to, msg.color(NamedColor::Red));
    }

    /// Reports success.
    pub fn ok(&mut self, msg: Component, broadcast: bool) {
        if self.env.silent {
            return;
        }
        let rules = &self.server.cmd().rules;
        let feedback = rules.bool(crate::rules::id::SEND_COMMAND_FEEDBACK);
        let log = rules.bool(crate::rules::id::LOG_ADMIN_COMMANDS);
        let block_output = rules.bool(crate::rules::id::COMMAND_BLOCK_OUTPUT);
        let block = self.env.block.as_ref().map(|b| b.borrow().track);
        let to = self.env.receiver(self.source);
        let console = to.is_none() && block.is_none();
        if console || feedback {
            self.deliver(to, msg.clone());
        }
        // A command block tells operators only while it keeps output and the rule allows it.
        let quiet_block = block.is_some_and(|track| !track || !block_output);
        if !broadcast
            || self.env.trace.is_some()
            || quiet_block
            || (console && !self.server.console_informs_admins())
        {
            return;
        }
        let admin = tr("chat.type.admin", vec![self.own_name(), msg])
            .color(NamedColor::Gray)
            .italic(true);
        if feedback {
            for p in self.server.players() {
                if Some(p.id) != to && self.server.hears_admins(&p) {
                    self.server.tell(p.id, admin.clone());
                }
            }
        }
        if (!console || self.server.remote_console()) && log {
            self.server.log(render(&admin));
        }
    }

    /// The player running the command.
    pub fn player(&self) -> Result<Target, CommandError> {
        let id = self
            .source
            .player
            .ok_or_else(|| tr("permissions.requires.player", vec![]))?;
        self.server
            .players()
            .into_iter()
            .find(|p| p.id == id)
            .ok_or_else(|| tr("permissions.requires.player", vec![]).into())
    }

    /// Resolves an entity argument.
    pub fn targets(
        &self,
        name: &str,
        players_only: bool,
        single: bool,
    ) -> Result<Vec<Target>, CommandError> {
        let sel = Selector::parse(self.arg(name).unwrap_or("@s"))?;
        crate::argument::entity(&sel, single, players_only)?;
        let mut found = sel.find(&*self.server, self.source, &self.env.dim)?;
        if players_only {
            found.retain(Target::is_player);
        }
        if found.is_empty() {
            let key = if players_only {
                "argument.entity.notfound.player"
            } else {
                "argument.entity.notfound.entity"
            };
            return Err(tr(key, vec![]).into());
        }
        Ok(found)
    }

    /// Resolves a game profile argument.
    pub fn profiles(&mut self, name: &str) -> Result<Vec<Profile>, CommandError> {
        let t = self.arg(name).unwrap_or("");
        if t.starts_with('@') {
            return Ok(self
                .targets(name, true, false)?
                .into_iter()
                .map(|p| Profile {
                    uuid: p.uuid,
                    name: p.name,
                })
                .collect());
        }
        match self.server.profile_by_name(t) {
            NameLookup::Found(p) => Ok(vec![p]),
            NameLookup::Unknown => Err(tr("argument.player.unknown", vec![]).into()),
        }
    }
}

/// Player names of the game profile arguments of a line.
pub fn profile_names(tree: &Tree, line: &str) -> Vec<String> {
    use magnetite_protocol::types::command::{ArgumentParser, PlainParser};
    let w = walk(tree, line);
    if !(w.consumed && w.executable) {
        return Vec::new();
    }
    w.steps
        .iter()
        .filter(|s| {
            matches!(
                &tree.nodes[s.node].kind,
                CommandNodeKind::Argument {
                    parser: ArgumentParser::Plain(PlainParser::GameProfile),
                    ..
                }
            )
        })
        .map(|s| &line[s.start..s.end])
        .filter(|t| !t.starts_with('@'))
        .map(str::to_owned)
        .collect()
}
