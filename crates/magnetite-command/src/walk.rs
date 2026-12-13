use crate::reader::Reader;
use crate::tree::Tree;
use magnetite_protocol::types::command::{
    ArgumentParser, CommandNodeKind, PlainParser, StringKind,
};

/// One matched node and its text range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    /// Node index.
    pub node: usize,
    /// Start byte offset.
    pub start: usize,
    /// End byte offset.
    pub end: usize,
}

/// Result of matching a command line against a tree.
#[derive(Debug, Clone)]
pub struct Walk {
    /// Matched nodes in order.
    pub steps: Vec<Step>,
    /// How far the input was consumed.
    pub end: usize,
    /// Whether all input was consumed.
    pub consumed: bool,
    /// Whether the last node can run.
    pub executable: bool,
}

impl Walk {
    fn score(&self) -> (bool, bool, usize) {
        (self.consumed && self.executable, self.consumed, self.end)
    }

    /// Text of a named argument.
    pub fn arg<'a>(&self, tree: &Tree, input: &'a str, name: &str) -> Option<&'a str> {
        self.steps
            .iter()
            .find_map(|s| match &tree.nodes[s.node].kind {
                CommandNodeKind::Argument { name: n, .. } if n == name => {
                    Some(&input[s.start..s.end])
                }
                _ => None,
            })
    }

    /// Whether a literal was matched.
    pub fn has(&self, tree: &Tree, literal: &str) -> bool {
        self.steps.iter().any(
            |s| matches!(&tree.nodes[s.node].kind, CommandNodeKind::Literal(l) if l == literal),
        )
    }

    /// Name of the command after following an alias redirect.
    pub fn command<'t>(&self, tree: &'t Tree) -> Option<&'t str> {
        let first = self.steps.first()?.node;
        let node = match tree.nodes[first].redirect {
            Some(r) if r as usize != tree.root => r as usize,
            _ => first,
        };
        match &tree.nodes[node].kind {
            CommandNodeKind::Literal(l) => Some(l),
            _ => None,
        }
    }
}

/// Matches a command line without its slash against a tree.
pub fn walk(tree: &Tree, input: &str) -> Walk {
    let mut steps = Vec::new();
    descend(tree, tree.root, input, 0, &mut steps)
}

fn children_of(tree: &Tree, node: usize) -> usize {
    tree.nodes[node].redirect.map_or(node, |r| r as usize)
}

fn descend(tree: &Tree, node: usize, input: &str, pos: usize, steps: &mut Vec<Step>) -> Walk {
    let here = Walk {
        steps: steps.clone(),
        end: pos,
        consumed: pos >= input.len(),
        executable: tree.nodes[node].executable,
    };
    if pos >= input.len() {
        return here;
    }
    let parent = children_of(tree, node);
    let word = input[pos..].split(' ').next().unwrap_or("");
    let relevant: Vec<usize> = match tree.literal(parent, word) {
        Some(l) => vec![l],
        None => tree
            .children(parent)
            .filter(|&c| matches!(tree.nodes[c].kind, CommandNodeKind::Argument { .. }))
            .collect(),
    };
    let mut best: Option<Walk> = None;
    for c in relevant {
        let Some(end) = match_node(tree, c, input, pos) else {
            continue;
        };
        steps.push(Step {
            node: c,
            start: pos,
            end,
        });
        let candidate = if end >= input.len() {
            Walk {
                steps: steps.clone(),
                end,
                consumed: true,
                executable: tree.nodes[c].executable,
            }
        } else if input.as_bytes()[end] == b' ' {
            descend(tree, c, input, end + 1, steps)
        } else {
            Walk {
                steps: steps.clone(),
                end,
                consumed: false,
                executable: false,
            }
        };
        steps.pop();
        if best.as_ref().is_none_or(|b| candidate.score() > b.score()) {
            best = Some(candidate);
        }
    }
    best.unwrap_or(here)
}

/// End offset of a node match starting at pos.
pub fn match_node(tree: &Tree, node: usize, input: &str, pos: usize) -> Option<usize> {
    let mut r = Reader::new(input, pos);
    match &tree.nodes[node].kind {
        CommandNodeKind::Root => None,
        CommandNodeKind::Literal(l) => {
            let rest = r.rest();
            (rest.starts_with(l.as_str())
                && matches!(rest.as_bytes().get(l.len()), None | Some(b' ')))
            .then(|| pos + l.len())
        }
        CommandNodeKind::Argument { parser, .. } => parse_argument(parser, &mut r)
            .then_some(r.pos)
            .filter(|&e| e > pos),
    }
}

// Consumes one argument and checks its basic shape.
fn parse_argument(parser: &ArgumentParser, r: &mut Reader) -> bool {
    match parser {
        ArgumentParser::Integer { min, max } => {
            let v = r.number().parse::<i32>();
            v.is_ok_and(|v| min.is_none_or(|m| v >= m) && max.is_none_or(|m| v <= m))
        }
        ArgumentParser::Long { min, max } => {
            let v = r.number().parse::<i64>();
            v.is_ok_and(|v| min.is_none_or(|m| v >= m) && max.is_none_or(|m| v <= m))
        }
        ArgumentParser::Float { min, max } => {
            let v = r.number().parse::<f32>();
            v.is_ok_and(|v| min.is_none_or(|m| v >= m) && max.is_none_or(|m| v <= m))
        }
        ArgumentParser::Double { min, max } => {
            let v = r.number().parse::<f64>();
            v.is_ok_and(|v| min.is_none_or(|m| v >= m) && max.is_none_or(|m| v <= m))
        }
        ArgumentParser::String(StringKind::SingleWord) => !r.unquoted().is_empty(),
        ArgumentParser::String(StringKind::QuotablePhrase) => r.string().is_some(),
        ArgumentParser::String(StringKind::GreedyPhrase) => {
            r.take_rest();
            true
        }
        ArgumentParser::Entity { .. } => entity_token(r.token()),
        ArgumentParser::ScoreHolder { .. } => !r.token().is_empty(),
        ArgumentParser::Time { min, max } => crate::args::ticks(r.token())
            .is_some_and(|t| min.is_none_or(|m| t >= m) && max.is_none_or(|m| t <= m)),
        ArgumentParser::Coords { kind, .. } => coords(r, kind.dims()),
        ArgumentParser::Plain(p) => match p {
            PlainParser::Bool => matches!(r.unquoted(), "true" | "false"),
            // Like GameProfileArgument a name runs to the next space.
            PlainParser::GameProfile if r.peek() != Some('@') => {
                let mut any = false;
                while r.peek().is_some_and(|c| c != ' ') {
                    r.skip();
                    any = true;
                }
                any
            }
            PlainParser::GameProfile => entity_token(r.token()),
            PlainParser::BlockPos => coords(r, 3),
            PlainParser::ColumnPos | PlainParser::Rotation => coords(r, 2),
            PlainParser::Gamemode => crate::args::GameMode::parse(r.unquoted()).is_some(),
            PlainParser::Message => {
                r.take_rest();
                true
            }
            _ => !r.token().is_empty(),
        },
        _ => !r.token().is_empty(),
    }
}

fn entity_token(t: &str) -> bool {
    !t.is_empty()
        && (t.starts_with('@')
            || t.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'))
}

fn coords(r: &mut Reader, n: usize) -> bool {
    for i in 0..n {
        if i > 0 {
            if r.peek() != Some(' ') {
                return false;
            }
            r.skip();
        }
        let t = r.token();
        if crate::args::Coord::parse(t).is_none() {
            return false;
        }
    }
    true
}
