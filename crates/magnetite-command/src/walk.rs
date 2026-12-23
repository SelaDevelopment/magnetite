use crate::argument::Rules;
use crate::reader::{ParseError, Reader};
use crate::tree::Tree;
use magnetite_protocol::types::command::CommandNodeKind;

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
    /// Why no argument fit at the end.
    pub errors: Vec<ParseError>,
}

impl Walk {
    fn score(&self) -> (bool, bool) {
        (self.consumed, self.errors.is_empty())
    }

    /// Why the line can't run.
    pub fn error(&self) -> Option<ParseError> {
        if self.consumed && self.executable {
            return None;
        }
        if let ([only], false) = (&self.errors[..], self.consumed) {
            return Some(only.clone());
        }
        let key = if self.steps.is_empty() || self.consumed {
            "command.unknown.command"
        } else {
            "command.unknown.argument"
        };
        Some(ParseError::new(self.end, key, vec![]))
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
    walk_for(&Rules::PLAIN, tree, input)
}

/// Matches a command line for a source with its own rules.
pub fn walk_for(rules: &Rules, tree: &Tree, input: &str) -> Walk {
    descend(rules, tree, tree.root, input, 0, &mut Vec::new())
}

/// Most nodes one command line may match.
pub(crate) const MAX_STEPS: usize = 512;

fn children_of(tree: &Tree, node: usize) -> usize {
    tree.nodes[node].redirect.map_or(node, |r| r as usize)
}

// A step that can't be read adds the reason to the errors.
fn step(
    rules: &Rules,
    tree: &Tree,
    node: usize,
    input: &str,
    pos: usize,
    errors: &mut Vec<ParseError>,
) -> Option<Step> {
    let mut r = Reader::new(input, pos);
    let read = match &tree.nodes[node].kind {
        CommandNodeKind::Root => return None,
        CommandNodeKind::Literal(l) => {
            r.pos += l.len();
            Ok(())
        }
        CommandNodeKind::Argument { parser, .. } => crate::argument::read(rules, parser, &mut r),
    };
    let read = read.and_then(|()| match r.peek() {
        None | Some(' ') => Ok(()),
        Some(_) => Err(r.error("command.expected.separator")),
    });
    if let Err(e) = read {
        errors.push(e);
        return None;
    }
    Some(Step {
        node,
        start: pos,
        end: r.pos,
    })
}

fn descend(
    rules: &Rules,
    tree: &Tree,
    node: usize,
    input: &str,
    pos: usize,
    steps: &mut Vec<Step>,
) -> Walk {
    if steps.len() >= MAX_STEPS {
        return Walk {
            steps: steps.clone(),
            end: pos,
            consumed: false,
            executable: false,
            errors: Vec::new(),
        };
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
    let mut errors = Vec::new();
    let mut best: Option<Walk> = None;
    for c in relevant {
        let Some(found) = step(rules, tree, c, input, pos, &mut errors) else {
            continue;
        };
        let end = found.end;
        steps.push(found);
        // Brigadier only goes on when a char follows the space.
        let redirect = tree.nodes[c].redirect.is_some();
        let candidate = if end + usize::from(!redirect) < input.len() {
            descend(rules, tree, c, input, end + 1, steps)
        } else {
            Walk {
                steps: steps.clone(),
                end,
                consumed: end >= input.len(),
                executable: tree.nodes[c].executable,
                errors: Vec::new(),
            }
        };
        steps.pop();
        if best.as_ref().is_none_or(|b| candidate.score() > b.score()) {
            best = Some(candidate);
        }
    }
    best.unwrap_or_else(|| Walk {
        steps: steps.clone(),
        end: pos,
        consumed: pos >= input.len(),
        executable: tree.nodes[node].executable,
        errors,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endless_command_chains_are_refused() {
        let tree = Tree::vanilla(4);
        let line = |n: usize| format!("execute{} run help", " as @s".repeat(n));
        assert!(walk(tree, &line(100)).consumed);
        let long = walk(tree, &line(4500));
        assert!(!long.consumed && long.error().is_some());
    }
}
