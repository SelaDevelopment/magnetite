// Jigsaw template pools and the piece assembly algorithm.

use super::defs::{JigsawParams, norm};
use super::geom::{BoundingBox, Direction, Mirror, Pos, Rotation, shuffle};
use super::template::{JigsawInfo, Template};
use super::{GenCtx, Piece, PieceData, Stub};
use crate::generator::HeightmapKind;
use crate::random::{Random, RandomSource};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

const EMPTY_POOL: &str = "minecraft:empty";

/// How a pool element follows the terrain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Projection {
    /// Follows the terrain.
    TerrainMatching,
    /// Keeps its shape.
    Rigid,
}

/// A single template element.
#[derive(Debug, Clone)]
pub struct SingleElement {
    /// Template name.
    pub location: String,
    /// Legacy elements keep air blocks.
    pub legacy: bool,
    /// Processor list reference or inline definition.
    pub processors: Value,
    pub projection: Projection,
    /// Liquid override.
    pub liquid: Option<bool>,
}

/// A pool element.
#[derive(Debug, Clone)]
pub enum Element {
    /// Nothing.
    Empty,
    /// One template.
    Single(SingleElement),
    /// Several elements placed together.
    List(Vec<Arc<Element>>, Projection),
    /// A placed feature.
    Feature(String, Projection),
}

impl Element {
    /// Projection of the element.
    pub fn projection(&self) -> Projection {
        match self {
            Element::Empty => Projection::TerrainMatching,
            Element::Single(s) => s.projection,
            Element::List(_, p) | Element::Feature(_, p) => *p,
        }
    }

    pub fn ground_level_delta(&self) -> i32 {
        1
    }

    fn template(&self) -> Option<Arc<Template>> {
        match self {
            Element::Single(s) => Template::load(&s.location),
            _ => None,
        }
    }

    /// Bounding box at a position.
    pub fn bounding_box(&self, pos: Pos, rot: Rotation) -> BoundingBox {
        match self {
            Element::Single(_) => match self.template() {
                Some(t) => t.bounding_box(pos, rot, (0, 0, 0), Mirror::None),
                None => BoundingBox::of_pos(pos),
            },
            Element::List(els, _) => {
                let mut it = els
                    .iter()
                    .filter(|e| !matches!(***e, Element::Empty))
                    .map(|e| e.bounding_box(pos, rot));
                let mut b = it.next().unwrap_or(BoundingBox::of_pos(pos));
                for o in it {
                    b.encapsulate(&o);
                }
                b
            }
            Element::Feature(..) => BoundingBox::of_pos(pos),
            Element::Empty => BoundingBox::of_pos(pos),
        }
    }

    /// Jigsaw blocks shuffled and sorted by selection priority.
    pub fn shuffled_jigsaws(
        &self,
        pos: Pos,
        rot: Rotation,
        r: &mut impl RandomSource,
    ) -> Vec<JigsawInfo> {
        match self {
            Element::Single(_) => {
                let mut v = self
                    .template()
                    .map(|t| t.jigsaws(pos, rot))
                    .unwrap_or_default();
                shuffle(&mut v, r);
                v.sort_by_key(|j| std::cmp::Reverse(j.selection_priority));
                v
            }
            Element::List(els, _) => els[0].shuffled_jigsaws(pos, rot, r),
            Element::Feature(..) => vec![JigsawInfo {
                pos,
                state: super::states::state_with(
                    "minecraft:jigsaw",
                    &[("orientation", "down_south")],
                ),
                front: Direction::Down,
                top: Direction::South,
                rollable: true,
                name: None,
                pool: EMPTY_POOL.into(),
                target: "minecraft:empty".into(),
                placement_priority: 0,
                selection_priority: 0,
            }],
            Element::Empty => Vec::new(),
        }
    }
}

/// A template pool.
#[derive(Debug)]
pub struct Pool {
    /// Fallback pool id.
    pub fallback: String,
    /// Elements with weights.
    pub elements: Vec<(Arc<Element>, i32)>,
    templates: Vec<Arc<Element>>,
    max_size: OnceLock<i32>,
}

impl Pool {
    /// Number of weighted entries.
    pub fn size(&self) -> usize {
        self.templates.len()
    }

    /// Random element.
    pub fn random_template(&self, r: &mut impl RandomSource) -> Arc<Element> {
        if self.templates.is_empty() {
            Arc::new(Element::Empty)
        } else {
            self.templates[r.next_int_bound(self.templates.len() as i32) as usize].clone()
        }
    }

    /// Shuffled copy of the weighted entries.
    pub fn shuffled_templates(&self, r: &mut impl RandomSource) -> Vec<Arc<Element>> {
        let mut v = self.templates.clone();
        shuffle(&mut v, r);
        v
    }

    /// Largest height of the elements.
    pub fn max_size(&self) -> i32 {
        *self.max_size.get_or_init(|| {
            self.templates
                .iter()
                .filter(|e| !matches!(***e, Element::Empty))
                .map(|e| e.bounding_box((0, 0, 0), Rotation::None).y_span())
                .max()
                .unwrap_or(0)
        })
    }
}

fn parse_projection(v: Option<&Value>) -> Projection {
    if v.and_then(Value::as_str) == Some("terrain_matching") {
        Projection::TerrainMatching
    } else {
        Projection::Rigid
    }
}

pub(super) fn parse_element(v: &Value, inherited: Option<Projection>) -> Option<Element> {
    let ty = v.get("element_type")?.as_str()?;
    let ty = ty.strip_prefix("minecraft:").unwrap_or(ty);
    let projection = inherited.unwrap_or_else(|| parse_projection(v.get("projection")));
    Some(match ty {
        "empty_pool_element" => Element::Empty,
        "single_pool_element" | "legacy_single_pool_element" => Element::Single(SingleElement {
            location: norm(v.get("location")?.as_str()?),
            legacy: ty == "legacy_single_pool_element",
            processors: v.get("processors").cloned().unwrap_or(Value::Null),
            projection,
            liquid: v
                .get("override_liquid_settings")
                .and_then(Value::as_str)
                .map(|s| s != "ignore_waterlogging"),
        }),
        "list_pool_element" => {
            let proj = projection;
            let els = v
                .get("elements")?
                .as_array()?
                .iter()
                .filter_map(|e| parse_element(e, Some(proj)).map(Arc::new))
                .collect::<Vec<_>>();
            Element::List(els, proj)
        }
        "feature_pool_element" => {
            Element::Feature(v.get("feature")?.as_str()?.to_owned(), projection)
        }
        _ => return None,
    })
}

type PoolMap = HashMap<String, Option<Arc<Pool>>>;

static POOLS: OnceLock<Mutex<PoolMap>> = OnceLock::new();

// Bumped whenever the shared pools are dropped.
static EPOCH: AtomicU64 = AtomicU64::new(0);

/// Drops every pool read so far.
pub(crate) fn forget_pools() {
    if let Some(pools) = POOLS.get() {
        pools.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
    EPOCH.fetch_add(1, Ordering::AcqRel);
}

/// Loads a pool by id.
pub fn load_pool(id: &str) -> Option<Arc<Pool>> {
    thread_local! {
        // Per thread copy of the shared cache.
        static LOCAL: std::cell::RefCell<(u64, PoolMap)> = Default::default();
    }
    let epoch = EPOCH.load(Ordering::Acquire);
    let hit = LOCAL.with_borrow_mut(|l| {
        if l.0 != epoch {
            *l = (epoch, PoolMap::new());
        }
        l.1.get(id).cloned()
    });
    if let Some(p) = hit {
        return p;
    }
    let p = load_pool_shared(id);
    LOCAL.with_borrow_mut(|l| l.1.insert(id.to_owned(), p.clone()));
    p
}

// Loads a pool through the cache shared by every thread.
fn load_pool_shared(id: &str) -> Option<Arc<Pool>> {
    let cache = POOLS.get_or_init(|| Mutex::new(PoolMap::new()));
    let id = norm(id);
    if let Some(p) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(&id) {
        return p.clone();
    }
    let path = format!(
        "worldgen/template_pool/{}.json",
        id.strip_prefix("minecraft:").unwrap_or(&id)
    );
    let pool = magnetite_data::files::data_json(&path).map(|v| {
        let elements: Vec<(Arc<Element>, i32)> = v
            .get("elements")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|e| {
                        let el = parse_element(e.get("element")?, None)?;
                        Some((Arc::new(el), e.get("weight")?.as_i64()? as i32))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mut templates = Vec::new();
        for (e, w) in &elements {
            for _ in 0..*w {
                templates.push(e.clone());
            }
        }
        Arc::new(Pool {
            fallback: norm(
                v.get("fallback")
                    .and_then(Value::as_str)
                    .unwrap_or(EMPTY_POOL),
            ),
            elements,
            templates,
            max_size: OnceLock::new(),
        })
    });
    cache
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(id, pool.clone());
    pool
}

/// A pool alias binding.
#[derive(Debug, Clone)]
pub enum PoolAlias {
    /// Direct mapping.
    Direct(String, String),
    /// Weighted random target.
    Random(String, Vec<(String, i32)>),
    /// Weighted group of bindings.
    Group(Vec<(Vec<PoolAlias>, i32)>),
}

/// Parses an alias binding.
pub fn parse_alias(v: &Value) -> Option<PoolAlias> {
    let ty = v.get("type")?.as_str()?;
    let ty = ty.strip_prefix("minecraft:").unwrap_or(ty);
    let s = |k: &str| v.get(k).and_then(Value::as_str).map(norm);
    match ty {
        "direct" => Some(PoolAlias::Direct(s("alias")?, s("target")?)),
        "random" => Some(PoolAlias::Random(
            s("alias")?,
            v.get("targets")?
                .as_array()?
                .iter()
                .filter_map(|t| {
                    Some((
                        norm(t.get("data")?.as_str()?),
                        t.get("weight")?.as_i64()? as i32,
                    ))
                })
                .collect(),
        )),
        "random_group" => Some(PoolAlias::Group(
            v.get("groups")?
                .as_array()?
                .iter()
                .filter_map(|g| {
                    let list = g
                        .get("data")?
                        .as_array()?
                        .iter()
                        .filter_map(parse_alias)
                        .collect();
                    Some((list, g.get("weight")?.as_i64()? as i32))
                })
                .collect(),
        )),
        _ => None,
    }
}

fn pick_weighted<T>(items: &[(T, i32)], r: &mut impl RandomSource) -> usize {
    let total: i32 = items.iter().map(|i| i.1).sum();
    let mut sel = r.next_int_bound(total);
    for (i, it) in items.iter().enumerate() {
        sel -= it.1;
        if sel < 0 {
            return i;
        }
    }
    items.len() - 1
}

impl PoolAlias {
    fn resolve(&self, r: &mut impl RandomSource, out: &mut HashMap<String, String>) {
        match self {
            PoolAlias::Direct(a, t) => {
                out.insert(a.clone(), t.clone());
            }
            PoolAlias::Random(a, targets) => {
                let i = pick_weighted(targets, r);
                out.insert(a.clone(), targets[i].0.clone());
            }
            PoolAlias::Group(groups) => {
                let i = pick_weighted(groups, r);
                for b in &groups[i].0 {
                    b.resolve(r, out);
                }
            }
        }
    }
}

/// Resolved pool aliases.
#[derive(Default)]
pub struct AliasLookup(HashMap<String, String>);

impl AliasLookup {
    /// Builds the lookup for a position and seed.
    pub fn create(bindings: &[PoolAlias], pos: Pos, seed: i64) -> AliasLookup {
        let mut map = HashMap::new();
        if !bindings.is_empty() {
            let mut r = Random::new(true, seed)
                .fork_positional()
                .at(pos.0, pos.1, pos.2);
            for b in bindings {
                b.resolve(&mut r, &mut map);
            }
        }
        AliasLookup(map)
    }

    /// Maps a pool id.
    pub fn lookup<'a>(&'a self, id: &'a str) -> &'a str {
        self.0.get(id).map_or(id, String::as_str)
    }
}

/// A connection between two pieces.
#[derive(Debug, Clone, Copy)]
pub struct Junction {
    pub source_x: i32,
    /// Ground y.
    pub source_ground_y: i32,
    pub source_z: i32,
    pub delta_y: i32,
    /// Destination projection.
    pub dest: Projection,
}

/// A jigsaw piece.
#[derive(Debug)]
pub struct PoolPiece {
    pub element: Arc<Element>,
    /// Position of the element origin.
    pub position: Pos,
    pub ground_level_delta: i32,
    pub rotation: Rotation,
    /// Junctions to neighbours.
    pub junctions: Vec<Junction>,
    /// True when waterlogging applies.
    pub apply_waterlogging: bool,
}

struct Work {
    element: Arc<Element>,
    position: Pos,
    ground_level_delta: i32,
    rotation: Rotation,
    bbox: BoundingBox,
    junctions: Vec<Junction>,
}

// Free space as a box minus boxes.
#[derive(Clone)]
struct Shape {
    base: [i32; 6],
    holes: Vec<[i32; 6]>,
}

fn cells(b: &BoundingBox) -> [i32; 6] {
    [
        b.min_x,
        b.min_y,
        b.min_z,
        b.max_x + 1,
        b.max_y + 1,
        b.max_z + 1,
    ]
}

impl Shape {
    fn fits(&self, b: &BoundingBox) -> bool {
        let c = cells(b);
        let inside = (0..3).all(|i| c[i] >= self.base[i] && c[i + 3] <= self.base[i + 3]);
        inside
            && !self
                .holes
                .iter()
                .any(|h| (0..3).all(|i| c[i] < h[i + 3] && c[i + 3] > h[i]))
    }
}

struct State {
    piece: usize,
    free: usize,
    depth: i32,
}

#[derive(Default)]
struct PriorityQueue {
    queues: BTreeMap<i32, VecDeque<State>>,
}

impl PriorityQueue {
    fn add(&mut self, s: State, prio: i32) {
        self.queues.entry(prio).or_default().push_back(s);
    }

    fn next(&mut self) -> Option<State> {
        let prio = *self.queues.iter().rev().find(|(_, q)| !q.is_empty())?.0;
        self.queues.get_mut(&prio)?.pop_front()
    }
}

fn relative(p: Pos, d: Direction) -> Pos {
    (p.0 + d.step_x(), p.1 + d.step_y(), p.2 + d.step_z())
}

fn can_attach(source: &JigsawInfo, target: &JigsawInfo) -> bool {
    source.front == target.front.opposite()
        && (source.rollable || source.top == target.top)
        && target.name.as_ref().is_none_or(|n| *n == source.target)
}

/// Finds the start of a jigsaw structure.
pub fn find<'a>(ctx: &mut GenCtx<'a>, p: &'a JigsawParams) -> Option<Stub<'a>> {
    let (min_y, height) = (ctx.gen_min_y(), ctx.gen_depth());
    let y = p.start_height.sample(&mut ctx.random, min_y, height);
    let start = (ctx.min_block_x(), y, ctx.min_block_z());
    let aliases = AliasLookup::create(&p.aliases, start, ctx.sg.seed());
    add_pieces(ctx, p, start, aliases)
}

pub(super) fn add_pieces<'a>(
    ctx: &mut GenCtx<'a>,
    p: &'a JigsawParams,
    position: Pos,
    aliases: AliasLookup,
) -> Option<Stub<'a>> {
    let rotation = Rotation::random(&mut ctx.random);
    let start_id = aliases.lookup(&p.start_pool).to_owned();
    let center_pool = load_pool(&start_id).or_else(|| load_pool(&p.start_pool))?;
    let element = center_pool.random_template(&mut ctx.random);
    if matches!(*element, Element::Empty) {
        return None;
    }
    let anchored = match &p.start_jigsaw {
        Some(name) => element
            .shuffled_jigsaws(position, rotation, &mut ctx.random)
            .into_iter()
            .find(|j| j.name.as_deref() == Some(name.as_str()))
            .map(|j| j.pos)?,
        None => position,
    };
    let local = (
        anchored.0 - position.0,
        anchored.1 - position.1,
        anchored.2 - position.2,
    );
    let adjusted = (
        position.0 - local.0,
        position.1 - local.1,
        position.2 - local.2,
    );
    let ground = element.ground_level_delta();
    let mut center = Work {
        bbox: element.bounding_box(adjusted, rotation),
        element,
        position: adjusted,
        ground_level_delta: ground,
        rotation,
        junctions: Vec::new(),
    };
    let b = center.bbox;
    let cx = (b.max_x + b.min_x) / 2;
    let cz = (b.max_z + b.min_z) / 2;
    let bottom_y = match p.project {
        None => adjusted.1,
        Some(kind) => {
            if !ctx.could_exist_in_column(cx, cz, ctx.min_y(), ctx.max_y()) {
                return None;
            }
            position.1 + ctx.first_free_height(cx, cz, kind)
        }
    };
    let old_ground = b.min_y + center.ground_level_delta;
    let dy = bottom_y - old_ground;
    center.bbox.move_by(0, dy, 0);
    center.position.1 += dy;
    if (p.pad_bottom != 0 || p.pad_top != 0)
        && (center.bbox.min_y < ctx.min_y() + p.pad_bottom
            || center.bbox.max_y > ctx.max_y() - p.pad_top)
    {
        return None;
    }
    let center_y = bottom_y + local.1;
    Some(Stub {
        pos: (cx, center_y, cz),
        build: Box::new(move |ctx, builder| {
            let box_ = center.bbox;
            let mut works = vec![center];
            if p.size > 0 {
                let base = [
                    cx - p.max_h,
                    (center_y - p.max_v).max(ctx.min_y() + p.pad_bottom),
                    cz - p.max_h,
                    cx + p.max_h + 1,
                    (center_y + p.max_v + 1).min(ctx.max_y() + 1 - p.pad_top),
                    cz + p.max_h + 1,
                ];
                let shape = Shape {
                    base,
                    holes: vec![cells(&box_)],
                };
                place_all(ctx, p, &aliases, &mut works, shape);
            }
            for w in works {
                builder.add(to_piece(w, p.apply_waterlogging));
            }
        }),
    })
}

fn to_piece(w: Work, apply_waterlogging: bool) -> Piece {
    Piece {
        kind: "jigsaw",
        bbox: w.bbox,
        orientation: None,
        gen_depth: 0,
        data: PieceData::Pool(Arc::new(PoolPiece {
            element: w.element,
            position: w.position,
            ground_level_delta: w.ground_level_delta,
            rotation: w.rotation,
            junctions: w.junctions,
            apply_waterlogging,
        })),
    }
}

struct Placer<'p> {
    max_depth: i32,
    hack: bool,
    aliases: &'p AliasLookup,
    shapes: Vec<Shape>,
    queue: PriorityQueue,
}

fn place_all(
    ctx: &mut GenCtx<'_>,
    p: &JigsawParams,
    aliases: &AliasLookup,
    works: &mut Vec<Work>,
    shape: Shape,
) {
    let mut placer = Placer {
        max_depth: p.size,
        hack: p.use_expansion_hack,
        aliases,
        shapes: vec![shape],
        queue: PriorityQueue::default(),
    };
    placer.try_children(ctx, works, 0, 0, 0);
    while let Some(s) = placer.queue.next() {
        placer.try_children(ctx, works, s.piece, s.free, s.depth);
    }
}

impl Placer<'_> {
    fn try_children(
        &mut self,
        ctx: &mut GenCtx<'_>,
        works: &mut Vec<Work>,
        src: usize,
        context_free: usize,
        depth: i32,
    ) {
        let (src_element, src_pos, src_rot, src_bb, src_ground) = {
            let w = &works[src];
            (
                w.element.clone(),
                w.position,
                w.rotation,
                w.bbox,
                w.ground_level_delta,
            )
        };
        let src_rigid = src_element.projection() == Projection::Rigid;
        let src_box_y = src_bb.min_y;
        let mut source_free: Option<usize> = None;
        let jigsaws = src_element.shuffled_jigsaws(src_pos, src_rot, &mut ctx.random);
        'jig: for sj in jigsaws {
            let target_jigsaw_pos = relative(sj.pos, sj.front);
            let src_local_y = sj.pos.1 - src_box_y;
            let mut src_base_height = i32::MIN;
            let pool_name = self.aliases.lookup(&sj.pool).to_owned();
            let Some(target_pool) = load_pool(&pool_name) else {
                continue;
            };
            if target_pool.size() == 0 && pool_name != EMPTY_POOL {
                continue;
            }
            let Some(fallback) = load_pool(&target_pool.fallback) else {
                continue;
            };
            if fallback.size() == 0 && target_pool.fallback != EMPTY_POOL {
                continue;
            }
            let attach_inside = src_bb.is_inside(
                target_jigsaw_pos.0,
                target_jigsaw_pos.1,
                target_jigsaw_pos.2,
            );
            let children_free = if attach_inside {
                if source_free.is_none() {
                    self.shapes.push(Shape {
                        base: cells(&src_bb),
                        holes: Vec::new(),
                    });
                    source_free = Some(self.shapes.len() - 1);
                }
                source_free.unwrap_or(0)
            } else {
                context_free
            };
            let mut targets: Vec<Arc<Element>> = Vec::new();
            if depth != self.max_depth {
                targets.extend(target_pool.shuffled_templates(&mut ctx.random));
            }
            targets.extend(fallback.shuffled_templates(&mut ctx.random));
            let placement_priority = sj.placement_priority;
            for te in targets {
                if matches!(*te, Element::Empty) {
                    break;
                }
                for rot in Rotation::shuffled(&mut ctx.random) {
                    let tjs = te.shuffled_jigsaws((0, 0, 0), rot, &mut ctx.random);
                    let hack_box = te.bounding_box((0, 0, 0), rot);
                    let expand_to = if self.hack && hack_box.y_span() <= 16 {
                        tjs.iter()
                            .map(|tj| {
                                let inside = relative(tj.pos, tj.front);
                                if !hack_box.is_inside(inside.0, inside.1, inside.2) {
                                    return 0;
                                }
                                let cp = load_pool(self.aliases.lookup(&tj.pool));
                                let cf = cp.as_ref().and_then(|p| load_pool(&p.fallback));
                                let a = cp.map_or(0, |p| p.max_size());
                                let b = cf.map_or(0, |p| p.max_size());
                                a.max(b)
                            })
                            .max()
                            .unwrap_or(0)
                    } else {
                        0
                    };
                    for tj in &tjs {
                        if !can_attach(&sj, tj) {
                            continue;
                        }
                        let t_local = tj.pos;
                        let raw_pos = (
                            target_jigsaw_pos.0 - t_local.0,
                            target_jigsaw_pos.1 - t_local.1,
                            target_jigsaw_pos.2 - t_local.2,
                        );
                        let raw_bb = te.bounding_box(raw_pos, rot);
                        let raw_y = raw_bb.min_y;
                        let t_rigid = te.projection() == Projection::Rigid;
                        let t_local_y = t_local.1;
                        let delta_y = src_local_y - t_local_y + sj.front.step_y();
                        let target_box_y = if src_rigid && t_rigid {
                            src_box_y + delta_y
                        } else {
                            if src_base_height == i32::MIN {
                                src_base_height = ctx.first_free_height(
                                    sj.pos.0,
                                    sj.pos.2,
                                    HeightmapKind::WorldSurfaceWg,
                                );
                            }
                            src_base_height - t_local_y
                        };
                        let y_offset = target_box_y - raw_y;
                        let mut target_bb = raw_bb.moved(0, y_offset, 0);
                        let target_pos = (raw_pos.0, raw_pos.1 + y_offset, raw_pos.2);
                        if expand_to > 0 {
                            let new_size = (expand_to + 1).max(target_bb.max_y - target_bb.min_y);
                            target_bb.encapsulate_pos((
                                target_bb.min_x,
                                target_bb.min_y + new_size,
                                target_bb.min_z,
                            ));
                        }
                        if !self.shapes[children_free].fits(&target_bb) {
                            continue;
                        }
                        self.shapes[children_free].holes.push(cells(&target_bb));
                        let t_ground = if t_rigid {
                            src_ground - delta_y
                        } else {
                            te.ground_level_delta()
                        };
                        let junction_y = if src_rigid {
                            src_box_y + src_local_y
                        } else if t_rigid {
                            target_box_y + t_local_y
                        } else {
                            if src_base_height == i32::MIN {
                                src_base_height = ctx.first_free_height(
                                    sj.pos.0,
                                    sj.pos.2,
                                    HeightmapKind::WorldSurfaceWg,
                                );
                            }
                            src_base_height + delta_y / 2
                        };
                        let t_proj = te.projection();
                        let s_proj = src_element.projection();
                        works[src].junctions.push(Junction {
                            source_x: target_jigsaw_pos.0,
                            source_ground_y: junction_y - src_local_y + src_ground,
                            source_z: target_jigsaw_pos.2,
                            delta_y,
                            dest: t_proj,
                        });
                        let mut tw = Work {
                            element: te.clone(),
                            position: target_pos,
                            ground_level_delta: t_ground,
                            rotation: rot,
                            bbox: target_bb,
                            junctions: Vec::new(),
                        };
                        tw.junctions.push(Junction {
                            source_x: sj.pos.0,
                            source_ground_y: junction_y - t_local_y + t_ground,
                            source_z: sj.pos.2,
                            delta_y: -delta_y,
                            dest: s_proj,
                        });
                        works.push(tw);
                        if depth < self.max_depth {
                            self.queue.add(
                                State {
                                    piece: works.len() - 1,
                                    free: children_free,
                                    depth: depth + 1,
                                },
                                placement_priority,
                            );
                        }
                        continue 'jig;
                    }
                }
            }
        }
    }
}
