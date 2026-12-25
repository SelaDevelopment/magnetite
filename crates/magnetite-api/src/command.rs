use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use crate::entity::{EntityHandle, PlayerHandle};
use crate::error::{Ran, Result};
use crate::guard::{Held, guard};
use crate::plugin::PluginId;
use crate::server::Server;
use crate::text::Component;
use crate::world::{BlockPos, Location, Vec3, WorldId};

/// Return value of a command that succeeded once.
pub const SINGLE_SUCCESS: i32 = 1;

/// Result of running a command. The number is the Brigadier success count.
pub type CommandResult = std::result::Result<i32, CommandError>;

/// Kind of command failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CommandErrorKind {
    /// The input did not parse.
    Syntax,
    /// The source lacks permission.
    Permission,
    /// The command ran and failed.
    Execution,
}

/// A command failure shown to the source.
#[derive(Debug, Clone, PartialEq)]
pub struct CommandError {
    kind: CommandErrorKind,
    message: Box<Component>,
}

impl CommandError {
    /// An execution failure with a message.
    pub fn new(message: impl Into<Component>) -> Self {
        Self {
            kind: CommandErrorKind::Execution,
            message: Box::new(message.into()),
        }
    }

    /// A syntax failure with a message.
    pub fn syntax(message: impl Into<Component>) -> Self {
        Self {
            kind: CommandErrorKind::Syntax,
            message: Box::new(message.into()),
        }
    }

    /// The standard permission failure.
    pub fn permission() -> Self {
        Self {
            kind: CommandErrorKind::Permission,
            message: Box::new(Component::text(
                "You do not have permission to use this command.",
            )),
        }
    }

    /// Failure kind.
    pub fn kind(&self) -> CommandErrorKind {
        self.kind
    }

    /// Message for the source.
    pub fn message(&self) -> &Component {
        &self.message
    }
}

impl fmt::Display for CommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message.plain_text())
    }
}

impl std::error::Error for CommandError {}

/// Type of a command argument. Maps to a vanilla argument parser.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ArgumentType {
    /// True or false.
    Bool,
    /// 32 bit integer with optional bounds.
    Integer {
        /// Lower bound.
        min: Option<i32>,
        /// Upper bound.
        max: Option<i32>,
    },
    /// 64 bit integer.
    Long,
    /// 32 bit float.
    Float,
    /// 64 bit float with optional bounds.
    Double {
        /// Lower bound.
        min: Option<f64>,
        /// Upper bound.
        max: Option<f64>,
    },
    /// One word without spaces.
    Word,
    /// One word.
    QuotableString,
    /// The rest of the input.
    GreedyString,
    /// One player by name or selector.
    Player,
    /// Players by name or selector.
    Players,
    /// Exactly one entity.
    Entity,
    /// Any number of entities.
    Entities,
    /// Block coordinates, relative or absolute.
    BlockPos,
    /// Exact coordinates as three doubles.
    Vec3,
    /// A dimension by key.
    World,
    /// A chat message that may contain selectors.
    Message,
}

impl ArgumentType {
    /// Unbounded integer.
    pub const INTEGER: ArgumentType = ArgumentType::Integer {
        min: None,
        max: None,
    };
    /// Unbounded double.
    pub const DOUBLE: ArgumentType = ArgumentType::Double {
        min: None,
        max: None,
    };

    /// Key of the vanilla parser in the argument type registry.
    pub const fn parser_key(&self) -> &'static str {
        match self {
            ArgumentType::Bool => "minecraft:bool",
            ArgumentType::Integer { .. } => "minecraft:integer",
            ArgumentType::Long => "minecraft:long",
            ArgumentType::Float => "minecraft:float",
            ArgumentType::Double { .. } => "minecraft:double",
            ArgumentType::Word => "minecraft:word",
            ArgumentType::QuotableString => "minecraft:quoted_string",
            ArgumentType::GreedyString => "minecraft:greedy_string",
            ArgumentType::Player
            | ArgumentType::Players
            | ArgumentType::Entity
            | ArgumentType::Entities => "minecraft:entity",
            ArgumentType::BlockPos => "minecraft:block_pos",
            ArgumentType::Vec3 => "minecraft:vec3",
            ArgumentType::World => "minecraft:dimension",
            ArgumentType::Message => "minecraft:message",
        }
    }
}

/// A parsed argument value.
#[derive(Debug, Clone)]
pub enum ArgumentValue {
    /// Value of a Bool argument.
    Bool(bool),
    /// Value of an Integer argument.
    Int(i32),
    /// Value of a Long argument.
    Long(i64),
    /// Value of a Float argument.
    Float(f32),
    /// Value of a Double argument.
    Double(f64),
    /// Any string type or a message.
    String(String),
    /// Resolved players.
    Players(Vec<PlayerHandle>),
    /// Resolved entities.
    Entities(Vec<EntityHandle>),
    /// Block coordinates.
    BlockPos(BlockPos),
    /// Exact coordinates.
    Vec3(Vec3),
    /// A world.
    World(WorldId),
}

/// Who runs a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SourceKind {
    /// A player.
    Player,
    /// The server console.
    Console,
    /// A command block or minecart.
    CommandBlock,
    /// The RCON console.
    Remote,
    /// A source a plugin made.
    Plugin,
}

/// The sender of a command. Implemented by the server.
pub trait CommandSource: Send + Sync {
    /// Display name.
    fn name(&self) -> &str;

    /// What kind of sender this is.
    fn kind(&self) -> SourceKind;

    /// The player.
    fn player(&self) -> Option<PlayerHandle>;

    /// Where the command runs.
    fn location(&self) -> Option<Location>;

    /// Checks a permission.
    fn has_permission(&self, permission: &str) -> bool;

    /// Sends feedback.
    fn send_message(&self, message: Component);
}

// A sender of a plugin. What panics in it gives an empty answer.
struct Guarded<'a>(&'a dyn CommandSource);

impl CommandSource for Guarded<'_> {
    fn name(&self) -> &str {
        guard(|| self.0.name()).unwrap_or_default()
    }

    fn kind(&self) -> SourceKind {
        guard(|| self.0.kind()).unwrap_or(SourceKind::Plugin)
    }

    fn player(&self) -> Option<PlayerHandle> {
        guard(|| self.0.player()).unwrap_or_default()
    }

    fn location(&self) -> Option<Location> {
        guard(|| self.0.location()).unwrap_or_default()
    }

    fn has_permission(&self, permission: &str) -> bool {
        guard(|| self.0.has_permission(permission)).unwrap_or_default()
    }

    fn send_message(&self, message: Component) {
        let _ = guard(|| self.0.send_message(message));
    }
}

/// Command body.
pub type Executor = Arc<dyn Fn(&CommandContext<'_>) -> Ran<CommandResult> + Send + Sync>;

/// Extra check on who may use a node.
pub type Requirement = Arc<dyn Fn(&dyn CommandSource) -> Ran<bool> + Send + Sync>;

/// Tab completion for an argument. Gets the typed text of the argument and returns candidates.
pub type SuggestionProvider =
    Arc<dyn Fn(&dyn CommandSource, &str) -> Ran<Vec<String>> + Send + Sync>;

/// Literal word or typed argument.
#[derive(Debug, Clone, PartialEq)]
pub enum NodeKind {
    /// A fixed word.
    Literal(String),
    /// A typed argument.
    Argument {
        /// Argument name.
        name: String,
        /// Argument type.
        ty: ArgumentType,
    },
}

/// One node of a command tree.
#[derive(Clone)]
pub struct CommandNode {
    kind: NodeKind,
    children: Vec<CommandNode>,
    executor: Option<Executor>,
    permission: Option<String>,
    requirement: Option<Requirement>,
    suggestions: Option<SuggestionProvider>,
    description: Option<String>,
    aliases: Vec<String>,
}

/// Starts a literal node.
pub fn literal(name: impl Into<String>) -> CommandNode {
    CommandNode::new(NodeKind::Literal(name.into()))
}

/// Starts an argument node.
pub fn argument(name: impl Into<String>, ty: ArgumentType) -> CommandNode {
    CommandNode::new(NodeKind::Argument {
        name: name.into(),
        ty,
    })
}

impl CommandNode {
    fn new(kind: NodeKind) -> Self {
        Self {
            kind,
            children: Vec::new(),
            executor: None,
            permission: None,
            requirement: None,
            suggestions: None,
            description: None,
            aliases: Vec::new(),
        }
    }

    /// Adds a child node.
    pub fn then(mut self, child: CommandNode) -> Self {
        self.children.push(child);
        self
    }

    /// Makes this node executable.
    pub fn executes(
        mut self,
        executor: impl Fn(&CommandContext<'_>) -> CommandResult + Send + Sync + 'static,
    ) -> Self {
        let executor = Held::new(executor);
        self.executor = Some(Arc::new(move |cx| guard(|| executor.get()(cx))));
        self
    }

    /// Requires a permission to see and use this node.
    pub fn requires_permission(mut self, permission: impl Into<String>) -> Self {
        self.permission = Some(permission.into());
        self
    }

    /// Adds a custom check to see and use this node.
    pub fn requires(
        mut self,
        check: impl Fn(&dyn CommandSource) -> bool + Send + Sync + 'static,
    ) -> Self {
        let check = Held::new(check);
        self.requirement = Some(Arc::new(move |source| guard(|| check.get()(source))));
        self
    }

    /// Sets tab completion. The server keeps the candidates that start with the typed text.
    pub fn suggests(
        mut self,
        provider: impl Fn(&dyn CommandSource, &str) -> Vec<String> + Send + Sync + 'static,
    ) -> Self {
        let provider = Held::new(provider);
        self.suggestions = Some(Arc::new(move |source, typed| {
            guard(|| provider.get()(source, typed))
        }));
        self
    }

    /// Sets the text the help command shows. Used on root nodes.
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Adds another word for a literal node.
    pub fn alias(mut self, alias: impl Into<String>) -> Self {
        self.aliases.push(alias.into());
        self
    }

    /// Node kind.
    pub fn kind(&self) -> &NodeKind {
        &self.kind
    }

    /// Literal word or argument name.
    pub fn name(&self) -> &str {
        match &self.kind {
            NodeKind::Literal(name) | NodeKind::Argument { name, .. } => name,
        }
    }

    /// True if a word is the literal word or an alias of this node.
    pub fn matches(&self, word: &str) -> bool {
        matches!(&self.kind, NodeKind::Literal(n) if n == word || self.aliases.iter().any(|a| a == word))
    }

    /// Child nodes.
    pub fn children(&self) -> &[CommandNode] {
        &self.children
    }

    /// Child with a name.
    pub fn child(&self, name: &str) -> Option<&CommandNode> {
        self.children.iter().find(|c| c.name() == name)
    }

    /// The executor.
    pub fn executor(&self) -> Option<&Executor> {
        self.executor.as_ref()
    }

    /// The suggestion provider.
    pub fn suggestion_provider(&self) -> Option<&SuggestionProvider> {
        self.suggestions.as_ref()
    }

    /// Required permission.
    pub fn permission(&self) -> Option<&str> {
        self.permission.as_deref()
    }

    /// Help description.
    pub fn help(&self) -> Option<&str> {
        self.description.as_deref()
    }

    /// Other words that match this node.
    pub fn aliases(&self) -> &[String] {
        &self.aliases
    }

    /// True if this node has an executor.
    pub fn is_executable(&self) -> bool {
        self.executor.is_some()
    }

    /// True if the source passes the permission and the custom check. A check that panics refuses.
    pub fn can_use(&self, source: &dyn CommandSource) -> bool {
        self.check(source).unwrap_or(false)
    }

    /// Gives the answer of can_use or the panic of the custom check.
    pub fn check(&self, source: &dyn CommandSource) -> Ran<bool> {
        let permission = self.permission.as_deref();
        let allowed = permission.is_none_or(|p| source.has_permission(p));
        match &self.requirement {
            Some(check) if allowed => check(source),
            _ => Ok(allowed),
        }
    }

    fn token(&self) -> String {
        match &self.kind {
            NodeKind::Literal(name) => name.clone(),
            NodeKind::Argument { name, .. } => format!("<{name}>"),
        }
    }

    /// Brigadier style usage string for this node and its children.
    pub fn usage(&self) -> String {
        let mut out = self.token();
        match self.children.as_slice() {
            [] => {}
            [only] => {
                let inner = only.usage();
                if self.is_executable() {
                    out.push_str(&format!(" [{inner}]"));
                } else {
                    out.push(' ');
                    out.push_str(&inner);
                }
            }
            many => {
                let tokens: Vec<String> = many.iter().map(CommandNode::token).collect();
                let (open, close) = if self.is_executable() {
                    ('[', ']')
                } else {
                    ('(', ')')
                };
                out.push_str(&format!(" {open}{}{close}", tokens.join("|")));
            }
        }
        out
    }
}

impl fmt::Debug for CommandNode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CommandNode")
            .field("kind", &self.kind)
            .field("children", &self.children)
            .field("executable", &self.is_executable())
            .field("permission", &self.permission)
            .finish_non_exhaustive()
    }
}

/// Context passed to an executor.
pub struct CommandContext<'a> {
    source: &'a dyn CommandSource,
    server: &'a dyn Server,
    input: &'a str,
    args: HashMap<String, ArgumentValue>,
}

impl<'a> CommandContext<'a> {
    /// Creates a context. Used by the server.
    pub fn new(
        source: &'a dyn CommandSource,
        server: &'a dyn Server,
        input: &'a str,
        args: HashMap<String, ArgumentValue>,
    ) -> Self {
        Self {
            source,
            server,
            input,
            args,
        }
    }

    /// The sender.
    pub fn source(&self) -> &'a dyn CommandSource {
        self.source
    }

    /// The server.
    pub fn server(&self) -> &'a dyn Server {
        self.server
    }

    /// Full input line without the leading slash.
    pub fn input(&self) -> &'a str {
        self.input
    }

    /// Raw parsed argument.
    pub fn argument(&self, name: &str) -> Option<&ArgumentValue> {
        self.args.get(name)
    }

    fn missing(name: &str) -> CommandError {
        CommandError::syntax(format!("missing or mistyped argument {name}"))
    }

    /// Boolean argument.
    pub fn get_bool(&self, name: &str) -> std::result::Result<bool, CommandError> {
        match self.argument(name) {
            Some(ArgumentValue::Bool(v)) => Ok(*v),
            _ => Err(Self::missing(name)),
        }
    }

    /// Integer argument.
    pub fn get_int(&self, name: &str) -> std::result::Result<i32, CommandError> {
        match self.argument(name) {
            Some(ArgumentValue::Int(v)) => Ok(*v),
            _ => Err(Self::missing(name)),
        }
    }

    /// Long argument.
    pub fn get_long(&self, name: &str) -> std::result::Result<i64, CommandError> {
        match self.argument(name) {
            Some(ArgumentValue::Long(v)) => Ok(*v),
            _ => Err(Self::missing(name)),
        }
    }

    /// Double argument. Accepts float values too.
    pub fn get_double(&self, name: &str) -> std::result::Result<f64, CommandError> {
        match self.argument(name) {
            Some(ArgumentValue::Double(v)) => Ok(*v),
            Some(ArgumentValue::Float(v)) => Ok(f64::from(*v)),
            _ => Err(Self::missing(name)),
        }
    }

    /// String or message argument.
    pub fn get_string(&self, name: &str) -> std::result::Result<&str, CommandError> {
        match self.argument(name) {
            Some(ArgumentValue::String(v)) => Ok(v),
            _ => Err(Self::missing(name)),
        }
    }

    /// Player or players argument.
    pub fn get_players(&self, name: &str) -> std::result::Result<&[PlayerHandle], CommandError> {
        match self.argument(name) {
            Some(ArgumentValue::Players(v)) => Ok(v),
            _ => Err(Self::missing(name)),
        }
    }

    /// Entity or entities argument.
    pub fn get_entities(&self, name: &str) -> std::result::Result<&[EntityHandle], CommandError> {
        match self.argument(name) {
            Some(ArgumentValue::Entities(v)) => Ok(v),
            _ => Err(Self::missing(name)),
        }
    }

    /// Block position argument.
    pub fn get_block_pos(&self, name: &str) -> std::result::Result<BlockPos, CommandError> {
        match self.argument(name) {
            Some(ArgumentValue::BlockPos(v)) => Ok(*v),
            _ => Err(Self::missing(name)),
        }
    }

    /// Exact position argument.
    pub fn get_vec3(&self, name: &str) -> std::result::Result<Vec3, CommandError> {
        match self.argument(name) {
            Some(ArgumentValue::Vec3(v)) => Ok(*v),
            _ => Err(Self::missing(name)),
        }
    }

    /// World argument.
    pub fn get_world(&self, name: &str) -> std::result::Result<WorldId, CommandError> {
        match self.argument(name) {
            Some(ArgumentValue::World(v)) => Ok(*v),
            _ => Err(Self::missing(name)),
        }
    }

    /// The sending player.
    pub fn player(&self) -> std::result::Result<PlayerHandle, CommandError> {
        self.source
            .player()
            .ok_or_else(|| CommandError::new("Only players can use this command."))
    }
}

/// Command registration and dispatch. Implemented by the server.
pub trait CommandRegistry: Send + Sync {
    /// Registers a root node under its name and under the plugin prefixed name.
    fn register(&self, plugin: PluginId, command: CommandNode) -> Result<()>;

    /// Removes a command the plugin registered. Returns false if it was not found.
    fn unregister(&self, plugin: PluginId, name: &str) -> bool;

    /// Runs a line that a plugin dispatches.
    fn run(&self, source: &dyn CommandSource, line: &str) -> CommandResult;
}

impl dyn CommandRegistry + '_ {
    /// Runs a line of a native plugin command as a source.
    pub fn dispatch(&self, source: &dyn CommandSource, line: &str) -> CommandResult {
        self.run(&Guarded(source), line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Console;

    impl CommandSource for Console {
        fn name(&self) -> &str {
            "CONSOLE"
        }
        fn kind(&self) -> SourceKind {
            SourceKind::Console
        }
        fn player(&self) -> Option<PlayerHandle> {
            None
        }
        fn location(&self) -> Option<Location> {
            None
        }
        fn has_permission(&self, permission: &str) -> bool {
            permission.starts_with("demo.")
        }
        fn send_message(&self, _message: Component) {}
    }

    fn home() -> CommandNode {
        literal("home")
            .description("Teleport home")
            .requires_permission("demo.home")
            .executes(|_| Ok(SINGLE_SUCCESS))
            .then(literal("set").executes(|_| Ok(SINGLE_SUCCESS)))
            .then(argument("name", ArgumentType::Word).executes(|_| Ok(SINGLE_SUCCESS)))
    }

    #[test]
    fn usage_matches_brigadier_style() {
        assert_eq!(home().usage(), "home [set|<name>]");
        let tp = literal("tp").then(
            argument("target", ArgumentType::Player).then(argument("to", ArgumentType::Vec3)),
        );
        assert_eq!(tp.usage(), "tp <target> <to>");
        let give = literal("give").then(literal("a")).then(literal("b"));
        assert_eq!(give.usage(), "give (a|b)");
    }

    #[test]
    fn permissions_and_lookup() {
        let node = home();
        assert!(node.can_use(&Console));
        assert!(
            !literal("op")
                .requires_permission("minecraft.op")
                .can_use(&Console)
        );
        assert!(
            !literal("x")
                .requires(|s| s.kind() == SourceKind::Player)
                .can_use(&Console)
        );
        assert_eq!(
            node.child("name").map(|c| c.kind().clone()),
            Some(NodeKind::Argument {
                name: "name".into(),
                ty: ArgumentType::Word
            })
        );
        assert_eq!(ArgumentType::INTEGER.parser_key(), "minecraft:integer");
    }

    #[test]
    fn context_getters_check_types() {
        let mut args = HashMap::new();
        args.insert("n".to_owned(), ArgumentValue::Int(4));
        args.insert("f".to_owned(), ArgumentValue::Float(1.5));
        let server = crate::test_support::NullServer;
        let cx = CommandContext::new(&Console, &server, "demo 4", args);
        assert_eq!(cx.get_int("n").unwrap(), 4);
        assert_eq!(cx.get_double("f").unwrap(), 1.5);
        assert_eq!(
            cx.get_string("n").unwrap_err().kind(),
            CommandErrorKind::Syntax
        );
        assert!(cx.player().is_err());
    }

    #[test]
    fn panics_of_a_command_are_handed_to_the_server() {
        let node = argument("x", ArgumentType::Word)
            .requires(|_| panic!("check"))
            .suggests(|_, _| panic!("words"))
            .executes(|_| panic!("body"));
        let server = crate::test_support::NullServer;
        let cx = CommandContext::new(&Console, &server, "x", HashMap::new());
        let message = |panic: crate::Panicked| panic.0;
        let run = node.executor().unwrap()(&cx);
        assert_eq!(run.map_err(message), Err("body".into()));
        let words = node.suggestion_provider().unwrap()(&Console, "");
        assert_eq!(words.map_err(message), Err("words".into()));
        assert_eq!(node.check(&Console).map_err(message), Err("check".into()));
        assert!(!node.can_use(&Console));
    }

    #[test]
    fn a_source_that_panics_gives_empty_answers() {
        struct Broken;
        impl CommandSource for Broken {
            fn name(&self) -> &str {
                panic!("name")
            }
            fn kind(&self) -> SourceKind {
                panic!("kind")
            }
            fn player(&self) -> Option<PlayerHandle> {
                panic!("player")
            }
            fn location(&self) -> Option<Location> {
                panic!("location")
            }
            fn has_permission(&self, _permission: &str) -> bool {
                panic!("permission")
            }
            fn send_message(&self, _message: Component) {
                panic!("message")
            }
        }
        struct Asks;
        impl CommandRegistry for Asks {
            fn register(&self, _plugin: PluginId, _command: CommandNode) -> Result<()> {
                Ok(())
            }
            fn unregister(&self, _plugin: PluginId, _name: &str) -> bool {
                false
            }
            fn run(&self, source: &dyn CommandSource, _line: &str) -> CommandResult {
                assert_eq!((source.name(), source.kind()), ("", SourceKind::Plugin));
                assert!(source.player().is_none() && source.location().is_none());
                assert!(!source.has_permission("any"));
                source.send_message(Component::text("hello"));
                Ok(SINGLE_SUCCESS)
            }
        }
        let registry: &dyn CommandRegistry = &Asks;
        assert_eq!(registry.dispatch(&Broken, "x"), Ok(SINGLE_SUCCESS));
    }
}
