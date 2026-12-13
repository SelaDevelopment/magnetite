use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};

const PARAMETER_COUNT: usize = 7;
const CHILDREN_PER_NODE: usize = 19;

/// Quantizes a climate value.
pub fn quantize_coord(coord: f32) -> i64 {
    (coord * 10000.0f32) as i64
}

/// A closed interval of quantized climate values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Parameter {
    /// Lower bound.
    pub min: i64,
    /// Upper bound.
    pub max: i64,
}

impl Parameter {
    /// Interval from float bounds.
    pub fn span(min: f32, max: f32) -> Self {
        Self {
            min: quantize_coord(min),
            max: quantize_coord(max),
        }
    }

    fn distance(&self, target: i64) -> i64 {
        let above = target - self.max + 1;
        let below = self.min - target;
        if above > 0 { above } else { below.max(0) }
    }

    fn union(&self, other: Option<&Parameter>) -> Parameter {
        match other {
            None => *self,
            Some(o) => Parameter {
                min: self.min.min(o.min),
                max: self.max.max(o.max),
            },
        }
    }
}

/// Climate parameters of a biome.
#[derive(Debug, Clone, Copy)]
pub struct ParameterPoint {
    /// Temperature, humidity, continentalness, erosion, depth, weirdness, offset.
    pub space: [Parameter; PARAMETER_COUNT],
}

/// A sampled climate point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TargetPoint {
    pub temperature: i64,
    pub humidity: i64,
    pub continentalness: i64,
    pub erosion: i64,
    pub depth: i64,
    pub weirdness: i64,
}

impl TargetPoint {
    /// Quantizes float climate values.
    pub fn from_floats(t: f32, h: f32, c: f32, e: f32, d: f32, w: f32) -> Self {
        Self {
            temperature: quantize_coord(t),
            humidity: quantize_coord(h),
            continentalness: quantize_coord(c),
            erosion: quantize_coord(e),
            depth: quantize_coord(d),
            weirdness: quantize_coord(w),
        }
    }

    fn to_array(self) -> [i64; PARAMETER_COUNT] {
        [
            self.temperature,
            self.humidity,
            self.continentalness,
            self.erosion,
            self.depth,
            self.weirdness,
            0,
        ]
    }
}

enum Node {
    Leaf {
        space: [Parameter; PARAMETER_COUNT],
        value: usize,
    },
    Sub {
        space: [Parameter; PARAMETER_COUNT],
        children: Vec<usize>,
    },
}

/// Search tree over parameter points.
pub struct RTree {
    nodes: Vec<Node>,
    root: usize,
    id: usize,
}

static NEXT_TREE_ID: AtomicUsize = AtomicUsize::new(1);

thread_local! {
    static LAST_RESULT: RefCell<HashMap<usize, usize>> = RefCell::new(HashMap::new());
}

struct Builder {
    nodes: Vec<Node>,
}

impl Builder {
    fn space(&self, n: usize) -> [Parameter; PARAMETER_COUNT] {
        match &self.nodes[n] {
            Node::Leaf { space, .. } | Node::Sub { space, .. } => *space,
        }
    }

    fn center(&self, n: usize, d: usize) -> i64 {
        let p = self.space(n)[d];
        (p.min + p.max) / 2
    }

    fn make_sub(&mut self, children: Vec<usize>) -> usize {
        let mut bounds: [Option<Parameter>; PARAMETER_COUNT] = [None; PARAMETER_COUNT];
        for &c in &children {
            let sp = self.space(c);
            for d in 0..PARAMETER_COUNT {
                bounds[d] = Some(sp[d].union(bounds[d].as_ref()));
            }
        }
        let mut space = [Parameter { min: 0, max: 0 }; PARAMETER_COUNT];
        for d in 0..PARAMETER_COUNT {
            space[d] = bounds[d].expect("sub tree needs children");
        }
        self.nodes.push(Node::Sub { space, children });
        self.nodes.len() - 1
    }

    fn sort(&self, nodes: &mut [usize], dimension: usize, absolute: bool) {
        nodes.sort_by(|&a, &b| {
            for k in 0..PARAMETER_COUNT {
                let d = (dimension + k) % PARAMETER_COUNT;
                let (mut ca, mut cb) = (self.center(a, d), self.center(b, d));
                if absolute {
                    ca = ca.abs();
                    cb = cb.abs();
                }
                let o = ca.cmp(&cb);
                if o != std::cmp::Ordering::Equal {
                    return o;
                }
            }
            std::cmp::Ordering::Equal
        });
    }

    fn cost(&self, n: usize) -> i64 {
        self.space(n).iter().map(|p| (p.max - p.min).abs()).sum()
    }

    fn bucketize(&mut self, nodes: &[usize], per_node: usize) -> Vec<usize> {
        let mut buckets = Vec::new();
        let mut children = Vec::new();
        let expected = (per_node as f64)
            .powf(((nodes.len() as f64 - 0.01).ln() / (per_node as f64).ln()).floor())
            as usize;
        for &c in nodes {
            children.push(c);
            if children.len() >= expected {
                buckets.push(self.make_sub(std::mem::take(&mut children)));
            }
        }
        if !children.is_empty() {
            buckets.push(self.make_sub(children));
        }
        buckets
    }

    fn build(&mut self, mut children: Vec<usize>, per_node: usize) -> usize {
        if children.len() == 1 {
            return children[0];
        }
        if children.len() <= per_node {
            let mags: Vec<i64> = children
                .iter()
                .map(|&c| {
                    let sp = self.space(c);
                    sp.iter().map(|p| ((p.min + p.max) / 2).abs()).sum()
                })
                .collect();
            let mut keyed: Vec<(i64, usize)> = mags.into_iter().zip(children).collect();
            keyed.sort_by_key(|k| k.0);
            return self.make_sub(keyed.into_iter().map(|k| k.1).collect());
        }
        let mut min_cost = i64::MAX;
        let mut min_dim = usize::MAX;
        let mut min_buckets: Vec<usize> = Vec::new();
        for d in 0..PARAMETER_COUNT {
            let mut sorted = children.clone();
            self.sort(&mut sorted, d, false);
            children = sorted;
            let buckets = self.bucketize(&children, per_node);
            let total: i64 = buckets.iter().map(|&b| self.cost(b)).sum();
            if min_cost > total {
                min_cost = total;
                min_dim = d;
                min_buckets = buckets;
            }
        }
        self.sort(&mut min_buckets, min_dim, true);
        let mut subs = Vec::new();
        for b in min_buckets {
            let kids = match &self.nodes[b] {
                Node::Sub { children, .. } => children.clone(),
                Node::Leaf { .. } => unreachable!("buckets are sub trees"),
            };
            subs.push(self.build(kids, per_node));
        }
        self.make_sub(subs)
    }
}

impl RTree {
    /// Builds a tree for the points, values are the point indices.
    pub fn new(points: &[ParameterPoint]) -> Self {
        assert!(
            !points.is_empty(),
            "Need at least one value to build the search tree."
        );
        let mut b = Builder { nodes: Vec::new() };
        let mut leaves = Vec::new();
        for (i, p) in points.iter().enumerate() {
            b.nodes.push(Node::Leaf {
                space: p.space,
                value: i,
            });
            leaves.push(b.nodes.len() - 1);
        }
        let root = b.build(leaves, CHILDREN_PER_NODE);
        Self {
            nodes: b.nodes,
            root,
            id: NEXT_TREE_ID.fetch_add(1, Ordering::Relaxed),
        }
    }

    fn space(&self, n: usize) -> &[Parameter; PARAMETER_COUNT] {
        match &self.nodes[n] {
            Node::Leaf { space, .. } | Node::Sub { space, .. } => space,
        }
    }

    fn distance(&self, n: usize, target: &[i64; PARAMETER_COUNT]) -> i64 {
        let sp = self.space(n);
        let mut d = 0i64;
        for i in 0..PARAMETER_COUNT {
            let x = sp[i].distance(target[i]);
            d += x * x;
        }
        d
    }

    fn search_node(
        &self,
        n: usize,
        target: &[i64; PARAMETER_COUNT],
        candidate: Option<usize>,
    ) -> Option<usize> {
        match &self.nodes[n] {
            Node::Leaf { .. } => Some(n),
            Node::Sub { children, .. } => {
                let mut min_distance = match candidate {
                    None => i64::MAX,
                    Some(c) => self.distance(c, target),
                };
                let mut closest = candidate;
                for &child in children {
                    let cd = self.distance(child, target);
                    if min_distance > cd {
                        let leaf = self.search_node(child, target, closest);
                        let leaf_distance = match leaf {
                            Some(l) if l == child => cd,
                            Some(l) => self.distance(l, target),
                            None => i64::MAX,
                        };
                        if min_distance > leaf_distance {
                            min_distance = leaf_distance;
                            closest = leaf;
                        }
                    }
                }
                closest
            }
        }
    }

    /// Index of the best matching point.
    pub fn search(&self, target: &TargetPoint) -> usize {
        let t = target.to_array();
        let last = LAST_RESULT.with(|m| m.borrow().get(&self.id).copied());
        let leaf = self
            .search_node(self.root, &t, last)
            .expect("search result");
        LAST_RESULT.with(|m| m.borrow_mut().insert(self.id, leaf));
        match &self.nodes[leaf] {
            Node::Leaf { value, .. } => *value,
            Node::Sub { .. } => unreachable!("search returns leaves"),
        }
    }
}
