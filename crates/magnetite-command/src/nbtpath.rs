use crate::dispatch::CommandError;
use crate::lang::{text, tr};
use crate::reader::{ReadResult, Reader};
use crate::snbt;
use magnetite_nbt::{Compound, Tag};

/// One step of an NBT path.
#[derive(Debug, Clone, PartialEq)]
enum Node {
    Root(Tag),
    Child(String),
    MatchChild(String, Tag),
    Index(i32),
    All,
    MatchElement(Tag),
}

/// A parsed NBT path.
#[derive(Debug, Clone, PartialEq)]
pub struct NbtPath {
    original: String,
    nodes: Vec<Node>,
    ends: Vec<usize>,
}

fn err(key: &str) -> CommandError {
    tr(key, vec![]).into()
}

fn name_char(c: char) -> bool {
    !matches!(c, ' ' | '"' | '\'' | '[' | ']' | '.' | '{' | '}')
}

impl NbtPath {
    /// Parses a path argument text.
    pub fn parse(s: &str) -> Result<NbtPath, CommandError> {
        let mut r = Reader::new(s, 0);
        let found = Self::read(&mut r)?;
        if r.can_read() {
            return Err(r.error("command.expected.separator").into());
        }
        Ok(found)
    }

    /// Reads a path up to the next space.
    pub fn read(r: &mut Reader) -> ReadResult<NbtPath> {
        let start = r.pos;
        let mut nodes = Vec::new();
        let mut ends = Vec::new();
        while let Some(c) = r.peek().filter(|&c| c != ' ') {
            nodes.push(read_node(r, c, nodes.is_empty())?);
            ends.push(r.pos - start);
            if !matches!(r.peek(), None | Some(' ' | '[' | '{')) {
                r.expect('.')?;
            }
        }
        Ok(NbtPath {
            original: r.s[start..r.pos].to_owned(),
            nodes,
            ends,
        })
    }

    /// The path as typed.
    pub fn text(&self) -> &str {
        &self.original
    }

    fn not_found(&self, node: usize) -> CommandError {
        tr(
            "arguments.nbtpath.nothing_found",
            vec![text(
                &self.original[..self.ends[node].min(self.original.len())],
            )],
        )
        .into()
    }

    /// All matching tags.
    pub fn get(&self, root: &Tag) -> Result<Vec<Tag>, CommandError> {
        let mut cur: Vec<&Tag> = vec![root];
        for (i, n) in self.nodes.iter().enumerate() {
            let mut next = Vec::new();
            for t in cur {
                get_node(n, t, &mut next);
            }
            if next.is_empty() {
                return Err(self.not_found(i));
            }
            cur = next;
        }
        Ok(cur.into_iter().cloned().collect())
    }

    /// How many tags match.
    pub fn count_matching(&self, root: &Tag) -> usize {
        let mut cur: Vec<&Tag> = vec![root];
        for n in &self.nodes {
            let mut next = Vec::new();
            for t in cur {
                get_node(n, t, &mut next);
            }
            if next.is_empty() {
                return 0;
            }
            cur = next;
        }
        cur.len()
    }

    /// Sets the matching tags.
    pub fn set(&self, root: &mut Tag, value: &Tag) -> Result<i32, CommandError> {
        if snbt::too_deep(value, self.nodes.len()) {
            return Err(err("arguments.nbtpath.too_deep"));
        }
        let Some((last, parents)) = self.nodes.split_last() else {
            return Ok(0);
        };
        let mut counts = vec![0usize; parents.len()];
        let mut changed = 0;
        let want = preferred(last);
        walk_mut(root, parents, Some(&want), 0, &mut counts, &mut |t| {
            changed += set_node(last, t, value)
        });
        if let Some(i) = counts.iter().position(|&c| c == 0) {
            return Err(self.not_found(i));
        }
        Ok(changed)
    }

    /// Inserts values into the lists at this path.
    pub fn insert(&self, index: i32, root: &mut Tag, values: &[Tag]) -> Result<i32, CommandError> {
        for v in values {
            if snbt::too_deep(v, self.nodes.len()) {
                return Err(err("arguments.nbtpath.too_deep"));
            }
        }
        let mut counts = vec![0usize; self.nodes.len()];
        let mut modified = 0;
        let mut failure: Option<CommandError> = None;
        let want = Tag::List(Vec::new());
        walk_mut(root, &self.nodes, Some(&want), 0, &mut counts, &mut |t| {
            if failure.is_some() {
                return;
            }
            let Tag::List(list) = t else {
                failure =
                    Some(tr("commands.data.modify.expected_list", vec![snbt::pretty(t)]).into());
                return;
            };
            let mut at = if index < 0 {
                list.len() as i64 + index as i64 + 1
            } else {
                index as i64
            };
            let mut did = false;
            #[allow(clippy::explicit_counter_loop)]
            for v in values {
                if at < 0 || at as usize > list.len() {
                    failure = Some(
                        tr(
                            "commands.data.modify.invalid_index",
                            vec![text(at.to_string())],
                        )
                        .into(),
                    );
                    return;
                }
                list.insert(at as usize, v.clone());
                at += 1;
                did = true;
            }
            if did {
                modified += 1;
            }
        });
        if let Some(e) = failure {
            return Err(e);
        }
        if let Some(i) = counts.iter().position(|&c| c == 0) {
            return Err(self.not_found(i));
        }
        Ok(modified)
    }

    /// Merges a compound into every compound at this path.
    pub fn merge_into(&self, root: &mut Tag, source: &Compound) -> Result<i32, CommandError> {
        let deep = self.nodes.len() + 1;
        if deep > 512 || source.values().any(|v| snbt::too_deep(v, deep)) {
            return Err(err("arguments.nbtpath.too_deep"));
        }
        let mut counts = vec![0usize; self.nodes.len()];
        let mut changed = 0;
        let mut failure: Option<CommandError> = None;
        let want = Tag::Compound(Compound::new());
        walk_mut(root, &self.nodes, Some(&want), 0, &mut counts, &mut |t| {
            let Tag::Compound(c) = t else {
                failure.get_or_insert_with(|| {
                    tr(
                        "commands.data.modify.expected_object",
                        vec![snbt::pretty(t)],
                    )
                    .into()
                });
                return;
            };
            let before = c.clone();
            snbt::merge(c, source);
            if before != *c {
                changed += 1;
            }
        });
        if let Some(e) = failure {
            return Err(e);
        }
        if let Some(i) = counts.iter().position(|&c| c == 0) {
            return Err(self.not_found(i));
        }
        Ok(changed)
    }

    /// Removes the matching tags and returns how many.
    pub fn remove(&self, root: &mut Tag) -> i32 {
        let Some((last, parents)) = self.nodes.split_last() else {
            return 0;
        };
        let mut counts = vec![0usize; parents.len()];
        let mut removed = 0;
        walk_mut(root, parents, None, 0, &mut counts, &mut |t| {
            removed += remove_node(last, t)
        });
        removed
    }
}

fn read_node(r: &mut Reader, next: char, first: bool) -> ReadResult<Node> {
    let pattern = |r: &mut Reader| snbt::read_compound(r).map(Tag::Compound);
    let name = match next {
        '"' | '\'' => r.string()?,
        '[' => {
            r.skip();
            return Ok(match r.peek() {
                Some('{') => {
                    let wanted = pattern(r)?;
                    r.expect(']')?;
                    Node::MatchElement(wanted)
                }
                Some(']') => {
                    r.skip();
                    Node::All
                }
                _ => {
                    let index = r.number("int")?;
                    r.expect(']')?;
                    Node::Index(index)
                }
            });
        }
        '{' if first => return pattern(r).map(Node::Root),
        '{' => String::new(),
        _ => r.read_while(name_char).to_owned(),
    };
    if name.is_empty() {
        return Err(r.error("arguments.nbtpath.node.invalid"));
    }
    if r.peek() == Some('{') {
        return Ok(Node::MatchChild(name, pattern(r)?));
    }
    Ok(Node::Child(name))
}

// The tag created for a missing parent of this node.
fn preferred(n: &Node) -> Tag {
    match n {
        Node::Index(_) | Node::All | Node::MatchElement(_) => Tag::List(Vec::new()),
        _ => Tag::Compound(Compound::new()),
    }
}

fn get_node<'a>(n: &Node, t: &'a Tag, out: &mut Vec<&'a Tag>) {
    match (n, t) {
        (Node::Root(p), Tag::Compound(_)) if snbt::matches(p, Some(t)) => {
            out.push(t);
        }
        (Node::Child(k), Tag::Compound(c)) => out.extend(c.get(k)),
        (Node::MatchChild(k, p), Tag::Compound(c)) => {
            if let Some(v) = c.get(k).filter(|v| snbt::matches(p, Some(v))) {
                out.push(v);
            }
        }
        (Node::Index(i), Tag::List(l)) => {
            let n = l.len() as i64;
            let at = if *i < 0 { n + *i as i64 } else { *i as i64 };
            if (0..n).contains(&at) {
                out.push(&l[at as usize]);
            }
        }
        (Node::All, Tag::List(l)) => out.extend(l.iter()),
        (Node::MatchElement(p), Tag::List(l)) => {
            out.extend(l.iter().filter(|e| snbt::matches(p, Some(e))));
        }
        _ => {}
    }
}

// Walks down the nodes with mutable access.
fn walk_mut(
    t: &mut Tag,
    nodes: &[Node],
    last_child: Option<&Tag>,
    depth: usize,
    counts: &mut [usize],
    f: &mut dyn FnMut(&mut Tag),
) {
    let Some((n, rest)) = nodes.split_first() else {
        f(t);
        return;
    };
    let create: Option<Tag> = last_child.map(|l| rest.first().map_or_else(|| l.clone(), preferred));
    let mut go = |c: &mut Tag, counts: &mut [usize]| {
        counts[depth] += 1;
        walk_mut(c, rest, last_child, depth + 1, counts, f);
    };
    if let Node::Root(p) = n {
        if matches!(t, Tag::Compound(_)) && snbt::matches(p, Some(&*t)) {
            go(t, counts);
        }
        return;
    }
    match (n, t) {
        (Node::Child(k), Tag::Compound(c)) => {
            if !c.contains_key(k)
                && let Some(new) = create
            {
                c.insert(k.clone(), new);
            }
            if let Some(v) = c.get_mut(k) {
                go(v, counts);
            }
        }
        (Node::MatchChild(k, p), Tag::Compound(c)) => {
            if !c.contains_key(k) && create.is_some() {
                c.insert(k.clone(), p.clone());
            }
            if let Some(v) = c.get_mut(k)
                && snbt::matches(p, Some(&*v))
            {
                go(v, counts);
            }
        }
        (Node::Index(i), Tag::List(l)) => {
            let n = l.len() as i64;
            let at = if *i < 0 { n + *i as i64 } else { *i as i64 };
            if (0..n).contains(&at) {
                go(&mut l[at as usize], counts);
            }
        }
        (Node::All, Tag::List(l)) => {
            if l.is_empty()
                && let Some(new) = create
            {
                l.push(new);
            }
            for e in l.iter_mut() {
                go(e, counts);
            }
        }
        (Node::MatchElement(p), Tag::List(l)) => {
            let mut found = false;
            for e in l.iter_mut() {
                if snbt::matches(p, Some(&*e)) {
                    found = true;
                    go(e, counts);
                }
            }
            if !found && create.is_some() {
                l.push(p.clone());
                if let Some(e) = l.last_mut() {
                    go(e, counts);
                }
            }
        }
        _ => {}
    }
}

fn set_node(n: &Node, parent: &mut Tag, value: &Tag) -> i32 {
    match (n, parent) {
        (Node::Child(k), Tag::Compound(c)) => {
            let old = c.insert(k.clone(), value.clone());
            i32::from(old.as_ref() != Some(value))
        }
        (Node::MatchChild(k, p), Tag::Compound(c))
            if snbt::matches(p, c.get(k)) && c.get(k) != Some(value) =>
        {
            c.insert(k.clone(), value.clone());
            1
        }
        (Node::Index(i), Tag::List(l)) => {
            let n = l.len() as i64;
            let at = if *i < 0 { n + *i as i64 } else { *i as i64 };
            if (0..n).contains(&at) && l[at as usize] != *value {
                l[at as usize] = value.clone();
                1
            } else {
                0
            }
        }
        (Node::All, Tag::List(l)) => {
            if l.is_empty() {
                l.push(value.clone());
                return 1;
            }
            let changed = l.iter().filter(|e| *e != value).count() as i32;
            if changed == 0 {
                return 0;
            }
            for e in l.iter_mut() {
                *e = value.clone();
            }
            changed
        }
        (Node::MatchElement(p), Tag::List(l)) => {
            if l.is_empty() {
                l.push(value.clone());
                return 1;
            }
            let mut changed = 0;
            for e in l.iter_mut() {
                if snbt::matches(p, Some(&*e)) && e != value {
                    *e = value.clone();
                    changed += 1;
                }
            }
            changed
        }
        _ => 0,
    }
}

fn remove_node(n: &Node, parent: &mut Tag) -> i32 {
    match (n, parent) {
        (Node::Child(k), Tag::Compound(c)) => i32::from(c.shift_remove(k).is_some()),
        (Node::MatchChild(k, p), Tag::Compound(c)) if snbt::matches(p, c.get(k)) => {
            c.shift_remove(k);
            1
        }
        (Node::Index(i), Tag::List(l)) => {
            let n = l.len() as i64;
            let at = if *i < 0 { n + *i as i64 } else { *i as i64 };
            if (0..n).contains(&at) {
                l.remove(at as usize);
                1
            } else {
                0
            }
        }
        (Node::All, Tag::List(l)) => {
            let n = l.len() as i32;
            l.clear();
            n
        }
        (Node::MatchElement(p), Tag::List(l)) => {
            let before = l.len();
            l.retain(|e| !snbt::matches(p, Some(e)));
            (before - l.len()) as i32
        }
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tag(s: &str) -> Tag {
        snbt::parse(s).unwrap()
    }

    #[test]
    fn gets_and_counts() {
        let t = tag("{a:{b:[1,2,3]},c:[{x:1},{x:2}]}");
        let p = NbtPath::parse("a.b[1]").unwrap();
        assert_eq!(p.get(&t).unwrap(), vec![Tag::Int(2)]);
        assert_eq!(NbtPath::parse("c[]").unwrap().count_matching(&t), 2);
        assert_eq!(NbtPath::parse("c[{x:2}]").unwrap().count_matching(&t), 1);
        assert_eq!(
            NbtPath::parse("a.b[-1]").unwrap().get(&t).unwrap()[0],
            Tag::Int(3)
        );
        assert!(NbtPath::parse("zz").unwrap().get(&t).is_err());
        assert_eq!(NbtPath::parse("{a:{}}").unwrap().count_matching(&t), 1);
    }

    #[test]
    fn sets_creates_and_removes() {
        let mut t = tag("{}");
        let p = NbtPath::parse("a.b.c").unwrap();
        assert_eq!(p.set(&mut t, &Tag::Int(5)).unwrap(), 1);
        assert_eq!(p.set(&mut t, &Tag::Int(5)).unwrap(), 0);
        assert_eq!(t, tag("{a:{b:{c:5}}}"));
        assert_eq!(p.remove(&mut t), 1);
        assert_eq!(t, tag("{a:{b:{}}}"));
    }

    #[test]
    fn inserts_into_lists() {
        let mut t = tag("{l:[1,2]}");
        let p = NbtPath::parse("l").unwrap();
        assert_eq!(p.insert(-1, &mut t, &[Tag::Int(3)]).unwrap(), 1);
        assert_eq!(p.insert(0, &mut t, &[Tag::Int(0)]).unwrap(), 1);
        assert_eq!(t, tag("{l:[0,1,2,3]}"));
        let q = NbtPath::parse("n").unwrap();
        assert_eq!(q.insert(0, &mut t, &[Tag::Int(9)]).unwrap(), 1);
        assert!(p.insert(10, &mut t, &[Tag::Int(1)]).is_err());
    }

    #[test]
    fn a_merge_deeper_than_saved_data_may_be_is_refused() {
        let Tag::Compound(source) = tag("{x:{y:1}}") else {
            panic!("a compound");
        };
        let path = |n: usize| NbtPath::parse(&vec!["a"; n].join(".")).unwrap();
        let mut t = tag("{}");
        assert_eq!(path(400).merge_into(&mut t, &source).unwrap(), 1);
        assert!(!snbt::too_deep(&t, 0));
        for n in [510, 512, 16_000] {
            let mut t = tag("{}");
            assert!(path(n).merge_into(&mut t, &source).is_err(), "{n}");
            assert_eq!(t, tag("{}"));
        }
    }
}
