// A port of the Java hash set so iteration order matches vanilla for block positions.

use super::pos::Pos;

const TREEIFY: usize = 8;
const UNTREEIFY: usize = 6;
const MIN_TREEIFY_CAPACITY: usize = 64;

type Link = Option<usize>;

#[derive(Clone)]
struct Node {
    hash: i32,
    key: Pos,
    next: Link,
    prev: Link,
    parent: Link,
    left: Link,
    right: Link,
    red: bool,
    tree: bool,
}

/// A set of positions iterating like a Java hash set.
#[derive(Clone)]
pub struct JSet {
    table: Vec<Link>,
    nodes: Vec<Node>,
    size: usize,
    threshold: usize,
}

impl Default for JSet {
    fn default() -> Self {
        JSet::new()
    }
}

fn spread(q: Pos) -> i32 {
    let h =
        q.y.wrapping_add(q.z.wrapping_mul(31))
            .wrapping_mul(31)
            .wrapping_add(q.x);
    h ^ (((h as u32) >> 16) as i32)
}

// Vec3i ordering used by the tree bins when hashes are equal.
fn compare(a: Pos, b: Pos) -> i32 {
    let c = if a.y == b.y {
        if a.z == b.z {
            a.x.cmp(&b.x)
        } else {
            a.z.cmp(&b.z)
        }
    } else {
        a.y.cmp(&b.y)
    };
    c as i32
}

impl JSet {
    /// An empty set with the default capacity.
    pub fn new() -> Self {
        JSet {
            table: Vec::new(),
            nodes: Vec::new(),
            size: 0,
            threshold: 0,
        }
    }

    /// True when empty.
    pub fn is_empty(&self) -> bool {
        self.size == 0
    }

    fn new_node(&mut self, hash: i32, key: Pos, next: Link) -> usize {
        self.nodes.push(Node {
            hash,
            key,
            next,
            prev: None,
            parent: None,
            left: None,
            right: None,
            red: false,
            tree: false,
        });
        self.nodes.len() - 1
    }

    /// True when the position is in the set.
    pub fn contains(&self, q: Pos) -> bool {
        if self.table.is_empty() {
            return false;
        }
        let h = spread(q);
        let mut e = self.table[(self.table.len() - 1) & (h as u32 as usize)];
        while let Some(i) = e {
            if self.nodes[i].hash == h && self.nodes[i].key == q {
                return true;
            }
            e = self.nodes[i].next;
        }
        false
    }

    /// Adds a position.
    pub fn insert(&mut self, q: Pos) {
        let h = spread(q);
        if self.table.is_empty() {
            self.resize();
        }
        let n = self.table.len();
        let idx = (n - 1) & (h as u32 as usize);
        match self.table[idx] {
            None => {
                let nn = self.new_node(h, q, None);
                self.table[idx] = Some(nn);
            }
            Some(first) => {
                if self.nodes[first].hash == h && self.nodes[first].key == q {
                    return;
                }
                if self.nodes[first].tree {
                    if !self.put_tree_val(first, h, q) {
                        return;
                    }
                } else {
                    let mut p = first;
                    let mut bin = 0;
                    loop {
                        match self.nodes[p].next {
                            None => {
                                let nn = self.new_node(h, q, None);
                                self.nodes[p].next = Some(nn);
                                if bin >= TREEIFY - 1 {
                                    self.treeify_bin(h);
                                }
                                break;
                            }
                            Some(e) => {
                                if self.nodes[e].hash == h && self.nodes[e].key == q {
                                    return;
                                }
                                p = e;
                            }
                        }
                        bin += 1;
                    }
                }
            }
        }
        self.size += 1;
        if self.size > self.threshold {
            self.resize();
        }
    }

    fn resize(&mut self) {
        let old_cap = self.table.len();
        let new_cap = if old_cap == 0 { 16 } else { old_cap << 1 };
        self.threshold = new_cap * 3 / 4;
        if old_cap == 0 {
            self.table = vec![None; new_cap];
            return;
        }
        let old = std::mem::replace(&mut self.table, vec![None; new_cap]);
        for (j, head) in old.into_iter().enumerate() {
            let Some(e) = head else {
                continue;
            };
            if self.nodes[e].next.is_none() {
                let i = (self.nodes[e].hash as u32 as usize) & (new_cap - 1);
                self.table[i] = Some(e);
            } else if self.nodes[e].tree {
                self.split(e, j, old_cap);
            } else {
                let (mut lo_head, mut lo_tail, mut hi_head, mut hi_tail): (Link, Link, Link, Link) =
                    (None, None, None, None);
                let mut cur = Some(e);
                while let Some(c) = cur {
                    let next = self.nodes[c].next;
                    if (self.nodes[c].hash as u32 as usize) & old_cap == 0 {
                        match lo_tail {
                            None => lo_head = Some(c),
                            Some(t) => self.nodes[t].next = Some(c),
                        }
                        lo_tail = Some(c);
                    } else {
                        match hi_tail {
                            None => hi_head = Some(c),
                            Some(t) => self.nodes[t].next = Some(c),
                        }
                        hi_tail = Some(c);
                    }
                    cur = next;
                }
                if let Some(t) = lo_tail {
                    self.nodes[t].next = None;
                    self.table[j] = lo_head;
                }
                if let Some(t) = hi_tail {
                    self.nodes[t].next = None;
                    self.table[j + old_cap] = hi_head;
                }
            }
        }
    }

    fn treeify_bin(&mut self, hash: i32) {
        let n = self.table.len();
        if n < MIN_TREEIFY_CAPACITY {
            self.resize();
            return;
        }
        let index = (n - 1) & (hash as u32 as usize);
        let mut e = self.table[index];
        let (mut hd, mut tl): (Link, Link) = (None, None);
        while let Some(c) = e {
            let next = self.nodes[c].next;
            self.nodes[c].tree = true;
            self.nodes[c].prev = tl;
            match tl {
                None => hd = Some(c),
                Some(t) => self.nodes[t].next = Some(c),
            }
            tl = Some(c);
            e = next;
        }
        self.table[index] = hd;
        if let Some(h) = hd {
            self.treeify(h);
        }
    }

    fn untreeify(&mut self, head: usize) -> usize {
        let mut cur = Some(head);
        while let Some(c) = cur {
            self.nodes[c].tree = false;
            self.nodes[c].parent = None;
            self.nodes[c].left = None;
            self.nodes[c].right = None;
            self.nodes[c].prev = None;
            cur = self.nodes[c].next;
        }
        head
    }

    fn split(&mut self, b: usize, index: usize, bit: usize) {
        let (mut lo_head, mut lo_tail, mut hi_head, mut hi_tail): (Link, Link, Link, Link) =
            (None, None, None, None);
        let (mut lc, mut hc) = (0, 0);
        let mut e = Some(b);
        while let Some(c) = e {
            let next = self.nodes[c].next;
            self.nodes[c].next = None;
            if (self.nodes[c].hash as u32 as usize) & bit == 0 {
                self.nodes[c].prev = lo_tail;
                match lo_tail {
                    None => lo_head = Some(c),
                    Some(t) => self.nodes[t].next = Some(c),
                }
                lo_tail = Some(c);
                lc += 1;
            } else {
                self.nodes[c].prev = hi_tail;
                match hi_tail {
                    None => hi_head = Some(c),
                    Some(t) => self.nodes[t].next = Some(c),
                }
                hi_tail = Some(c);
                hc += 1;
            }
            e = next;
        }
        if let Some(l) = lo_head {
            if lc <= UNTREEIFY {
                self.table[index] = Some(self.untreeify(l));
            } else {
                self.table[index] = Some(l);
                if hi_head.is_some() {
                    self.treeify(l);
                }
            }
        }
        if let Some(h) = hi_head {
            if hc <= UNTREEIFY {
                self.table[index + bit] = Some(self.untreeify(h));
            } else {
                self.table[index + bit] = Some(h);
                if lo_head.is_some() {
                    self.treeify(h);
                }
            }
        }
    }

    fn root_of(&self, mut r: usize) -> usize {
        while let Some(p) = self.nodes[r].parent {
            r = p;
        }
        r
    }

    fn treeify(&mut self, head: usize) {
        let mut root: Link = None;
        let mut x = Some(head);
        while let Some(xi) = x {
            let next = self.nodes[xi].next;
            self.nodes[xi].left = None;
            self.nodes[xi].right = None;
            match root {
                None => {
                    self.nodes[xi].parent = None;
                    self.nodes[xi].red = false;
                    root = Some(xi);
                }
                Some(r) => {
                    let (k, h) = (self.nodes[xi].key, self.nodes[xi].hash);
                    let mut p = r;
                    loop {
                        let ph = self.nodes[p].hash;
                        let dir = if ph > h {
                            -1
                        } else if ph < h {
                            1
                        } else {
                            let d = compare(k, self.nodes[p].key);
                            if d == 0 { -1 } else { d }
                        };
                        let xp = p;
                        let child = if dir <= 0 {
                            self.nodes[p].left
                        } else {
                            self.nodes[p].right
                        };
                        match child {
                            Some(c) => p = c,
                            None => {
                                self.nodes[xi].parent = Some(xp);
                                if dir <= 0 {
                                    self.nodes[xp].left = Some(xi);
                                } else {
                                    self.nodes[xp].right = Some(xi);
                                }
                                root = Some(self.balance_insertion(r, xi));
                                break;
                            }
                        }
                    }
                }
            }
            x = next;
        }
        if let Some(r) = root {
            self.move_root_to_front(r);
        }
    }

    fn move_root_to_front(&mut self, root: usize) {
        let n = self.table.len();
        let index = (n - 1) & (self.nodes[root].hash as u32 as usize);
        let first = self.table[index];
        if first != Some(root) {
            self.table[index] = Some(root);
            let rp = self.nodes[root].prev;
            let rn = self.nodes[root].next;
            if let Some(rn) = rn {
                self.nodes[rn].prev = rp;
            }
            if let Some(rp) = rp {
                self.nodes[rp].next = rn;
            }
            if let Some(f) = first {
                self.nodes[f].prev = Some(root);
            }
            self.nodes[root].next = first;
            self.nodes[root].prev = None;
        }
    }

    fn put_tree_val(&mut self, first: usize, h: i32, k: Pos) -> bool {
        let root = if self.nodes[first].parent.is_some() {
            self.root_of(first)
        } else {
            first
        };
        let mut p = root;
        loop {
            let ph = self.nodes[p].hash;
            let dir = if ph > h {
                -1
            } else if ph < h {
                1
            } else if self.nodes[p].key == k {
                return false;
            } else {
                let d = compare(k, self.nodes[p].key);
                if d == 0 { -1 } else { d }
            };
            let xp = p;
            let child = if dir <= 0 {
                self.nodes[p].left
            } else {
                self.nodes[p].right
            };
            match child {
                Some(c) => p = c,
                None => {
                    let xpn = self.nodes[xp].next;
                    let x = self.new_node(h, k, xpn);
                    self.nodes[x].tree = true;
                    if dir <= 0 {
                        self.nodes[xp].left = Some(x);
                    } else {
                        self.nodes[xp].right = Some(x);
                    }
                    self.nodes[xp].next = Some(x);
                    self.nodes[x].parent = Some(xp);
                    self.nodes[x].prev = Some(xp);
                    if let Some(xpn) = xpn {
                        self.nodes[xpn].prev = Some(x);
                    }
                    let new_root = self.balance_insertion(root, x);
                    self.move_root_to_front(new_root);
                    return true;
                }
            }
        }
    }

    fn rotate_left(&mut self, mut root: usize, p: usize) -> usize {
        if let Some(r) = self.nodes[p].right {
            let rl = self.nodes[r].left;
            self.nodes[p].right = rl;
            if let Some(rl) = rl {
                self.nodes[rl].parent = Some(p);
            }
            let pp = self.nodes[p].parent;
            self.nodes[r].parent = pp;
            match pp {
                None => {
                    root = r;
                    self.nodes[r].red = false;
                }
                Some(pp) => {
                    if self.nodes[pp].left == Some(p) {
                        self.nodes[pp].left = Some(r);
                    } else {
                        self.nodes[pp].right = Some(r);
                    }
                }
            }
            self.nodes[r].left = Some(p);
            self.nodes[p].parent = Some(r);
        }
        root
    }

    fn rotate_right(&mut self, mut root: usize, p: usize) -> usize {
        if let Some(l) = self.nodes[p].left {
            let lr = self.nodes[l].right;
            self.nodes[p].left = lr;
            if let Some(lr) = lr {
                self.nodes[lr].parent = Some(p);
            }
            let pp = self.nodes[p].parent;
            self.nodes[l].parent = pp;
            match pp {
                None => {
                    root = l;
                    self.nodes[l].red = false;
                }
                Some(pp) => {
                    if self.nodes[pp].right == Some(p) {
                        self.nodes[pp].right = Some(l);
                    } else {
                        self.nodes[pp].left = Some(l);
                    }
                }
            }
            self.nodes[l].right = Some(p);
            self.nodes[p].parent = Some(l);
        }
        root
    }

    fn balance_insertion(&mut self, mut root: usize, mut x: usize) -> usize {
        self.nodes[x].red = true;
        loop {
            let Some(mut xp) = self.nodes[x].parent else {
                self.nodes[x].red = false;
                return x;
            };
            let Some(xpp0) = self.nodes[xp].parent else {
                return root;
            };
            if !self.nodes[xp].red {
                return root;
            }
            let mut xpp = Some(xpp0);
            let xppl = self.nodes[xpp0].left;
            if Some(xp) == xppl {
                let xppr = self.nodes[xpp0].right;
                if let Some(r) = xppr.filter(|r| self.nodes[*r].red) {
                    self.nodes[r].red = false;
                    self.nodes[xp].red = false;
                    self.nodes[xpp0].red = true;
                    x = xpp0;
                } else {
                    if Some(x) == self.nodes[xp].right {
                        x = xp;
                        root = self.rotate_left(root, x);
                        xp = self.nodes[x].parent.unwrap_or(x);
                        xpp = self.nodes[xp].parent;
                    }
                    self.nodes[xp].red = false;
                    if let Some(g) = xpp {
                        self.nodes[g].red = true;
                        root = self.rotate_right(root, g);
                    }
                }
            } else if let Some(l) = xppl.filter(|l| self.nodes[*l].red) {
                self.nodes[l].red = false;
                self.nodes[xp].red = false;
                self.nodes[xpp0].red = true;
                x = xpp0;
            } else {
                if Some(x) == self.nodes[xp].left {
                    x = xp;
                    root = self.rotate_right(root, x);
                    xp = self.nodes[x].parent.unwrap_or(x);
                    xpp = self.nodes[xp].parent;
                }
                self.nodes[xp].red = false;
                if let Some(g) = xpp {
                    self.nodes[g].red = true;
                    root = self.rotate_left(root, g);
                }
            }
        }
    }

    /// Removes a position, tree bins are unlinked without rebalancing.
    pub fn remove(&mut self, q: Pos) {
        if self.table.is_empty() {
            return;
        }
        let h = spread(q);
        let idx = (self.table.len() - 1) & (h as u32 as usize);
        let mut prev: Link = None;
        let mut e = self.table[idx];
        while let Some(i) = e {
            if self.nodes[i].hash == h && self.nodes[i].key == q {
                let next = self.nodes[i].next;
                match prev {
                    None => self.table[idx] = next,
                    Some(p) => self.nodes[p].next = next,
                }
                if let Some(n) = next {
                    self.nodes[n].prev = prev;
                }
                self.size -= 1;
                return;
            }
            prev = Some(i);
            e = self.nodes[i].next;
        }
    }

    /// First position in iteration order.
    pub fn first(&self) -> Option<Pos> {
        self.table.iter().find_map(|h| h.map(|i| self.nodes[i].key))
    }

    /// Positions in iteration order.
    pub fn to_vec(&self) -> Vec<Pos> {
        let mut out = Vec::with_capacity(self.size);
        for head in &self.table {
            let mut e = *head;
            while let Some(i) = e {
                out.push(self.nodes[i].key);
                e = self.nodes[i].next;
            }
        }
        out
    }
}
