use crate::args;
use crate::cond::{self, BlockPred};
use crate::data;
use crate::dispatch::{CommandError, Ctx, Dispatcher, own_name};
use crate::function::Function;
use crate::lang::{render, text, tr};
use crate::nbtpath::NbtPath;
use crate::scoreboard::Holder;
use crate::selector::{Selector, Source, Target};
use crate::server::{Scene, Server};
use crate::tree::Tree;
use crate::util::num;
use crate::walk::Walk;
use magnetite_nbt::{Compound, Tag};
use magnetite_text::{Component, NamedColor};
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Arc;

/// Reports the result of a command to whoever wants it.
pub type Callback = Rc<dyn Fn(&mut dyn Server, bool, i32)>;

fn chain(a: Option<Callback>, b: Option<Callback>) -> Option<Callback> {
    match (a, b) {
        (None, b) => b,
        (a, None) => a,
        (Some(a), Some(b)) => Some(Rc::new(move |s, ok, v| {
            a(s, ok, v);
            b(s, ok, v);
        })),
    }
}

/// Who gets the messages of a command.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Receiver {
    /// The source itself.
    #[default]
    Runner,
    /// The console that ran it as someone else.
    Console,
    /// The player who ran it as someone else.
    Player(i32),
}

/// Per command extras of the source that the plain source does not have.
#[derive(Clone)]
pub struct Env {
    /// Dimension id.
    pub dim: Rc<str>,
    /// Whether the anchor is the eyes.
    pub eyes: bool,
    /// Whether feedback is suppressed.
    pub silent: bool,
    /// Function trace of the debug command that gets the output instead of the source.
    pub trace: Option<Rc<std::cell::RefCell<Tracer>>>,
    /// Output of the command block that runs the command.
    pub block: Option<Rc<std::cell::RefCell<BlockOutput>>>,
    /// Who gets the messages.
    pub to: Receiver,
}

impl Env {
    /// The player who gets the messages of a source. None is the console.
    pub fn receiver(&self, src: &Source) -> Option<i32> {
        match self.to {
            Receiver::Runner => src.player,
            Receiver::Console => None,
            Receiver::Player(id) => Some(id),
        }
    }
}

/// What a command block keeps of the messages of its commands.
#[derive(Debug, Default)]
pub struct BlockOutput {
    /// The block keeps messages and may tell operators. Otherwise nothing goes out.
    pub track: bool,
    /// The last message with its time.
    pub last: Option<Component>,
    /// Messages kept so far.
    pub count: u32,
    /// Hours, minutes and seconds of the local time of the server.
    pub clock: Option<fn() -> [u32; 3]>,
}

impl BlockOutput {
    /// Keeps a message with the time of day.
    pub fn record(&mut self, msg: Component) {
        if !self.track {
            return;
        }
        let [h, m, s] = self.clock.map_or_else(
            || {
                let secs = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs())
                    % 86_400;
                [
                    (secs / 3600) as u32,
                    (secs % 3600 / 60) as u32,
                    (secs % 60) as u32,
                ]
            },
            |f| f(),
        );
        let stamp = format!("[{h:02}:{m:02}:{s:02}] ");
        self.last = Some(text(stamp).append(msg));
        self.count += 1;
    }
}

/// The function trace of the debug command.
#[derive(Default)]
pub struct Tracer {
    /// Text written so far.
    pub out: String,
    last: u32,
    waiting: bool,
}

impl Tracer {
    fn indent(&mut self, v: u32) {
        for _ in 0..=v {
            self.out.push_str("    ");
        }
    }

    fn new_line(&mut self) {
        if self.waiting {
            self.out.push('\n');
            self.waiting = false;
        }
    }

    fn command(&mut self, depth: u32, cmd: &str) {
        self.new_line();
        self.indent(depth);
        self.last = depth;
        self.out.push_str(&format!("[C] {cmd}"));
        self.waiting = true;
    }

    fn ret(&mut self, depth: u32, cmd: &str, result: i32) {
        if self.waiting {
            self.out.push_str(&format!(" -> {result}\n"));
            self.waiting = false;
        } else {
            self.indent(depth);
            self.last = depth;
            self.out.push_str(&format!("[R = {result}] {cmd}\n"));
        }
    }

    fn call(&mut self, depth: u32, id: &str, size: usize) {
        self.new_line();
        self.indent(depth);
        self.last = depth;
        self.out.push_str(&format!("[F] {id} size={size}\n"));
    }

    fn error(&mut self, msg: &str) {
        self.new_line();
        self.last += 1;
        self.indent(self.last);
        self.out.push_str(&format!("[E] {msg}"));
    }

    /// A message the traced commands sent.
    pub fn message(&mut self, msg: &str) {
        self.new_line();
        self.indent(self.last + 1);
        self.out.push_str(&format!("[M] {msg}\n"));
    }
}

impl Default for Env {
    fn default() -> Self {
        Self {
            dim: Rc::from("minecraft:overworld"),
            eyes: false,
            silent: false,
            trace: None,
            block: None,
            to: Receiver::Runner,
        }
    }
}

/// A command source with its context.
#[derive(Clone)]
pub struct ExecSource {
    /// Entity or console, position, rotation and level.
    pub src: Source,
    /// Dimension, anchor and silent flag.
    pub env: Env,
    /// Result callback.
    pub cb: Option<Callback>,
}

impl ExecSource {
    /// A source from a plain one.
    pub fn new(src: Source) -> Self {
        Self {
            src,
            env: Env::default(),
            cb: None,
        }
    }

    fn with_entity(&self, t: &Target) -> ExecSource {
        let mut s = self.clone();
        if s.env.to == Receiver::Runner && s.src.player != Some(t.id) {
            s.env.to = s.src.player.map_or(Receiver::Console, Receiver::Player);
        }
        s.src.player = Some(t.id);
        s.src.name = t.name.clone();
        s.src.uuid = Some(t.uuid);
        s
    }
}

/// A command line matched against a tree.
pub struct Parsed {
    /// The whole input.
    pub input: Rc<str>,
    /// Matched steps.
    pub walk: Walk,
    /// Permission level of the tree.
    pub level: u8,
}

impl Parsed {
    fn lit<'t>(&self, tree: &'t Tree, i: usize) -> &'t str {
        match self.walk.steps.get(i).map(|s| &tree.nodes[s.node].kind) {
            Some(magnetite_protocol::types::command::CommandNodeKind::Literal(l)) => l,
            _ => "",
        }
    }

    fn text(&self, i: usize) -> &str {
        self.walk
            .steps
            .get(i)
            .map_or("", |s| &self.input[s.start..s.end])
    }

    fn sub(&self, from: usize) -> Rc<Parsed> {
        Rc::new(Parsed {
            input: self.input.clone(),
            walk: Walk {
                steps: self.walk.steps[from..].to_vec(),
                end: self.walk.end,
                consumed: true,
                executable: true,
                errors: Vec::new(),
            },
            level: self.level,
        })
    }
}

struct Frame {
    depth: u32,
    ret: Option<Callback>,
    discard_to: u32,
}

#[derive(Clone, Copy)]
struct Mods {
    forked: bool,
    ret: bool,
}

type Task = Box<dyn FnOnce(&mut Runner, &Rc<Frame>)>;
type Lines = Rc<Vec<(String, Arc<Walk>)>>;

enum Action {
    Build {
        cmd: Rc<Parsed>,
        from: usize,
        mods: Mods,
        original: ExecSource,
        sources: Vec<ExecSource>,
    },
    Exec {
        cmd: Rc<Parsed>,
        from: usize,
        source: ExecSource,
        forked: bool,
    },
    Call {
        id: Rc<str>,
        lines: Rc<Vec<(String, Arc<Walk>)>>,
        cb: Option<Callback>,
        parent: bool,
        sender: ExecSource,
    },
    // The lines of a function from one on.
    Lines {
        lines: Rc<Vec<(String, Arc<Walk>)>>,
        at: usize,
        sender: ExecSource,
    },
    Unbound {
        cmd: Rc<Parsed>,
        sender: ExecSource,
    },
    Fallthrough,
    Isolated {
        cb: Option<Callback>,
        task: Task,
    },
    Task(Task),
}

struct Entry {
    frame: Rc<Frame>,
    action: Action,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Run,
    As,
    At,
    Store,
    Positioned,
    Rotated,
    Facing,
    Align,
    Anchored,
    In,
    Summon,
    On,
    Cond,
}

struct Stage {
    kind: Kind,
    end: usize,
}

enum Outcome {
    Bool(bool),
    Count(i32),
    Blocks(Option<i32>),
}

/// Runs command chains with vanilla fork, redirect, return and function semantics.
pub struct Runner<'a> {
    d: &'a Dispatcher,
    server: &'a mut dyn Server,
    queue: VecDeque<Entry>,
    new_top: Vec<Entry>,
    quota: i64,
    fork_limit: i64,
}

fn err(key: &str) -> CommandError {
    tr(key, vec![]).into()
}

impl<'a> Runner<'a> {
    /// A runner over the server.
    pub fn new(d: &'a Dispatcher, server: &'a mut dyn Server) -> Self {
        let rules = &server.cmd().rules;
        let quota = rules.int(crate::rules::id::MAX_COMMAND_SEQUENCE_LENGTH) as i64;
        let fork_limit = rules.int(crate::rules::id::MAX_COMMAND_FORKS) as i64;
        Self {
            d,
            server,
            queue: VecDeque::new(),
            new_top: Vec::new(),
            quota,
            fork_limit,
        }
    }

    fn queue_next(&mut self, frame: &Rc<Frame>, action: Action) {
        self.new_top.push(Entry {
            frame: frame.clone(),
            action,
        });
    }

    fn push_new(&mut self) {
        for e in self.new_top.drain(..).rev() {
            self.queue.push_front(e);
        }
    }

    fn discard(&mut self, depth: u32) {
        while self.queue.front().is_some_and(|e| e.frame.depth >= depth) {
            self.queue.pop_front();
        }
    }

    fn top_frame(ret: Option<Callback>) -> Rc<Frame> {
        Rc::new(Frame {
            depth: 0,
            ret,
            discard_to: 0,
        })
    }

    /// Runs a parsed command from a source to completion.
    pub fn run_command(&mut self, cmd: Rc<Parsed>, source: ExecSource) {
        let frame = Self::top_frame(source.cb.clone());
        self.queue_next(
            &frame,
            Action::Build {
                cmd,
                from: 0,
                mods: Mods {
                    forked: false,
                    ret: false,
                },
                original: source.clone(),
                sources: vec![source],
            },
        );
        self.run();
    }

    /// Runs lines of a function for a source.
    pub fn run_lines(&mut self, lines: Vec<(String, Arc<Walk>)>, source: ExecSource) {
        let frame = Self::top_frame(source.cb.clone());
        let cb = source.cb.clone();
        self.queue_next(
            &frame,
            Action::Call {
                id: Rc::from(""),
                lines: Rc::new(lines),
                cb,
                parent: false,
                sender: source,
            },
        );
        self.run();
    }

    fn run(&mut self) {
        self.push_new();
        loop {
            if self.quota <= 0 {
                tracing_note("command execution stopped due to the sequence limit");
                break;
            }
            let Some(e) = self.queue.pop_front() else {
                return;
            };
            self.step(e);
            self.push_new();
        }
    }

    fn step(&mut self, e: Entry) {
        let frame = e.frame;
        match e.action {
            Action::Build {
                cmd,
                from,
                mods,
                original,
                sources,
            } => self.build(&frame, cmd, from, mods, original, sources),
            Action::Exec {
                cmd,
                from,
                source,
                forked,
            } => self.exec(&frame, cmd, from, source, forked),
            Action::Call {
                id,
                lines,
                cb,
                parent,
                sender,
            } => {
                self.quota -= 1;
                if let Some(t) = &sender.env.trace {
                    t.borrow_mut().call(frame.depth, &id, lines.len());
                }
                let depth = frame.depth + 1;
                let discard_to = if parent { frame.discard_to } else { depth };
                let nf = Rc::new(Frame {
                    depth,
                    ret: cb,
                    discard_to,
                });
                self.queue_next(
                    &nf,
                    Action::Lines {
                        lines,
                        at: 0,
                        sender,
                    },
                );
            }
            // One line at a time keeps the queue short when functions call themselves.
            Action::Lines { lines, at, sender } => {
                let Some((text, walk)) = lines.get(at) else {
                    return;
                };
                let cmd = Rc::new(Parsed {
                    input: Rc::from(text.as_str()),
                    walk: (**walk).clone(),
                    level: 4,
                });
                self.queue_next(
                    &frame,
                    Action::Unbound {
                        cmd,
                        sender: sender.clone(),
                    },
                );
                if at + 1 < lines.len() {
                    self.queue_next(
                        &frame,
                        Action::Lines {
                            lines,
                            at: at + 1,
                            sender,
                        },
                    );
                }
            }
            Action::Unbound { cmd, sender } => {
                self.build(
                    &frame,
                    cmd,
                    0,
                    Mods {
                        forked: false,
                        ret: false,
                    },
                    sender.clone(),
                    vec![sender],
                );
            }
            Action::Fallthrough => {
                if let Some(cb) = &frame.ret {
                    cb(self.server, false, 0);
                }
                self.discard(frame.discard_to);
            }
            Action::Isolated { cb, task } => {
                let depth = frame.depth + 1;
                let nf = Rc::new(Frame {
                    depth,
                    ret: cb,
                    discard_to: depth,
                });
                task(self, &nf);
            }
            Action::Task(t) => t(self, &frame),
        }
    }

    fn tell(&mut self, s: &ExecSource, msg: Component) {
        if s.env.silent {
            return;
        }
        if let Some(t) = &s.env.trace {
            t.borrow_mut().message(&render(&msg));
            return;
        }
        if let Some(b) = &s.env.block {
            b.borrow_mut().record(msg);
            return;
        }
        match s.env.receiver(&s.src) {
            Some(id) => self.server.tell(id, msg),
            None => self.server.console(render(&msg)),
        }
    }

    fn handle_error(&mut self, s: &ExecSource, e: CommandError, forked: bool) {
        let msg = render(&e.0);
        if !forked {
            self.tell(s, (*e.0).color(NamedColor::Red));
        }
        if let Some(t) = &s.env.trace {
            t.borrow_mut().error(&msg);
        }
    }

    fn stage(&self, p: &Parsed, i: usize) -> Stage {
        let t = self.d.tree(p.level);
        let l = |k: usize| p.lit(t, k);
        let (kind, end) = match l(i) {
            "run" => (Kind::Run, i + 1),
            "as" => (Kind::As, i + 2),
            "at" => (Kind::At, i + 2),
            "store" => {
                let end = match l(i + 2) {
                    "score" | "bossbar" => i + 5,
                    _ => i + 7,
                };
                (Kind::Store, end)
            }
            "positioned" => match l(i + 1) {
                "as" | "over" => (Kind::Positioned, i + 3),
                _ => (Kind::Positioned, i + 2),
            },
            "rotated" => match l(i + 1) {
                "as" => (Kind::Rotated, i + 3),
                _ => (Kind::Rotated, i + 2),
            },
            "facing" => match l(i + 1) {
                "entity" => (Kind::Facing, i + 4),
                _ => (Kind::Facing, i + 2),
            },
            "align" => (Kind::Align, i + 2),
            "anchored" => (Kind::Anchored, i + 2),
            "in" => (Kind::In, i + 2),
            "summon" => (Kind::Summon, i + 2),
            "on" => (Kind::On, i + 2),
            _ => {
                let end = match l(i + 1) {
                    "block" | "biome" => i + 4,
                    "loaded" | "dimension" | "entity" | "predicate" | "function" => i + 3,
                    "score" => {
                        if l(i + 4) == "matches" {
                            i + 6
                        } else {
                            i + 7
                        }
                    }
                    "blocks" => i + 6,
                    "stopwatch" => i + 4,
                    "data" | "slots" => i + 5,
                    "items" => i + 6,
                    _ => i + 2,
                };
                (Kind::Cond, end)
            }
        };
        Stage { kind, end }
    }

    fn build(
        &mut self,
        frame: &Rc<Frame>,
        cmd: Rc<Parsed>,
        from: usize,
        mods: Mods,
        original: ExecSource,
        sources: Vec<ExecSource>,
    ) {
        if from == 0
            && let Some(t) = &original.env.trace
        {
            t.borrow_mut().command(frame.depth, &cmd.input);
        }
        let mut p = cmd;
        let mut i = from;
        let mut mods = mods;
        let mut cur = sources;
        loop {
            if cur.is_empty() {
                if mods.ret {
                    self.queue_next(frame, Action::Fallthrough);
                }
                return;
            }
            let tree = self.d.tree(p.level);
            if i == 0 {
                match p.lit(tree, 0) {
                    "execute" => {
                        i = 1;
                        continue;
                    }
                    "return" if p.lit(tree, 1) == "run" => {
                        let nested = p.sub(2);
                        self.discard(frame.discard_to);
                        let m = Mods { ret: true, ..mods };
                        self.queue_next(
                            frame,
                            Action::Build {
                                cmd: nested,
                                from: 0,
                                mods: m,
                                original,
                                sources: cur,
                            },
                        );
                        return;
                    }
                    "function" | "return" => {
                        for s in cur {
                            self.queue_next(
                                frame,
                                Action::Exec {
                                    cmd: p.clone(),
                                    from: 0,
                                    source: s,
                                    forked: mods.forked,
                                },
                            );
                        }
                        return;
                    }
                    // A function trace refuses to run under return run.
                    "debug" if mods.ret && p.walk.has(tree, "function") => {
                        let mut s = cur.swap_remove(0);
                        s.cb = chain(s.cb.take(), frame.ret.clone());
                        let forked = mods.forked;
                        self.queue_next(
                            frame,
                            Action::Task(Box::new(move |r, _| {
                                r.quota -= 1;
                                r.handle_error(
                                    &s,
                                    err("commands.debug.function.noReturnRun"),
                                    forked,
                                );
                                if let Some(cb) = &s.cb {
                                    cb(r.server, false, 0);
                                }
                            })),
                        );
                        return;
                    }
                    _ => {
                        let list = if mods.ret {
                            let mut s = cur.swap_remove(0);
                            s.cb = chain(s.cb.take(), frame.ret.clone());
                            vec![s]
                        } else {
                            cur
                        };
                        for s in list {
                            self.queue_next(
                                frame,
                                Action::Exec {
                                    cmd: p.clone(),
                                    from: 0,
                                    source: s,
                                    forked: mods.forked,
                                },
                            );
                        }
                        return;
                    }
                }
            }
            let st = self.stage(&p, i);
            if st.end >= p.walk.steps.len() && st.kind == Kind::Cond {
                let list = if mods.ret {
                    let mut s = cur.swap_remove(0);
                    s.cb = chain(s.cb.take(), frame.ret.clone());
                    vec![s]
                } else {
                    cur
                };
                for s in list {
                    self.queue_next(
                        frame,
                        Action::Exec {
                            cmd: p.clone(),
                            from: i,
                            source: s,
                            forked: mods.forked,
                        },
                    );
                }
                return;
            }
            if st.kind == Kind::Run {
                p = p.sub(st.end);
                i = 0;
                continue;
            }
            let forks = self.forks(&p, i, &st);
            if forks {
                mods.forked = true;
            }
            if st.kind == Kind::Cond && p.lit(tree, i + 1) == "function" {
                self.if_function(frame, p, i, st.end, mods, original, cur);
                return;
            }
            let mut next: Vec<ExecSource> = Vec::new();
            for s in &cur {
                match self.apply(&p, i, &st, s) {
                    Ok(v) => {
                        if next.len() as i64 + v.len() as i64 >= self.fork_limit {
                            let e = tr("command.forkLimit", vec![num(self.fork_limit)]);
                            self.handle_error(&original, e.into(), mods.forked);
                            return;
                        }
                        next.extend(v);
                    }
                    Err(e) => {
                        self.handle_error(s, e, mods.forked);
                        if !mods.forked {
                            return;
                        }
                    }
                }
            }
            cur = next;
            i = st.end;
        }
    }

    // Whether the stage forks.
    fn forks(&self, p: &Parsed, i: usize, st: &Stage) -> bool {
        let t = self.d.tree(p.level);
        match st.kind {
            Kind::As | Kind::At | Kind::On | Kind::Cond => true,
            Kind::Positioned | Kind::Rotated => p.lit(t, i + 1) == "as",
            Kind::Facing => p.lit(t, i + 1) == "entity",
            _ => false,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn if_function(
        &mut self,
        frame: &Rc<Frame>,
        p: Rc<Parsed>,
        i: usize,
        end: usize,
        mods: Mods,
        original: ExecSource,
        cur: Vec<ExecSource>,
    ) {
        let expected = p.lit(self.d.tree(p.level), i) == "if";
        let name = p.text(i + 2).to_owned();
        let funcs = self.find_functions(&name);
        if funcs.is_empty() {
            return;
        }
        let mut lines = Vec::new();
        for f in &funcs {
            match f.instantiate(None) {
                Ok(l) => lines.push((Rc::<str>::from(f.id.as_str()), Rc::new(l))),
                Err(e) => {
                    let e = tr(
                        "commands.execute.function.instantiationFailure",
                        vec![text(&f.id), *e.0],
                    );
                    self.handle_error(&original, e.into(), mods.forked);
                    return;
                }
            }
        }
        let passed: Rc<std::cell::RefCell<Vec<ExecSource>>> = Rc::default();
        for s in cur {
            let mut fs = s.clone();
            fs.cb = None;
            fs.env.silent = true;
            fs.src.level = fs.src.level.max(2);
            let passed2 = passed.clone();
            let s2 = s.clone();
            let cb: Callback = Rc::new(move |_, _, r| {
                if (r != 0) == expected {
                    passed2.borrow_mut().push(s2.clone());
                }
            });
            let lines = lines.clone();
            self.queue_next(
                frame,
                Action::Isolated {
                    cb: Some(cb),
                    task: Box::new(move |r, nf| {
                        for (id, l) in lines.iter() {
                            r.queue_next(
                                nf,
                                Action::Call {
                                    id: id.clone(),
                                    lines: l.clone(),
                                    cb: nf.ret.clone(),
                                    parent: true,
                                    sender: fs.clone(),
                                },
                            );
                        }
                        r.queue_next(nf, Action::Fallthrough);
                    }),
                },
            );
        }
        self.queue_next(
            frame,
            Action::Task(Box::new(move |r, f| {
                let sources = std::mem::take(&mut *passed.borrow_mut());
                r.queue_next(
                    f,
                    Action::Build {
                        cmd: p,
                        from: end,
                        mods,
                        original,
                        sources,
                    },
                );
            })),
        );
    }

    /// Resolves entities for a selector text.
    pub fn select(&mut self, s: &ExecSource, t: &str) -> Result<Vec<Target>, CommandError> {
        Selector::parse(t)?.find(&*self.server, &s.src, &s.env.dim)
    }

    fn origin(&self, s: &ExecSource) -> [f64; 3] {
        let mut o = s.src.pos;
        if s.env.eyes
            && let Some(id) = s.src.player
        {
            o[1] += self.server.eye_height(id);
        }
        o
    }

    fn pos(&self, s: &ExecSource, t: &str, center: bool) -> Result<[f64; 3], CommandError> {
        let origin = if t.starts_with('^') {
            self.origin(s)
        } else {
            s.src.pos
        };
        args::position(t, origin, s.src.rot, center)
    }

    fn block_pos(&self, s: &ExecSource, t: &str) -> Result<[i32; 3], CommandError> {
        let p = self.pos(s, t, false)?;
        Ok([
            p[0].floor() as i32,
            p[1].floor() as i32,
            p[2].floor() as i32,
        ])
    }

    fn loaded_pos(&self, s: &ExecSource, t: &str) -> Result<[i32; 3], CommandError> {
        let p = self.block_pos(s, t)?;
        crate::util::loaded_pos(&*self.server, &s.env.dim, p)
    }

    fn target_of(&self, id: i32) -> Option<Target> {
        self.server.entity(id)
    }

    fn apply(
        &mut self,
        p: &Parsed,
        i: usize,
        st: &Stage,
        s: &ExecSource,
    ) -> Result<Vec<ExecSource>, CommandError> {
        let tree = self.d.tree(p.level);
        match st.kind {
            Kind::As => Ok(self
                .select(s, p.text(i + 1))?
                .iter()
                .map(|t| s.with_entity(t))
                .collect()),
            Kind::At => Ok(self
                .select(s, p.text(i + 1))?
                .iter()
                .map(|t| {
                    let mut n = s.clone();
                    n.src.pos = t.pos;
                    n.src.rot = t.rot;
                    n
                })
                .collect()),
            Kind::Positioned => match p.lit(tree, i + 1) {
                "as" => Ok(self
                    .select(s, p.text(i + 2))?
                    .iter()
                    .map(|t| {
                        let mut n = s.clone();
                        n.src.pos = t.pos;
                        n
                    })
                    .collect()),
                "over" => {
                    let hm = p.text(i + 2);
                    let (x, z) = (s.src.pos[0], s.src.pos[2]);
                    let h = self
                        .server
                        .height(hm, x.floor() as i32, z.floor() as i32)
                        .ok_or_else(|| err("argument.pos.unloaded"))?;
                    let mut n = s.clone();
                    n.src.pos = [x, h as f64, z];
                    Ok(vec![n])
                }
                _ => {
                    let mut n = s.clone();
                    n.src.pos = self.pos(s, p.text(i + 1), true)?;
                    n.env.eyes = false;
                    Ok(vec![n])
                }
            },
            Kind::Rotated => match p.lit(tree, i + 1) {
                "as" => Ok(self
                    .select(s, p.text(i + 2))?
                    .iter()
                    .map(|t| {
                        let mut n = s.clone();
                        n.src.rot = t.rot;
                        n
                    })
                    .collect()),
                _ => {
                    let mut n = s.clone();
                    n.src.rot = args::rotation(p.text(i + 1), s.src.rot)?;
                    Ok(vec![n])
                }
            },
            Kind::Facing => {
                if p.lit(tree, i + 1) == "entity" {
                    let eyes = p.text(i + 3) == "eyes";
                    let list = self.select(s, p.text(i + 2))?;
                    return Ok(list
                        .iter()
                        .map(|t| {
                            let mut to = t.pos;
                            if eyes {
                                to[1] += self.server.eye_height(t.id);
                            }
                            let mut n = s.clone();
                            n.src.rot = facing(self.origin(s), to);
                            n
                        })
                        .collect());
                }
                let to = self.pos(s, p.text(i + 1), true)?;
                let mut n = s.clone();
                n.src.rot = facing(self.origin(s), to);
                Ok(vec![n])
            }
            Kind::Align => {
                let axes = p.text(i + 1);
                let mut n = s.clone();
                for c in axes.chars() {
                    let k = match c {
                        'x' => 0,
                        'y' => 1,
                        'z' => 2,
                        _ => continue,
                    };
                    n.src.pos[k] = n.src.pos[k].floor();
                }
                Ok(vec![n])
            }
            Kind::Anchored => {
                let mut n = s.clone();
                n.env.eyes = p.text(i + 1) == "eyes";
                Ok(vec![n])
            }
            Kind::In => {
                let d = crate::state::normalize(p.text(i + 1));
                if !self.server.dimensions().contains(&d) {
                    return Err(tr("argument.dimension.invalid", vec![text(p.text(i + 1))]).into());
                }
                let mut n = s.clone();
                n.env.dim = Rc::from(d.as_str());
                Ok(vec![n])
            }
            Kind::Summon => {
                let kind = crate::state::normalize(p.text(i + 1));
                let t = self.server.summon(&kind, s.src.pos)?;
                Ok(vec![s.with_entity(&t)])
            }
            Kind::On => {
                let rel = p.lit(tree, i + 1).to_owned();
                let Some(id) = s.src.player else {
                    return Ok(Vec::new());
                };
                let ids = self.server.relation(id, &rel);
                Ok(ids
                    .into_iter()
                    .filter_map(|id| self.target_of(id))
                    .map(|t| s.with_entity(&t))
                    .collect())
            }
            Kind::Store => self.store(p, i, s),
            Kind::Cond => {
                let expected = p.lit(tree, i) == "if";
                let o = self.cond(p, i, s)?;
                let pass = match o {
                    Outcome::Bool(b) => b,
                    Outcome::Count(c) => c > 0,
                    Outcome::Blocks(b) => b.is_some(),
                };
                Ok(if pass == expected {
                    vec![s.clone()]
                } else {
                    Vec::new()
                })
            }
            Kind::Run => Ok(vec![s.clone()]),
        }
    }

    fn store(
        &mut self,
        p: &Parsed,
        i: usize,
        s: &ExecSource,
    ) -> Result<Vec<ExecSource>, CommandError> {
        let tree = self.d.tree(p.level);
        let result = p.lit(tree, i + 1) == "result";
        let kind = p.lit(tree, i + 2).to_owned();
        let cb: Callback = match kind.as_str() {
            "score" => {
                let holders = self.known_holders(s, p.text(i + 3), true)?;
                let obj = p.text(i + 4).to_owned();
                if self.server.cmd().scoreboard.objective(&obj).is_none() {
                    return Err(tr("arguments.objective.notFound", vec![text(&obj)]).into());
                }
                Rc::new(move |srv, ok, r| {
                    let v = if result { r } else { i32::from(ok) };
                    for h in &holders {
                        let shown = h.shown.clone();
                        srv.cmd_mut().scoreboard.set_score(&h.name, &obj, v, shown);
                    }
                })
            }
            "bossbar" => {
                let id = crate::state::normalize(p.text(i + 3));
                if self.server.cmd().bossbars.get(&id).is_none() {
                    return Err(tr("commands.bossbar.unknown", vec![text(&id)]).into());
                }
                let value = p.lit(tree, i + 4) == "value";
                Rc::new(move |srv, ok, r| {
                    let v = if result { r } else { i32::from(ok) };
                    let b = &mut srv.cmd_mut().bossbars;
                    if value {
                        b.set_value(&id, v);
                    } else {
                        b.set_max(&id, v.max(1));
                    }
                })
            }
            k => {
                let target =
                    data::parse_target(&*self.server, &s.src, &s.env.dim, k, p.text(i + 3))?;
                let path = NbtPath::parse(p.text(i + 4))?;
                let ty = p.lit(tree, i + 5).to_owned();
                let scale: f64 = p.text(i + 6).parse().unwrap_or(1.0);
                Rc::new(move |srv, ok, r| {
                    let v = if result { r } else { i32::from(ok) } as f64;
                    let Ok(mut data) = target.get(&*srv) else {
                        return;
                    };
                    let x = v * scale;
                    let tag = match ty.as_str() {
                        "int" => Tag::Int(x as i32),
                        "float" => Tag::Float(x as f32),
                        "short" => Tag::Short(x as i32 as i16),
                        "long" => Tag::Long(x as i64),
                        "double" => Tag::Double(x),
                        _ => Tag::Byte(x as i32 as i8),
                    };
                    let mut root = Tag::Compound(std::mem::take(&mut data));
                    if path.set(&mut root, &tag).is_err() {
                        return;
                    }
                    if let Tag::Compound(c) = root {
                        let _ = target.set(srv, &c);
                    }
                })
            }
        };
        let mut n = s.clone();
        n.cb = chain(n.cb.take(), Some(cb));
        Ok(vec![n])
    }

    /// Score holder names for an argument.
    pub fn holders(
        &mut self,
        s: &ExecSource,
        t: &str,
        wildcard: bool,
    ) -> Result<Vec<String>, CommandError> {
        let found = self.known_holders(s, t, wildcard)?;
        Ok(found.into_iter().map(|h| h.name).collect())
    }

    fn known_holders(
        &self,
        s: &ExecSource,
        t: &str,
        wildcard: bool,
    ) -> Result<Vec<Holder>, CommandError> {
        crate::scoreboard::find_holders(&*self.server, &s.src, &s.env.dim, t, wildcard)
    }

    fn cond(&mut self, p: &Parsed, i: usize, s: &ExecSource) -> Result<Outcome, CommandError> {
        // Conditions read the dimension execute in chose.
        let wanted = s.env.dim.to_string();
        let here = self.server.current_dimension();
        let switch = wanted != here && self.server.enter_dimension(&wanted);
        let r = self.cond_here(p, i, s);
        if switch {
            self.server.enter_dimension(&here);
        }
        r
    }

    fn cond_here(&mut self, p: &Parsed, i: usize, s: &ExecSource) -> Result<Outcome, CommandError> {
        let tree = self.d.tree(p.level);
        let kind = p.lit(tree, i + 1).to_owned();
        match kind.as_str() {
            "block" => {
                let pos = self.loaded_pos(s, p.text(i + 2))?;
                let pred = BlockPred::parse(p.text(i + 3))?;
                Ok(Outcome::Bool(cond::block_matches(
                    &*self.server,
                    &pred,
                    pos,
                )))
            }
            "biome" => {
                let pos = self.loaded_pos(s, p.text(i + 2))?;
                let want = p.text(i + 3);
                let here = self.server.biome_at(pos).unwrap_or_default();
                Ok(Outcome::Bool(match want.strip_prefix('#') {
                    Some(t) => cond::in_tag("worldgen/biome", t, &here),
                    None => crate::state::normalize(want) == here,
                }))
            }
            "loaded" => {
                let pos = self.block_pos(s, p.text(i + 2))?;
                Ok(Outcome::Bool(self.server.is_loaded(pos)))
            }
            "dimension" => {
                let d = crate::state::normalize(p.text(i + 2));
                if !self.server.dimensions().contains(&d) {
                    return Err(tr("argument.dimension.invalid", vec![text(p.text(i + 2))]).into());
                }
                Ok(Outcome::Bool(*s.env.dim == *d))
            }
            "score" => self.cond_score(p, i, s),
            "blocks" => {
                let a = self.loaded_pos(s, p.text(i + 2))?;
                let b = self.loaded_pos(s, p.text(i + 3))?;
                let dest = self.loaded_pos(s, p.text(i + 4))?;
                let masked = p.lit(tree, i + 5) == "masked";
                Ok(Outcome::Blocks(self.check_regions(a, b, dest, masked)?))
            }
            "entity" => {
                let n = self.select(s, p.text(i + 2))?.len();
                Ok(Outcome::Count(n as i32))
            }
            "predicate" => {
                let name = p.text(i + 2);
                let v = self.load_predicate(name)?;
                let scene = Scene {
                    this: s.src.player,
                    pos: s.src.pos,
                    ..Default::default()
                };
                let holds = self.server.test_condition(&v, &scene);
                Ok(Outcome::Bool(holds))
            }
            "stopwatch" => {
                let id = crate::state::normalize(p.text(i + 2));
                let Some(start) = self.server.cmd().stopwatches.get(&id).copied() else {
                    return Err(tr("commands.stopwatch.does_not_exist", vec![text(&id)]).into());
                };
                let secs = (now_ms() - start) as f64 / 1000.0;
                let r =
                    cond::float_range(p.text(i + 3)).ok_or_else(|| err("argument.range.empty"))?;
                Ok(Outcome::Bool(cond::in_frange(r, secs)))
            }
            "data" => {
                let k = p.lit(tree, i + 2).to_owned();
                let target =
                    data::parse_target(&*self.server, &s.src, &s.env.dim, &k, p.text(i + 3))?;
                let path = NbtPath::parse(p.text(i + 4))?;
                let root = Tag::Compound(target.get(&*self.server)?);
                Ok(Outcome::Count(path.count_matching(&root) as i32))
            }
            "items" | "slots" => {
                let k = p.lit(tree, i + 2).to_owned();
                let slots = p.text(i + 4).to_owned();
                let target = p.text(i + 3).to_owned();
                let pred = (kind == "items").then(|| p.text(i + 5).to_owned());
                Ok(Outcome::Count(self.count_items(
                    s,
                    &k,
                    &target,
                    &slots,
                    pred.as_deref(),
                )?))
            }
            _ => Ok(Outcome::Bool(false)),
        }
    }

    fn count_items(
        &mut self,
        s: &ExecSource,
        kind: &str,
        target: &str,
        slots: &str,
        pred: Option<&str>,
    ) -> Result<i32, CommandError> {
        use magnetite_entity::slot_source::SlotOwner;
        let arg = crate::slots::parse(&*self.server, slots)?;
        let pred = pred.map(crate::item_pred::parse).transpose()?;
        let owners = if kind == "block" {
            let pos = self.loaded_pos(s, target)?;
            if !self.server.is_container(pos) {
                return Err(tr(
                    "commands.item.source.not_a_container",
                    vec![num(pos[0]), num(pos[1]), num(pos[2])],
                )
                .into());
            }
            vec![SlotOwner::Block(pos)]
        } else {
            let list = self.select(s, target)?;
            if list.is_empty() {
                return Err(err("argument.entity.notfound.entity"));
            }
            list.iter().map(|t| SlotOwner::Entity(t.id)).collect()
        };
        crate::slots::validate(&*self.server, &arg)?;
        let this = s.src.player;
        // Items counts the stacks that pass the predicate.
        Ok(match pred {
            None => crate::slots::count(&mut *self.server, this, &arg, &owners) as i32,
            Some(p) => crate::slots::copies(&mut *self.server, this, &arg, &owners)
                .iter()
                .filter(|i| p.test(i))
                .map(|i| i.get("count").and_then(Tag::as_i64).unwrap_or(1) as i32)
                .sum(),
        })
    }

    fn load_predicate(&self, name: &str) -> Result<serde_json::Value, CommandError> {
        // An inline predicate is snbt.
        if name.starts_with('{') || name.starts_with('[') {
            return crate::snbt::parse(name)
                .map(|t| crate::util::definition_json(&t))
                .map_err(CommandError::from);
        }
        let id = crate::state::normalize(name);
        cond::predicate(self.server.cmd(), &id)
            .ok_or_else(|| tr("argument.predicate.unknown", vec![text(&id)]).into())
    }

    fn cond_score(
        &mut self,
        p: &Parsed,
        i: usize,
        s: &ExecSource,
    ) -> Result<Outcome, CommandError> {
        let tree = self.d.tree(p.level);
        let target = self.holders(s, p.text(i + 2), false)?;
        let tobj = p.text(i + 3).to_owned();
        self.objective(&tobj)?;
        let op = p.lit(tree, i + 4).to_owned();
        let a = self
            .server
            .cmd()
            .scoreboard
            .get(&target[0], &tobj)
            .map(|x| x.value);
        if op == "matches" {
            let r = cond::int_range(p.text(i + 5)).ok_or_else(|| err("argument.range.empty"))?;
            return Ok(Outcome::Bool(
                a.is_some_and(|v| cond::in_range(r, v as i64)),
            ));
        }
        let source = self.holders(s, p.text(i + 5), false)?;
        let sobj = p.text(i + 6).to_owned();
        self.objective(&sobj)?;
        let b = self
            .server
            .cmd()
            .scoreboard
            .get(&source[0], &sobj)
            .map(|x| x.value);
        Ok(Outcome::Bool(match (a, b) {
            (Some(a), Some(b)) => match op.as_str() {
                "=" => a == b,
                "<" => a < b,
                "<=" => a <= b,
                ">" => a > b,
                ">=" => a >= b,
                _ => false,
            },
            _ => false,
        }))
    }

    fn objective(&self, name: &str) -> Result<(), CommandError> {
        if self.server.cmd().scoreboard.objective(name).is_none() {
            return Err(tr("arguments.objective.notFound", vec![text(name)]).into());
        }
        Ok(())
    }

    fn check_regions(
        &self,
        a: [i32; 3],
        b: [i32; 3],
        dest: [i32; 3],
        skip_air: bool,
    ) -> Result<Option<i32>, CommandError> {
        let min = [a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2])];
        let max = [a[0].max(b[0]), a[1].max(b[1]), a[2].max(b[2])];
        let span = [
            max[0] - min[0] + 1,
            max[1] - min[1] + 1,
            max[2] - min[2] + 1,
        ];
        let area = span[0] as i64 * span[1] as i64 * span[2] as i64;
        if area > 32768 {
            return Err(tr(
                "commands.execute.blocks.toobig",
                vec![num(32768), num(area)],
            )
            .into());
        }
        let off = [dest[0] - min[0], dest[1] - min[1], dest[2] - min[2]];
        let mut count = 0;
        for z in min[2]..=max[2] {
            for y in min[1]..=max[1] {
                for x in min[0]..=max[0] {
                    let sp = [x, y, z];
                    let dp = [x + off[0], y + off[1], z + off[2]];
                    let sb = self.server.block(sp).unwrap_or(0);
                    if skip_air && magnetite_data::blocks::is_air_state(sb) {
                        continue;
                    }
                    if self.server.block(dp) != Some(sb) {
                        return Ok(None);
                    }
                    let se = self.server.block_entity_nbt(sp);
                    let de = self.server.block_entity_nbt(dp);
                    if se != de {
                        return Ok(None);
                    }
                    count += 1;
                }
            }
        }
        Ok(Some(count))
    }

    // The debug function command.
    fn debug_function(
        &mut self,
        frame: &Rc<Frame>,
        cmd: &Parsed,
        src: &ExecSource,
    ) -> Result<(), CommandError> {
        if src.env.trace.is_some() {
            return Err(err("commands.debug.function.noRecursion"));
        }
        let name = cmd
            .walk
            .arg(self.d.tree(cmd.level), &cmd.input, "name")
            .unwrap_or("");
        let full = match name.strip_prefix('#') {
            Some(t) => format!("#{}", crate::state::normalize(t)),
            None => crate::state::normalize(name),
        };
        let funcs = self.find_functions(&full);
        if funcs.is_empty() {
            let key = if full.starts_with('#') {
                "arguments.function.tag.unknown"
            } else {
                "arguments.function.unknown"
            };
            return Err(tr(key, vec![text(&full)]).into());
        }
        let file = format!(
            "debug-trace-{}.txt",
            crate::profile::file_time(now_ms().max(0) as u64, false)
        );
        let tracer: Rc<std::cell::RefCell<Tracer>> = Rc::default();
        let mut fs = src.clone();
        fs.cb = None;
        fs.env.trace = Some(tracer.clone());
        fs.src.level = fs.src.level.max(2);
        let mut total = 0usize;
        let mut traced = Vec::new();
        for f in &funcs {
            match f.instantiate(None) {
                Ok(lines) => {
                    total += lines.len();
                    traced.push(f.id.clone());
                    let (t, id) = (tracer.clone(), f.id.clone());
                    self.queue_next(
                        frame,
                        Action::Task(Box::new(move |_, _| {
                            t.borrow_mut().out.push_str(&format!("{id}\n"));
                        })),
                    );
                    self.queue_next(
                        frame,
                        Action::Call {
                            id: Rc::from(f.id.as_str()),
                            lines: Rc::new(lines),
                            cb: None,
                            parent: false,
                            sender: fs.clone(),
                        },
                    );
                }
                Err(e) => self.tell(src, (*e.0).color(NamedColor::Red)),
            }
        }
        let src2 = src.clone();
        self.queue_next(
            frame,
            Action::Task(Box::new(move |r, _| {
                let text_out = std::mem::take(&mut tracer.borrow_mut().out);
                let saved = r.server.server_dir().is_some_and(|dir| {
                    let dir = dir.join("debug");
                    std::fs::create_dir_all(&dir).is_ok()
                        && std::fs::write(dir.join(&file), text_out).is_ok()
                });
                if !saved {
                    r.tell(
                        &src2,
                        tr("commands.debug.function.traceFailed", vec![]).color(NamedColor::Red),
                    );
                    return;
                }
                let msg = if traced.len() == 1 {
                    tr(
                        "commands.debug.function.success.single",
                        vec![num(total), text(&traced[0]), text(&file)],
                    )
                } else {
                    tr(
                        "commands.debug.function.success.multiple",
                        vec![num(total), num(traced.len()), text(&file)],
                    )
                };
                announce_ext(r.server, &src2, msg, true);
            })),
        );
        Ok(())
    }

    fn find_functions(&self, name: &str) -> Vec<Arc<Function>> {
        let lib = &self.server.cmd().library;
        match name.strip_prefix('#') {
            Some(t) => lib.tag_functions(t),
            None => lib.function(name).into_iter().collect(),
        }
    }

    fn ctx_run<R>(
        &mut self,
        cmd: &Parsed,
        source: &ExecSource,
        f: impl FnOnce(&mut Ctx) -> R,
    ) -> R {
        let tree = self.d.tree(cmd.level);
        let mut ctx = Ctx::build(
            &mut *self.server,
            &source.src,
            source.env.clone(),
            tree,
            &cmd.walk,
            &cmd.input,
        );
        f(&mut ctx)
    }

    fn exec(
        &mut self,
        frame: &Rc<Frame>,
        cmd: Rc<Parsed>,
        from: usize,
        src: ExecSource,
        forked: bool,
    ) {
        self.quota -= 1;
        let tree = self.d.tree(cmd.level);
        if from > 0 {
            let r = self.cond_terminal(&cmd, from, &src);
            self.finish(&src, r, forked);
            return;
        }
        let name = cmd.walk.command(tree).unwrap_or("").to_owned();
        match name.as_str() {
            "function" => {
                if let Err(e) = self.function_command(frame, &cmd, &src) {
                    self.handle_error(&src, e, forked);
                    if let Some(cb) = &src.cb {
                        cb(self.server, false, 0);
                    }
                }
            }
            "return" => self.return_command(frame, &cmd, &src),
            "debug" if cmd.walk.has(tree, "function") => {
                if let Err(e) = self.debug_function(frame, &cmd, &src) {
                    self.handle_error(&src, e, forked);
                    if let Some(cb) = &src.cb {
                        cb(self.server, false, 0);
                    }
                }
            }
            _ => {
                // Commands that read or write a world act on the dimension chosen by execute in.
                let wanted = src.env.dim.to_string();
                let here = self.server.current_dimension();
                let switch = wanted != here
                    && matches!(
                        name.as_str(),
                        "setblock"
                            | "fill"
                            | "fillbiome"
                            | "clone"
                            | "summon"
                            | "place"
                            | "forceload"
                            | "locate"
                            | "environmentattribute"
                            | "loot"
                            | "particle"
                            | "data"
                            | "item"
                            | "worldborder"
                            | "time"
                            | "weather"
                            | "gamerule"
                            | "difficulty"
                            | "seed"
                            | "spreadplayers"
                    )
                    && self.server.enter_dimension(&wanted);
                let r = self.ctx_run(&cmd, &src, |c| crate::vanilla::run(&name, c));
                if switch {
                    self.server.enter_dimension(&here);
                }
                if let (Some(t), Ok(v)) = (&src.env.trace, &r) {
                    t.borrow_mut().ret(frame.depth, &cmd.input, *v);
                }
                self.finish(&src, r, forked);
            }
        }
    }

    fn finish(&mut self, src: &ExecSource, r: Result<i32, CommandError>, forked: bool) {
        match r {
            Ok(v) => {
                if let Some(cb) = &src.cb {
                    cb(self.server, true, v);
                }
            }
            Err(e) => {
                self.handle_error(src, e, forked);
                if let Some(cb) = &src.cb {
                    cb(self.server, false, 0);
                }
            }
        }
    }

    fn cond_terminal(&mut self, p: &Parsed, i: usize, s: &ExecSource) -> Result<i32, CommandError> {
        let tree = self.d.tree(p.level);
        let expected = p.lit(tree, i) == "if";
        let o = self.cond(p, i, s)?;
        let pass = |r: &mut Self, count: Option<i32>| {
            let msg = match count {
                Some(c) => tr("commands.execute.conditional.pass_count", vec![num(c)]),
                None => tr("commands.execute.conditional.pass", vec![]),
            };
            r.tell_success(s, msg);
        };
        match o {
            Outcome::Bool(b) => {
                if b == expected {
                    pass(self, None);
                    Ok(1)
                } else {
                    Err(err("commands.execute.conditional.fail"))
                }
            }
            Outcome::Count(c) => {
                if expected {
                    if c > 0 {
                        pass(self, Some(c));
                        Ok(c)
                    } else {
                        Err(err("commands.execute.conditional.fail"))
                    }
                } else if c == 0 {
                    pass(self, None);
                    Ok(1)
                } else {
                    Err(tr("commands.execute.conditional.fail_count", vec![num(c)]).into())
                }
            }
            Outcome::Blocks(b) => {
                if expected {
                    match b {
                        Some(n) => {
                            pass(self, Some(n));
                            Ok(n)
                        }
                        None => Err(err("commands.execute.conditional.fail")),
                    }
                } else {
                    match b {
                        Some(n) => {
                            Err(tr("commands.execute.conditional.fail_count", vec![num(n)]).into())
                        }
                        None => {
                            pass(self, None);
                            Ok(1)
                        }
                    }
                }
            }
        }
    }

    fn tell_success(&mut self, s: &ExecSource, msg: Component) {
        if s.env.silent {
            return;
        }
        let feedback = self
            .server
            .cmd()
            .rules
            .bool(crate::rules::id::SEND_COMMAND_FEEDBACK);
        if let Some(b) = &s.env.block {
            if feedback {
                b.borrow_mut().record(msg);
            }
            return;
        }
        match s.env.receiver(&s.src) {
            Some(id) => {
                if feedback {
                    self.server.tell(id, msg);
                }
            }
            None => self.server.console(render(&msg)),
        }
    }

    fn return_command(&mut self, frame: &Rc<Frame>, cmd: &Parsed, src: &ExecSource) {
        let tree = self.d.tree(cmd.level);
        if cmd.lit(tree, 1) == "fail" {
            if let Some(cb) = &src.cb {
                cb(self.server, false, 0);
            }
            if let Some(cb) = &frame.ret {
                cb(self.server, false, 0);
            }
        } else {
            let v: i32 = cmd.text(1).parse().unwrap_or(0);
            if let Some(cb) = &src.cb {
                cb(self.server, true, v);
            }
            if let Some(cb) = &frame.ret {
                cb(self.server, true, v);
            }
        }
        self.discard(frame.discard_to);
    }

    fn function_command(
        &mut self,
        frame: &Rc<Frame>,
        cmd: &Parsed,
        src: &ExecSource,
    ) -> Result<(), CommandError> {
        let tree = self.d.tree(cmd.level);
        let name = cmd.text(1).to_owned();
        let funcs = self.find_functions(&name);
        if funcs.is_empty() {
            return Err(tr(
                "commands.function.scheduled.no_functions",
                vec![text(name.trim_start_matches('#'))],
            )
            .into());
        }
        // Arguments come from a compound or a data source.
        let args: Option<Compound> = match cmd.walk.steps.len() {
            0..=2 => None,
            _ => {
                if cmd.lit(tree, 2) == "with" {
                    let kind = cmd.lit(tree, 3).to_owned();
                    let target = data::parse_target(
                        &*self.server,
                        &src.src,
                        &src.env.dim,
                        &kind,
                        cmd.text(4),
                    )?;
                    let root = Tag::Compound(target.get(&*self.server)?);
                    if cmd.walk.steps.len() > 5 {
                        let path = NbtPath::parse(cmd.text(5))?;
                        let found = path.get(&root)?;
                        if found.len() != 1 {
                            return Err(err("commands.data.get.multiple"));
                        }
                        match &found[0] {
                            Tag::Compound(c) => Some(c.clone()),
                            other => {
                                return Err(tr(
                                    "commands.function.error.argument_not_compound",
                                    vec![text(tag_type_name(other))],
                                )
                                .into());
                            }
                        }
                    } else {
                        match root {
                            Tag::Compound(c) => Some(c),
                            _ => None,
                        }
                    }
                } else {
                    Some(
                        crate::snbt::parse_compound(cmd.text(2))
                            .map_err(|_| err("argument.nbt.invalid"))?,
                    )
                }
            }
        };
        let mut common = src.clone();
        common.cb = None;
        common.env.silent = true;
        common.src.level = common.src.level.max(2);
        if funcs.len() == 1 {
            self.tell_success_admin(
                src,
                tr(
                    "commands.function.scheduled.single",
                    vec![text(&funcs[0].id)],
                ),
            );
        } else {
            let list = crate::util::join(funcs.iter().map(|f| text(&f.id)).collect());
            self.tell_success_admin(src, tr("commands.function.scheduled.multiple", vec![list]));
        }
        let mut calls: Vec<(Arc<Function>, Lines)> = Vec::new();
        for f in &funcs {
            match f.instantiate(args.as_ref()) {
                Ok(l) => calls.push((f.clone(), Rc::new(l))),
                Err(e) => {
                    return Err(tr(
                        "commands.function.instantiationFailure",
                        vec![text(&f.id), *e.0],
                    )
                    .into());
                }
            }
        }
        let original = src.cb.clone();
        let acc: Rc<std::cell::Cell<(bool, i32)>> = Rc::default();
        let multi = calls.len() > 1 && original.is_some();
        let silent = src.env.silent;
        for (f, lines) in &calls {
            let id = f.id.clone();
            let orig = original.clone();
            let src2 = src.clone();
            let accc = acc.clone();
            let target_cb: Option<Callback> = if multi {
                Some(Rc::new(move |_, _, r| {
                    let (_, s) = accc.get();
                    accc.set((true, s + r));
                }))
            } else {
                orig
            };
            let cb: Callback = Rc::new(move |srv, ok, r| {
                if !silent {
                    let msg = tr("commands.function.result", vec![text(&id), num(r)]);
                    announce(srv, &src2, msg);
                }
                if let Some(t) = &target_cb {
                    t(srv, ok, r);
                }
            });
            self.queue_next(
                frame,
                Action::Call {
                    id: Rc::from(f.id.as_str()),
                    lines: lines.clone(),
                    cb: Some(cb),
                    parent: false,
                    sender: common.clone(),
                },
            );
        }
        if multi && let Some(orig) = original {
            self.queue_next(
                frame,
                Action::Task(Box::new(move |r, _| {
                    let (any, sum) = acc.get();
                    if any {
                        orig(r.server, true, sum);
                    }
                })),
            );
        }
        Ok(())
    }

    fn tell_success_admin(&mut self, s: &ExecSource, msg: Component) {
        announce_ext(self.server, s, msg, true);
    }
}

fn announce(server: &mut dyn Server, s: &ExecSource, msg: Component) {
    announce_ext(server, s, msg, true);
}

// Sends a success message to the source and tells other operators.
fn announce_ext(server: &mut dyn Server, s: &ExecSource, msg: Component, broadcast: bool) {
    if s.env.silent {
        return;
    }
    let feedback = server
        .cmd()
        .rules
        .bool(crate::rules::id::SEND_COMMAND_FEEDBACK);
    let log = server
        .cmd()
        .rules
        .bool(crate::rules::id::LOG_ADMIN_COMMANDS);
    let block = s.env.block.as_ref().map(|b| b.borrow().track);
    let to = s.env.receiver(&s.src);
    match (&s.env.block, to) {
        (Some(b), _) => {
            if feedback {
                b.borrow_mut().record(msg.clone());
            }
        }
        (None, Some(id)) => {
            if feedback {
                server.tell(id, msg.clone());
            }
        }
        (None, None) => server.console(render(&msg)),
    }
    let console = to.is_none() && block.is_none();
    if !broadcast || (console && !server.console_informs_admins()) {
        return;
    }
    // A command block tells operators only while it keeps output and the rule allows it.
    let block_output = server
        .cmd()
        .rules
        .bool(crate::rules::id::COMMAND_BLOCK_OUTPUT);
    if block.is_some_and(|track| !track || !block_output) {
        return;
    }
    let admin = tr("chat.type.admin", vec![own_name(server, &s.src), msg])
        .color(NamedColor::Gray)
        .italic(true);
    if feedback {
        for p in server.players() {
            if Some(p.id) != to && server.hears_admins(&p) {
                server.tell(p.id, admin.clone());
            }
        }
    }
    if (!console || server.remote_console()) && log {
        server.log(render(&admin));
    }
}

fn tag_type_name(t: &Tag) -> &'static str {
    match t {
        Tag::Byte(_) => "TAG_Byte",
        Tag::Short(_) => "TAG_Short",
        Tag::Int(_) => "TAG_Int",
        Tag::Long(_) => "TAG_Long",
        Tag::Float(_) => "TAG_Float",
        Tag::Double(_) => "TAG_Double",
        Tag::ByteArray(_) => "TAG_Byte_Array",
        Tag::String(_) => "TAG_String",
        Tag::List(_) => "TAG_List",
        Tag::Compound(_) => "TAG_Compound",
        Tag::IntArray(_) => "TAG_Int_Array",
        Tag::LongArray(_) => "TAG_Long_Array",
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

fn tracing_note(_m: &str) {}

/// Yaw and pitch looking from a point to another.
pub fn facing(from: [f64; 3], to: [f64; 3]) -> [f32; 2] {
    let (xd, yd, zd) = (to[0] - from[0], to[1] - from[1], to[2] - from[2]);
    let sd = (xd * xd + zd * zd).sqrt();
    let pitch = wrap(-(yd.atan2(sd).to_degrees()) as f32);
    let yaw = wrap((zd.atan2(xd).to_degrees() - 90.0) as f32);
    [yaw, pitch]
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

impl Dispatcher {
    /// Parses a command line for a permission level.
    pub fn parse(&self, level: u8, line: &str) -> Option<Rc<Parsed>> {
        let tree = self.tree(level);
        let w = crate::walk::walk(tree, line);
        (w.consumed && w.executable).then(|| {
            Rc::new(Parsed {
                input: Rc::from(line),
                walk: w,
                level,
            })
        })
    }

    /// Runs a command line from a full source and returns the final result.
    pub fn run_line(&self, server: &mut dyn Server, source: ExecSource, line: &str) -> i32 {
        let Some(cmd) = self.parse(source.src.level, line) else {
            return 0;
        };
        self.run_parsed(server, source, cmd)
    }

    /// Runs a command line already matched against a tree of this dispatcher.
    pub fn run_parsed(&self, server: &mut dyn Server, source: ExecSource, cmd: Rc<Parsed>) -> i32 {
        let result: Rc<std::cell::Cell<i32>> = Rc::default();
        let r2 = result.clone();
        let mut source = source;
        source.env.dim = Rc::from(server.current_dimension());
        let outer = source.cb.take();
        let cb: Callback = Rc::new(move |s, ok, v| {
            r2.set(if ok { v } else { 0 });
            if let Some(o) = &outer {
                o(s, ok, v);
            }
        });
        source.cb = Some(cb);
        Runner::new(self, server).run_command(cmd, source);
        result.get()
    }

    /// Runs a function for a source with optional macro arguments.
    pub fn run_function(
        &self,
        server: &mut dyn Server,
        f: &Function,
        source: ExecSource,
        args: Option<&Compound>,
    ) -> Result<(), CommandError> {
        let lines = f.instantiate(args)?;
        let mut source = source;
        source.env.dim = Rc::from(server.current_dimension());
        Runner::new(self, server).run_lines(lines, source);
        Ok(())
    }

    /// The source that runs functions of the game loop.
    pub fn loop_source(&self, server: &mut dyn Server) -> ExecSource {
        let s = server.world().spawn;
        let mut src = Source::console();
        src.pos = [s[0] as f64 + 0.5, s[1] as f64, s[2] as f64 + 0.5];
        src.level = 2;
        let mut e = ExecSource::new(src);
        e.env.silent = true;
        e
    }

    // Runs a function of a tag or schedule and logs it when its macro arguments are bad.
    fn run_logged(&self, server: &mut dyn Server, f: &Function, source: ExecSource) {
        if let Err(e) = self.run_function(server, f, source, None) {
            server.log(format!("Function {} failed: {}", f.id, render(&e.0)));
        }
    }

    /// Runs load tag functions.
    pub fn run_load(&self, server: &mut dyn Server) {
        let funcs = server.cmd().library.tag_functions("minecraft:load");
        let src = self.loop_source(server);
        for f in funcs {
            self.run_logged(server, &f, src.clone());
        }
    }

    /// Runs tick tag functions and due scheduled events.
    pub fn run_tick(&self, server: &mut dyn Server) {
        let now = server.world().game_time;
        let due = server.cmd_mut().take_due(now);
        let src = self.loop_source(server);
        for e in due {
            let funcs = match e.id.strip_prefix('#') {
                Some(t) => server.cmd().library.tag_functions(t),
                None => server.cmd().library.function(&e.id).into_iter().collect(),
            };
            for f in funcs {
                self.run_logged(server, &f, src.clone());
            }
        }
        let funcs = server.cmd().library.tag_functions("minecraft:tick");
        for f in funcs {
            self.run_logged(server, &f, src.clone());
        }
    }
}
