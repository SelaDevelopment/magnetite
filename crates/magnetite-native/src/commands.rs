use magnetite_api::command::{
    ArgumentType, ArgumentValue, CommandContext, CommandError, CommandNode, CommandRegistry,
    CommandResult, CommandSource, NodeKind,
};
use magnetite_api::entity::{EntityHandle, PlayerHandle};
use magnetite_api::key::Key;
use magnetite_api::plugin::PluginId;
use magnetite_api::server::Server;
use magnetite_api::world::{BlockPos, Vec3};
use magnetite_api::{Error, Result};
use parking_lot::RwLock;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, Weak};

/// A registered root command.
#[derive(Clone)]
pub struct RegisteredCommand {
    /// Owner.
    pub plugin: PluginId,
    /// The tree.
    pub node: CommandNode,
    /// Name, aliases and the plugin prefixed name.
    pub labels: Vec<String>,
}

/// What the server selector code made of an entity argument.
pub enum Resolved {
    /// The matching entities.
    Found(Vec<EntityHandle>),
    /// The argument is malformed.
    Failed,
    /// The selector code cannot run on this thread now.
    Unavailable,
}

/// Resolves an entity argument with the vanilla selector parser and the filters of the server.
pub type Resolver = Box<dyn Fn(&str, &dyn CommandSource, bool, bool) -> Resolved + Send + Sync>;

/// Commands of native plugins.
pub struct CommandTable {
    roots: RwLock<Vec<RegisteredCommand>>,
    names: RwLock<HashMap<PluginId, String>>,
    generation: AtomicU64,
    server: OnceLock<Weak<dyn Server>>,
    resolver: OnceLock<Resolver>,
}

impl CommandTable {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self {
            roots: RwLock::new(Vec::new()),
            names: RwLock::new(HashMap::new()),
            generation: AtomicU64::new(0),
            server: OnceLock::new(),
            resolver: OnceLock::new(),
        })
    }

    /// Hands over the selector code of the server.
    pub fn set_resolver(&self, resolver: Resolver) {
        let _ = self.resolver.set(resolver);
    }

    pub(crate) fn set_server(&self, server: Weak<dyn Server>) {
        let _ = self.server.set(server);
    }

    pub(crate) fn name_plugin(&self, id: PluginId, name: &str) {
        self.names.write().insert(id, name.to_owned());
    }

    /// Changes whenever the set of commands changes.
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Relaxed)
    }

    /// All roots.
    pub fn roots(&self) -> Vec<RegisteredCommand> {
        self.roots.read().clone()
    }

    /// True if the first word of a line is a native command.
    pub fn handles(&self, line: &str) -> bool {
        let label = first_word(line).to_ascii_lowercase();
        self.roots.read().iter().any(|r| r.labels.contains(&label))
    }

    /// The candidates of the suggestion providers at the end of a line with the byte they start at.
    pub fn suggest(&self, source: &dyn CommandSource, line: &str) -> Vec<(usize, String)> {
        let mut out = Vec::new();
        let Some(space) = line.find(' ') else {
            return out;
        };
        let (Some(root), Some(server)) = (
            self.root(&line[..space].to_ascii_lowercase()),
            self.server.get().and_then(Weak::upgrade),
        ) else {
            return out;
        };
        let env = Env {
            server: &*server,
            resolver: self.resolver.get(),
        };
        if may_use(&root.node, source) {
            candidates(&root.node, line, space + 1, source, &env, &mut out);
        }
        out
    }

    /// Runs a command line as a source.
    pub fn dispatch(&self, source: &dyn CommandSource, line: &str) -> CommandResult {
        let line = line.trim_start().trim_start_matches('/');
        let label = first_word(line).to_ascii_lowercase();
        let root = self
            .root(&label)
            .ok_or_else(|| CommandError::syntax("Unknown command"))?;
        let server = self
            .server
            .get()
            .and_then(Weak::upgrade)
            .ok_or_else(|| CommandError::new("The server is not ready"))?;
        let rest = line[label.len()..].trim_start();
        if !may_use(&root.node, source) {
            return Err(CommandError::permission());
        }
        let mut args = HashMap::new();
        let env = Env {
            server: &*server,
            resolver: self.resolver.get(),
        };
        let found = walk(&root.node, rest, source, &env, &mut args)?;
        let Some(exec) = found else {
            return Err(CommandError::syntax(format!(
                "Incomplete or unknown command, usage: /{}",
                root.node.usage()
            )));
        };
        let cx = CommandContext::new(source, &*server, line, args);
        exec(&cx).unwrap_or_else(|panic| {
            tracing::error!("a plugin panicked in the command {label}: {panic}");
            Err(CommandError::new("The command failed"))
        })
    }

    // The command with a label.
    fn root(&self, label: &str) -> Option<RegisteredCommand> {
        let roots = self.roots.read();
        let has = |r: &&RegisteredCommand| r.labels.iter().any(|l| l == label);
        roots.iter().find(has).cloned()
    }

    /// Removes every command of a plugin.
    pub fn unregister_plugin(&self, plugin: PluginId) {
        self.roots.write().retain(|r| r.plugin != plugin);
        self.generation.fetch_add(1, Ordering::Relaxed);
    }
}

/// True if a source may use a node. A check that panics refuses.
pub fn may_use(node: &CommandNode, source: &dyn CommandSource) -> bool {
    node.check(source).unwrap_or_else(|panic| {
        let name = node.name();
        tracing::error!("a plugin panicked while it checked who may use {name}: {panic}");
        false
    })
}

fn first_word(line: &str) -> &str {
    line.trim_start()
        .trim_start_matches('/')
        .split(' ')
        .next()
        .unwrap_or("")
}

impl CommandRegistry for CommandTable {
    fn register(&self, plugin: PluginId, command: CommandNode) -> Result<()> {
        if !matches!(command.kind(), NodeKind::Literal(_)) {
            return Err(Error::InvalidArgument(
                "a root command must be a literal".into(),
            ));
        }
        let name = command.name().to_ascii_lowercase();
        let prefix = self.names.read().get(&plugin).cloned().unwrap_or_default();
        let mut labels = vec![name.clone()];
        labels.extend(command.aliases().iter().map(|a| a.to_ascii_lowercase()));
        if !prefix.is_empty() {
            labels.push(format!("{}:{name}", prefix.to_ascii_lowercase()));
        }
        let mut roots = self.roots.write();
        if let Some(taken) = labels
            .iter()
            .find(|l| roots.iter().any(|r| r.labels.contains(l)))
        {
            return Err(Error::InvalidArgument(format!(
                "the command {taken} is already registered"
            )));
        }
        roots.push(RegisteredCommand {
            plugin,
            node: command,
            labels,
        });
        self.generation.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    fn unregister(&self, plugin: PluginId, name: &str) -> bool {
        let mut roots = self.roots.write();
        let before = roots.len();
        roots.retain(|r| !(r.plugin == plugin && r.node.name().eq_ignore_ascii_case(name)));
        let removed = roots.len() != before;
        if removed {
            self.generation.fetch_add(1, Ordering::Relaxed);
        }
        removed
    }

    fn run(&self, source: &dyn CommandSource, line: &str) -> CommandResult {
        self.dispatch(source, line)
    }
}

type Exec = magnetite_api::command::Executor;

// Asks the providers of the arguments that end the line.
fn candidates(
    node: &CommandNode,
    line: &str,
    at: usize,
    source: &dyn CommandSource,
    env: &Env<'_>,
    out: &mut Vec<(usize, String)>,
) {
    let typed = &line[at..];
    for child in node.children().iter().filter(|c| may_use(c, source)) {
        let left = match child.kind() {
            NodeKind::Literal(_) => {
                let (w, left) = word(typed);
                if !child.matches(w) {
                    continue;
                }
                left.to_owned()
            }
            NodeKind::Argument { ty, .. } => match parse(*ty, typed, source, env) {
                Some((_, left)) => left,
                None if typed.contains(' ') && !spaced(*ty) => continue,
                None => String::new(),
            },
        };
        if left.starts_with(' ') {
            candidates(child, line, line.len() - left.len() + 1, source, env, out);
        } else if let Some(provider) = child.suggestion_provider() {
            let start = typed.to_lowercase();
            let fits = |c: &String| c.to_lowercase().starts_with(&start);
            match provider(source, typed) {
                Ok(found) => out.extend(found.into_iter().filter(fits).map(|c| (at, c))),
                Err(panic) => {
                    tracing::error!("a plugin panicked while it completed /{line}: {panic}");
                }
            }
        }
    }
}

// What argument parsing may use besides the source.
struct Env<'a> {
    server: &'a dyn Server,
    resolver: Option<&'a Resolver>,
}

// Matches the rest of a line against the children of a node and returns the executor reached.
fn walk(
    node: &CommandNode,
    rest: &str,
    source: &dyn CommandSource,
    env: &Env<'_>,
    args: &mut HashMap<String, ArgumentValue>,
) -> std::result::Result<Option<Exec>, CommandError> {
    let rest = rest.trim_start();
    if rest.is_empty() {
        return Ok(node.executor().cloned());
    }
    let mut denied = false;
    // Literals win over arguments.
    let mut order: Vec<&CommandNode> = node.children().iter().collect();
    order.sort_by_key(|c| !matches!(c.kind(), NodeKind::Literal(_)));
    for child in order {
        let before = args.clone();
        let attempt = match child.kind() {
            NodeKind::Literal(_) => {
                let word = rest.split(' ').next().unwrap_or("");
                child
                    .matches(word)
                    .then(|| (rest[word.len()..].to_owned(), None))
            }
            NodeKind::Argument { name, ty } => {
                parse(*ty, rest, source, env).map(|(v, left)| (left, Some((name.clone(), v))))
            }
        };
        let Some((left, value)) = attempt else {
            continue;
        };
        if !may_use(child, source) {
            denied = true;
            continue;
        }
        if let Some((name, v)) = value {
            args.insert(name, v);
        }
        match walk(child, &left, source, env, args)? {
            Some(exec) => return Ok(Some(exec)),
            None => *args = before,
        }
    }
    if denied {
        return Err(CommandError::permission());
    }
    Ok(None)
}

// True for arguments that may hold spaces.
fn spaced(ty: ArgumentType) -> bool {
    matches!(
        ty,
        ArgumentType::BlockPos | ArgumentType::Vec3 | ArgumentType::QuotableString
    )
}

fn word(s: &str) -> (&str, &str) {
    match s.find(' ') {
        Some(i) => (&s[..i], &s[i..]),
        None => (s, ""),
    }
}

fn coordinate(token: &str, base: f64) -> Option<f64> {
    match token.strip_prefix('~') {
        Some("") => Some(base),
        Some(off) => off.parse::<f64>().ok().map(|o| base + o),
        None => token.parse().ok(),
    }
}

// A selector with arguments may hold spaces inside its brackets and quotes.
fn entity_word(s: &str) -> (&str, &str) {
    let b = s.as_bytes();
    if b.len() < 3 || b[0] != b'@' || b[2] != b'[' {
        return word(s);
    }
    let mut quote = None;
    let mut escaped = false;
    for (i, c) in s.char_indices().skip(3) {
        match (quote, c) {
            (Some(_), _) if escaped => escaped = false,
            (Some(_), '\\') => escaped = true,
            (Some(q), c) if c == q => quote = None,
            (None, '"' | '\'') => quote = Some(c),
            (None, ']') => return (&s[..=i], &s[i + 1..]),
            _ => {}
        }
    }
    word(s)
}

fn parse(
    ty: ArgumentType,
    s: &str,
    source: &dyn CommandSource,
    env: &Env<'_>,
) -> Option<(ArgumentValue, String)> {
    let server = env.server;
    let (w, left) = word(s);
    let done = |v: ArgumentValue, l: &str| Some((v, l.to_owned()));
    match ty {
        ArgumentType::Bool => match w {
            "true" => done(ArgumentValue::Bool(true), left),
            "false" => done(ArgumentValue::Bool(false), left),
            _ => None,
        },
        ArgumentType::Integer { min, max } => {
            let v: i32 = w.parse().ok()?;
            (min.is_none_or(|m| v >= m) && max.is_none_or(|m| v <= m))
                .then(|| (ArgumentValue::Int(v), left.to_owned()))
        }
        ArgumentType::Long => done(ArgumentValue::Long(w.parse().ok()?), left),
        ArgumentType::Float => done(ArgumentValue::Float(w.parse().ok()?), left),
        ArgumentType::Double { min, max } => {
            let v: f64 = w.parse().ok().filter(|v: &f64| v.is_finite())?;
            (min.is_none_or(|m| v >= m) && max.is_none_or(|m| v <= m))
                .then(|| (ArgumentValue::Double(v), left.to_owned()))
        }
        ArgumentType::Word => {
            (!w.is_empty()).then(|| (ArgumentValue::String(w.into()), left.to_owned()))
        }
        ArgumentType::QuotableString => {
            if let Some(body) = s.strip_prefix('"') {
                let mut out = String::new();
                let mut chars = body.char_indices();
                while let Some((i, c)) = chars.next() {
                    match c {
                        '\\' => out.push(chars.next()?.1),
                        '"' => return done(ArgumentValue::String(out), &body[i + 1..]),
                        c => out.push(c),
                    }
                }
                None
            } else {
                (!w.is_empty()).then(|| (ArgumentValue::String(w.into()), left.to_owned()))
            }
        }
        ArgumentType::GreedyString | ArgumentType::Message => {
            done(ArgumentValue::String(s.to_owned()), "")
        }
        ArgumentType::Player
        | ArgumentType::Players
        | ArgumentType::Entity
        | ArgumentType::Entities => {
            let single = matches!(ty, ArgumentType::Player | ArgumentType::Entity);
            let players_only = matches!(ty, ArgumentType::Player | ArgumentType::Players);
            let (w, left) = entity_word(s);
            let resolved = env.resolver.map_or(Resolved::Unavailable, |r| {
                r(w, source, players_only, single)
            });
            match resolved {
                Resolved::Found(found) if players_only => {
                    let players = found
                        .iter()
                        .filter_map(|e| server.player(e.uuid()))
                        .collect();
                    return done(ArgumentValue::Players(players), left);
                }
                Resolved::Found(found) => return done(ArgumentValue::Entities(found), left),
                Resolved::Failed => return None,
                // Plain names and bare selectors still work off the main window.
                Resolved::Unavailable => {}
            }
            let value = match select(w, source, server)? {
                Picked::Players(p) if single && p.len() != 1 => return None,
                Picked::Entities(e) if single && e.len() != 1 => return None,
                Picked::Players(p)
                    if matches!(ty, ArgumentType::Entity | ArgumentType::Entities) =>
                {
                    ArgumentValue::Entities(p.iter().map(PlayerHandle::entity).collect())
                }
                Picked::Players(p) => ArgumentValue::Players(p),
                // A selector of any entity is refused where only players fit.
                Picked::Entities(_)
                    if matches!(ty, ArgumentType::Player | ArgumentType::Players) =>
                {
                    return None;
                }
                Picked::Entities(e) => ArgumentValue::Entities(e),
            };
            done(value, left)
        }
        ArgumentType::BlockPos | ArgumentType::Vec3 => {
            let base = source
                .location()
                .map_or(Vec3::new(0.0, 0.0, 0.0), |l| l.position);
            let (a, l1) = word(s);
            let (b, l2) = word(l1.trim_start());
            let (c, l3) = word(l2.trim_start());
            let (x, y, z) = (
                coordinate(a, base.x)?,
                coordinate(b, base.y)?,
                coordinate(c, base.z)?,
            );
            if ty == ArgumentType::Vec3 {
                done(ArgumentValue::Vec3(Vec3::new(x, y, z)), l3)
            } else {
                let p = BlockPos::new(x.floor() as i32, y.floor() as i32, z.floor() as i32);
                done(ArgumentValue::BlockPos(p), l3)
            }
        }
        ArgumentType::World => {
            let name = if w.contains(':') {
                w.to_owned()
            } else {
                format!("minecraft:{w}")
            };
            let world = server.world_by_key(&Key::parse(&name).ok()?)?;
            done(ArgumentValue::World(world.id()), left)
        }
    }
}

enum Picked {
    Players(Vec<PlayerHandle>),
    Entities(Vec<EntityHandle>),
}

fn all_entities(server: &dyn Server) -> Vec<EntityHandle> {
    server
        .worlds()
        .iter()
        .flat_map(|w| w.entities_near(Vec3::new(0.0, 0.0, 0.0), f64::INFINITY))
        .collect()
}

// Resolves a selector without arguments, a player name or a UUID.
fn select(w: &str, source: &dyn CommandSource, server: &dyn Server) -> Option<Picked> {
    // Selectors sort from the source.
    let origin = source
        .location()
        .or_else(|| {
            server
                .world(magnetite_api::world::WorldId::from_raw(0))
                .map(|w| w.spawn_location())
        })
        .map_or(Vec3::new(0.0, 0.0, 0.0), |l| l.position);
    let dist = |p: &PlayerHandle| {
        p.location()
            .map_or(f64::MAX, |l| l.position.distance_squared(origin))
    };
    let picked = match w {
        "@a" => Picked::Players(server.online_players()),
        "@s" => Picked::Players(vec![source.player()?]),
        "@p" => {
            let all = server.online_players();
            let p = all.into_iter().min_by(|a, b| dist(a).total_cmp(&dist(b)))?;
            Picked::Players(vec![p])
        }
        "@r" => {
            use std::hash::{BuildHasher, Hasher};
            let all = server.online_players();
            if all.is_empty() {
                return None;
            }
            let roll = std::collections::hash_map::RandomState::new()
                .build_hasher()
                .finish();
            let p = all[(roll % all.len() as u64) as usize].clone();
            Picked::Players(vec![p])
        }
        "@e" => Picked::Entities(all_entities(server)),
        name => match magnetite_api::Uuid::parse_str(name) {
            Ok(uuid) => match server.player(uuid) {
                Some(p) => Picked::Players(vec![p]),
                None => {
                    let e = all_entities(server)
                        .into_iter()
                        .find(|e| e.uuid() == uuid)?;
                    Picked::Entities(vec![e])
                }
            },
            Err(_) => Picked::Players(vec![server.player_by_name(name)?]),
        },
    };
    let empty = match &picked {
        Picked::Players(p) => p.is_empty(),
        Picked::Entities(e) => e.is_empty(),
    };
    (!empty).then_some(picked)
}

#[cfg(test)]
mod tests {
    use super::entity_word;

    #[test]
    fn selector_words_keep_their_brackets() {
        assert_eq!(entity_word("Bob rest"), ("Bob", " rest"));
        assert_eq!(entity_word("@e rest"), ("@e", " rest"));
        assert_eq!(
            entity_word("@e[type=pig, limit=1] rest"),
            ("@e[type=pig, limit=1]", " rest")
        );
        assert_eq!(
            entity_word("@e[name=\"a ] b\",tag=x]"),
            ("@e[name=\"a ] b\",tag=x]", "")
        );
        assert_eq!(entity_word("@e[type=pig"), ("@e[type=pig", ""));
    }
}
