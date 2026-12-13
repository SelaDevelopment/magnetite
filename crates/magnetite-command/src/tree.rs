use magnetite_protocol::Decode;
use magnetite_protocol::packets::play::Commands;
use magnetite_protocol::types::command::{
    ArgumentParser, CommandNode, CommandNodeKind, CoordKind, CustomSuggestion, StringKind,
};
use std::sync::OnceLock;

static LEVELS: [&[u8]; 5] = [
    include_bytes!(concat!(env!("OUT_DIR"), "/level_0.bin")),
    include_bytes!(concat!(env!("OUT_DIR"), "/level_1.bin")),
    include_bytes!(concat!(env!("OUT_DIR"), "/level_2.bin")),
    include_bytes!(concat!(env!("OUT_DIR"), "/level_3.bin")),
    include_bytes!(concat!(env!("OUT_DIR"), "/level_4.bin")),
];

/// A command tree in packet form.
#[derive(Debug, Clone, PartialEq)]
pub struct Tree {
    pub nodes: Vec<CommandNode>,
    /// Root index.
    pub root: usize,
}

impl Tree {
    /// The vanilla dedicated server tree a player with this permission level sees.
    pub fn vanilla(level: u8) -> &'static Tree {
        static TREES: OnceLock<Vec<Tree>> = OnceLock::new();
        let trees = TREES.get_or_init(|| {
            LEVELS
                .iter()
                .map(|bytes| {
                    let mut r: &[u8] = bytes;
                    let p = Commands::decode(&mut r).expect("vanilla command tree");
                    Tree {
                        nodes: p.nodes,
                        root: p.root as usize,
                    }
                })
                .collect()
        });
        &trees[level.min(4) as usize]
    }

    /// Children of a node.
    pub fn children(&self, node: usize) -> impl Iterator<Item = usize> + '_ {
        self.nodes[node].children.iter().map(|&c| c as usize)
    }

    /// Literal child with this name.
    pub fn literal(&self, node: usize, name: &str) -> Option<usize> {
        self.children(node)
            .find(|&c| matches!(&self.nodes[c].kind, CommandNodeKind::Literal(l) if l == name))
    }

    /// Top level command names.
    pub fn names(&self) -> Vec<&str> {
        self.children(self.root)
            .filter_map(|c| match &self.nodes[c].kind {
                CommandNodeKind::Literal(l) => Some(l.as_str()),
                _ => None,
            })
            .collect()
    }

    /// Removes a top level command.
    pub fn remove(&mut self, name: &str) {
        if let Some(c) = self.literal(self.root, name) {
            let root = self.root;
            self.nodes[root].children.retain(|&x| x as usize != c);
        }
    }

    /// Adds a top level command with a greedy argument that asks the server for suggestions.
    pub fn add_greedy(&mut self, name: &str) {
        self.remove(name);
        let arg = self.push(CommandNode {
            executable: true,
            ..CommandNode::new(CommandNodeKind::Argument {
                name: "args".into(),
                parser: ArgumentParser::String(StringKind::GreedyPhrase),
                suggestions: Some(CustomSuggestion::AskServer),
            })
        });
        let lit = self.push(CommandNode {
            executable: true,
            children: vec![arg as i32],
            ..CommandNode::new(CommandNodeKind::Literal(name.into()))
        });
        let root = self.root;
        self.nodes[root].children.push(lit as i32);
    }

    /// Adds a top level command with fixed sub commands.
    pub fn add_literals(&mut self, name: &str, subs: &[&str]) {
        self.remove(name);
        let children: Vec<i32> = subs
            .iter()
            .map(|s| {
                self.push(CommandNode {
                    executable: true,
                    ..CommandNode::new(CommandNodeKind::Literal((*s).into()))
                }) as i32
            })
            .collect();
        let lit = self.push(CommandNode {
            executable: true,
            children,
            ..CommandNode::new(CommandNodeKind::Literal(name.into()))
        });
        let root = self.root;
        self.nodes[root].children.push(lit as i32);
    }

    /// Adds a top level command with one optional single player argument.
    pub fn add_player_arg(&mut self, name: &str, arg: &str) {
        self.remove(name);
        let player = self.push(CommandNode {
            executable: true,
            ..CommandNode::new(CommandNodeKind::Argument {
                name: arg.into(),
                parser: ArgumentParser::Entity {
                    single: true,
                    players_only: true,
                },
                suggestions: None,
            })
        });
        let lit = self.push(CommandNode {
            executable: true,
            children: vec![player as i32],
            ..CommandNode::new(CommandNodeKind::Literal(name.into()))
        });
        let root = self.root;
        self.nodes[root].children.push(lit as i32);
    }

    /// Adds the environmentattribute command, which vanilla only registers in debug builds.
    pub fn add_environment_attribute(&mut self) {
        let name = "environmentattribute";
        self.remove(name);
        let pos = self.push(CommandNode {
            executable: true,
            ..CommandNode::new(CommandNodeKind::Argument {
                name: "pos".into(),
                parser: ArgumentParser::Coords {
                    kind: CoordKind::Vec3,
                    auto_center: true,
                },
                suggestions: None,
            })
        });
        let get = self.push(CommandNode {
            executable: true,
            children: vec![pos as i32],
            ..CommandNode::new(CommandNodeKind::Literal("get".into()))
        });
        let attribute = self.push(CommandNode {
            children: vec![get as i32],
            ..CommandNode::new(CommandNodeKind::Argument {
                name: "attribute".into(),
                parser: ArgumentParser::Resource("minecraft:environment_attribute".into()),
                suggestions: None,
            })
        });
        let lit = self.push(CommandNode {
            children: vec![attribute as i32],
            ..CommandNode::new(CommandNodeKind::Literal(name.into()))
        });
        let root = self.root;
        self.nodes[root].children.push(lit as i32);
    }

    /// Adds the top level commands of another node list, replacing same named ones.
    pub fn graft(&mut self, nodes: &[CommandNode], roots: &[usize]) {
        let offset = self.nodes.len();
        let root = self.root as i32;
        for n in nodes {
            let mut n = n.clone();
            for c in &mut n.children {
                *c += offset as i32;
            }
            n.redirect = n
                .redirect
                .map(|r| if r < 0 { root } else { r + offset as i32 });
            self.nodes.push(n);
        }
        for &r in roots {
            let at = offset + r;
            if let CommandNodeKind::Literal(name) = &self.nodes[at].kind {
                let name = name.clone();
                self.remove(&name);
            }
            let root = self.root;
            self.nodes[root].children.push(at as i32);
        }
    }

    fn push(&mut self, node: CommandNode) -> usize {
        self.nodes.push(node);
        self.nodes.len() - 1
    }

    /// The commands packet for this tree, numbered like vanilla from the root.
    pub fn packet(&self) -> Commands {
        let mut ids = vec![usize::MAX; self.nodes.len()];
        let mut order = Vec::new();
        let mut queue = std::collections::VecDeque::from([self.root]);
        while let Some(n) = queue.pop_front() {
            if ids[n] != usize::MAX {
                continue;
            }
            ids[n] = order.len();
            order.push(n);
            queue.extend(self.children(n));
            if let Some(r) = self.nodes[n].redirect {
                queue.push_back(r as usize);
            }
        }
        let nodes = order
            .iter()
            .map(|&n| {
                let mut c = self.nodes[n].clone();
                for x in &mut c.children {
                    *x = ids[*x as usize] as i32;
                }
                c.redirect = c.redirect.map(|r| ids[r as usize] as i32);
                c
            })
            .collect();
        Commands { nodes, root: 0 }
    }

    /// Name of a node, the literal or the argument name, empty for the root.
    pub fn node_name(&self, node: usize) -> &str {
        match &self.nodes[node].kind {
            CommandNodeKind::Root => "",
            CommandNodeKind::Literal(l) => l,
            CommandNodeKind::Argument { name, .. } => name,
        }
    }

    /// Child of a node by its name.
    pub fn child_named(&self, node: usize, name: &str) -> Option<usize> {
        self.children(node).find(|&c| self.node_name(c) == name)
    }

    /// Adds a top level literal that redirects to a node, like the namespaced aliases of Paper.
    pub fn add_alias(&mut self, name: &str, target: usize) {
        self.remove(name);
        let lit = self.push(CommandNode {
            executable: self.nodes[target].executable,
            restricted: self.nodes[target].restricted,
            redirect: Some(target as i32),
            ..CommandNode::new(CommandNodeKind::Literal(name.into()))
        });
        let root = self.root;
        self.nodes[root].children.push(lit as i32);
    }

    /// Usage lines for each command, the way help shows them.
    pub fn usage(&self, node: usize, prefix: &str) -> Vec<String> {
        let mut out = Vec::new();
        for c in self.children(node) {
            out.push(format!("{prefix}{}", self.smart_usage(c)));
        }
        out
    }

    /// Short usage of one node and its children, like Brigadier smart usage.
    pub fn smart_usage(&self, node: usize) -> String {
        let mut s = self.name_of(node);
        let n = &self.nodes[node];
        if let Some(r) = n.redirect {
            let target = r as usize;
            return if target == self.root {
                format!("{s} ...")
            } else {
                format!("{s} -> {}", self.name_of(target))
            };
        }
        let kids: Vec<usize> = self.children(node).collect();
        match kids.len() {
            0 => {}
            1 => {
                let inner = self.smart_usage(kids[0]);
                if n.executable {
                    s.push_str(&format!(" [{inner}]"));
                } else {
                    s.push(' ');
                    s.push_str(&inner);
                }
            }
            _ => {
                let names: Vec<String> = kids.iter().map(|&k| self.name_of(k)).collect();
                let joined = names.join("|");
                if n.executable {
                    s.push_str(&format!(" [{joined}]"));
                } else if kids
                    .iter()
                    .all(|&k| matches!(self.nodes[k].kind, CommandNodeKind::Literal(_)))
                {
                    s.push_str(&format!(" ({joined})"));
                } else {
                    s.push_str(&format!(" <{joined}>"));
                }
            }
        }
        s
    }

    fn name_of(&self, node: usize) -> String {
        match &self.nodes[node].kind {
            CommandNodeKind::Root => String::new(),
            CommandNodeKind::Literal(l) => l.clone(),
            CommandNodeKind::Argument { name, .. } => format!("<{name}>"),
        }
    }
}
