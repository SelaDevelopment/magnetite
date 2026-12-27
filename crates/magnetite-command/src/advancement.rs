// Advancement definitions, tree layout and player progress in the vanilla file format.

use magnetite_text::{Component, HoverEvent, NamedColor};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};

static REGISTRY: std::sync::RwLock<Option<std::sync::Arc<Registry>>> = std::sync::RwLock::new(None);
static GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// The advancements of the running server.
pub fn registry() -> std::sync::Arc<Registry> {
    if let Some(r) = REGISTRY.read().ok().and_then(|g| g.clone()) {
        return r;
    }
    let r = std::sync::Arc::new(Registry::vanilla_with(&BTreeMap::new()));
    if let Ok(mut g) = REGISTRY.write() {
        if let Some(existing) = g.clone() {
            return existing;
        }
        *g = Some(r.clone());
    }
    r
}

/// Replaces the advancements.
pub fn set_registry(r: Registry) {
    if let Ok(mut g) = REGISTRY.write() {
        *g = Some(std::sync::Arc::new(r));
    }
    GENERATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// Changes whenever the advancements were replaced.
pub fn generation() -> u64 {
    GENERATION.load(std::sync::atomic::Ordering::Relaxed)
}

/// What the client shows for an advancement.
#[derive(Debug, Clone)]
pub struct Display {
    pub title: Component,
    pub description: Component,
    /// Icon item id.
    pub icon: String,
    /// Icon stack in saved form.
    pub icon_json: Value,
    /// Frame.
    pub frame: i32,
    /// Background texture of a root.
    pub background: Option<String>,
    /// Shows a toast when done.
    pub show_toast: bool,
    /// Announces completion in chat.
    pub announce_to_chat: bool,
    /// Hidden until done.
    pub hidden: bool,
}

/// What finishing an advancement gives.
#[derive(Debug, Clone, Default)]
pub struct Rewards {
    /// Experience points.
    pub experience: i32,
    /// Loot tables.
    pub loot: Vec<String>,
    /// Recipes to unlock.
    pub recipes: Vec<String>,
    /// Function to run as the player.
    pub function: Option<String>,
}

/// One criterion.
#[derive(Debug, Clone)]
pub struct Criterion {
    pub name: String,
    /// Trigger id.
    pub trigger: String,
    /// Conditions of the trigger.
    pub conditions: Value,
}

#[derive(Debug, Clone)]
pub struct Advancement {
    pub id: String,
    /// Parent id.
    pub parent: Option<String>,
    /// Display.
    pub display: Option<Display>,
    pub rewards: Rewards,
    /// Criteria in file order.
    pub criteria: Vec<Criterion>,
    /// Groups of criteria.
    pub requirements: Vec<Vec<String>>,
    /// Telemetry flag.
    pub telemetry: bool,
}

fn norm(s: &str) -> String {
    if s.contains(':') {
        s.to_owned()
    } else {
        format!("minecraft:{s}")
    }
}

fn component(v: Option<&Value>) -> Component {
    v.map(Component::from_json).unwrap_or_default()
}

impl Advancement {
    /// Parses an advancement file.
    pub fn parse(id: &str, v: &Value) -> Option<Advancement> {
        let crit = v.get("criteria")?.as_object()?;
        let criteria: Vec<Criterion> = crit
            .iter()
            .filter_map(|(n, c)| {
                Some(Criterion {
                    name: n.clone(),
                    trigger: norm(c.get("trigger")?.as_str()?),
                    conditions: c.get("conditions").cloned().unwrap_or(Value::Null),
                })
            })
            .collect();
        let requirements: Vec<Vec<String>> = match v.get("requirements").and_then(Value::as_array) {
            Some(groups) => groups
                .iter()
                .map(|g| {
                    g.as_array()
                        .map(|a| {
                            a.iter()
                                .filter_map(|x| x.as_str().map(str::to_owned))
                                .collect()
                        })
                        .unwrap_or_default()
                })
                .collect(),
            None => criteria.iter().map(|c| vec![c.name.clone()]).collect(),
        };
        let display = v.get("display").map(|d| {
            let icon_json = d.get("icon").cloned().unwrap_or(Value::Null);
            Display {
                title: component(d.get("title")),
                description: component(d.get("description")),
                icon: icon_json
                    .get("id")
                    .and_then(Value::as_str)
                    .map(norm)
                    .unwrap_or_else(|| "minecraft:air".into()),
                icon_json,
                frame: match d.get("frame").and_then(Value::as_str) {
                    Some("challenge") => 1,
                    Some("goal") => 2,
                    _ => 0,
                },
                background: d
                    .get("background")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                show_toast: d.get("show_toast").and_then(Value::as_bool).unwrap_or(true),
                announce_to_chat: d
                    .get("announce_to_chat")
                    .and_then(Value::as_bool)
                    .unwrap_or(true),
                hidden: d.get("hidden").and_then(Value::as_bool).unwrap_or(false),
            }
        });
        let r = v.get("rewards");
        let list = |k: &str| -> Vec<String> {
            match r.and_then(|r| r.get(k)) {
                Some(Value::Array(a)) => a.iter().filter_map(|x| x.as_str().map(norm)).collect(),
                Some(Value::String(s)) => vec![norm(s)],
                _ => Vec::new(),
            }
        };
        Some(Advancement {
            id: id.to_owned(),
            parent: v.get("parent").and_then(Value::as_str).map(norm),
            display,
            rewards: Rewards {
                experience: r
                    .and_then(|r| r.get("experience"))
                    .and_then(Value::as_i64)
                    .unwrap_or(0) as i32,
                loot: list("loot"),
                recipes: list("recipes"),
                function: r
                    .and_then(|r| r.get("function"))
                    .and_then(Value::as_str)
                    .map(norm),
            },
            criteria,
            requirements,
            telemetry: v
                .get("sends_telemetry_event")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        })
    }

    /// Chat color of the frame.
    pub fn color(&self) -> NamedColor {
        match self.display.as_ref().map(|d| d.frame) {
            Some(1) => NamedColor::DarkPurple,
            _ => NamedColor::Green,
        }
    }

    /// The name shown in chat.
    pub fn chat_name(&self) -> Component {
        let Some(d) = &self.display else {
            return Component::text(self.id.clone());
        };
        let color = self.color();
        let tooltip = d
            .title
            .clone()
            .color(color)
            .append(Component::text("\n"))
            .append(d.description.clone());
        let mut title = d.title.clone();
        title.style.hover = Some(Box::new(HoverEvent::Text(tooltip)));
        Component::text("[")
            .append(title)
            .append(Component::text("]"))
            .color(color)
    }

    /// Announcement key suffix.
    pub fn frame_name(&self) -> &'static str {
        match self.display.as_ref().map(|d| d.frame) {
            Some(1) => "challenge",
            Some(2) => "goal",
            _ => "task",
        }
    }
}

/// Every advancement with parent links, positions and a trigger index.
#[derive(Debug, Default)]
pub struct Registry {
    /// Advancements by id.
    pub map: BTreeMap<String, Advancement>,
    /// Layout position of every displayed advancement.
    pub positions: HashMap<String, (f32, f32)>,
    /// Criteria by trigger id as advancement id and criterion name.
    pub by_trigger: HashMap<String, Vec<(String, String)>>,
    /// Advancements without a parent in the registry.
    pub roots: Vec<String>,
    /// Advancements without criteria.
    pub auto: Vec<String>,
    /// Advancements the settings turn off.
    pub off: BTreeSet<String>,
    children: HashMap<String, Vec<String>>,
}

struct Node {
    id: String,
    parent: Option<usize>,
    prev: Option<usize>,
    child_index: i32,
    children: Vec<usize>,
    ancestor: usize,
    thread: Option<usize>,
    x: i32,
    y: f32,
    modifier: f32,
    change: f32,
    shift: f32,
}

struct Layout<'a> {
    nodes: Vec<Node>,
    reg: &'a Registry,
}

impl<'a> Layout<'a> {
    fn add(
        &mut self,
        id: &str,
        parent: Option<usize>,
        prev: Option<usize>,
        child_index: i32,
        depth: i32,
    ) -> usize {
        let me = self.nodes.len();
        self.nodes.push(Node {
            id: id.to_owned(),
            parent,
            prev,
            child_index,
            children: Vec::new(),
            ancestor: me,
            thread: None,
            x: depth,
            y: -1.0,
            modifier: 0.0,
            change: 0.0,
            shift: 0.0,
        });
        let mut previous = None;
        for child in self.reg.children_of(id) {
            previous = self.add_child(me, child, previous);
        }
        me
    }

    fn add_child(&mut self, me: usize, id: &str, mut previous: Option<usize>) -> Option<usize> {
        if self.reg.map.get(id).is_some_and(|a| a.display.is_some()) {
            let idx = self.nodes[me].children.len() as i32 + 1;
            let depth = self.nodes[me].x + 1;
            let n = self.add(id, Some(me), previous, idx, depth);
            self.nodes[me].children.push(n);
            previous = Some(n);
        } else {
            for g in self.reg.children_of(id) {
                previous = self.add_child(me, g, previous);
            }
        }
        previous
    }

    fn prev_or_thread(&self, n: usize) -> Option<usize> {
        self.nodes[n]
            .thread
            .or_else(|| self.nodes[n].children.first().copied())
    }

    fn next_or_thread(&self, n: usize) -> Option<usize> {
        self.nodes[n]
            .thread
            .or_else(|| self.nodes[n].children.last().copied())
    }

    fn first_walk(&mut self, n: usize) {
        let kids = self.nodes[n].children.clone();
        if kids.is_empty() {
            self.nodes[n].y = match self.nodes[n].prev {
                Some(p) => self.nodes[p].y + 1.0,
                None => 0.0,
            };
            return;
        }
        let mut default_anc: Option<usize> = None;
        for &c in &kids {
            self.first_walk(c);
            default_anc = Some(self.apportion(c, default_anc.unwrap_or(c)));
        }
        self.execute_shifts(n);
        let mid = (self.nodes[kids[0]].y + self.nodes[*kids.last().unwrap_or(&kids[0])].y) / 2.0;
        match self.nodes[n].prev {
            Some(p) => {
                self.nodes[n].y = self.nodes[p].y + 1.0;
                self.nodes[n].modifier = self.nodes[n].y - mid;
            }
            None => self.nodes[n].y = mid,
        }
    }

    fn second_walk(&mut self, n: usize, mod_sum: f32, depth: i32, mut min: f32) -> f32 {
        self.nodes[n].y += mod_sum;
        self.nodes[n].x = depth;
        if self.nodes[n].y < min {
            min = self.nodes[n].y;
        }
        let m = self.nodes[n].modifier;
        for c in self.nodes[n].children.clone() {
            min = self.second_walk(c, mod_sum + m, depth + 1, min);
        }
        min
    }

    fn third_walk(&mut self, n: usize, offset: f32) {
        self.nodes[n].y += offset;
        for c in self.nodes[n].children.clone() {
            self.third_walk(c, offset);
        }
    }

    fn execute_shifts(&mut self, n: usize) {
        let (mut shift, mut change) = (0.0f32, 0.0f32);
        for &c in self.nodes[n].children.clone().iter().rev() {
            self.nodes[c].y += shift;
            self.nodes[c].modifier += shift;
            change += self.nodes[c].change;
            shift += self.nodes[c].shift + change;
        }
    }

    fn get_ancestor(&self, v: usize, other: usize, default: usize) -> usize {
        let anc = self.nodes[v].ancestor;
        let parent = self.nodes[other].parent;
        let siblings = parent.map(|p| &self.nodes[p].children);
        if siblings.is_some_and(|s| s.contains(&anc)) {
            anc
        } else {
            default
        }
    }

    fn move_subtree(&mut self, left: usize, right: usize, shift: f32) {
        let subtrees = (self.nodes[right].child_index - self.nodes[left].child_index) as f32;
        if subtrees != 0.0 {
            self.nodes[right].change -= shift / subtrees;
            self.nodes[left].change += shift / subtrees;
        }
        self.nodes[right].shift += shift;
        self.nodes[right].y += shift;
        self.nodes[right].modifier += shift;
    }

    fn apportion(&mut self, n: usize, mut default: usize) -> usize {
        let Some(prev) = self.nodes[n].prev else {
            return default;
        };
        let parent = self.nodes[n].parent.unwrap_or(n);
        let (mut vir, mut vor, mut vil, mut vol) = (n, n, prev, self.nodes[parent].children[0]);
        let (mut sir, mut sor) = (self.nodes[n].modifier, self.nodes[n].modifier);
        let (mut sil, mut sol) = (self.nodes[vil].modifier, self.nodes[vol].modifier);
        while self.next_or_thread(vil).is_some() && self.prev_or_thread(vir).is_some() {
            vil = self.next_or_thread(vil).unwrap_or(vil);
            vir = self.prev_or_thread(vir).unwrap_or(vir);
            vol = self.prev_or_thread(vol).unwrap_or(vol);
            vor = self.next_or_thread(vor).unwrap_or(vor);
            self.nodes[vor].ancestor = n;
            let shift = self.nodes[vil].y + sil - (self.nodes[vir].y + sir) + 1.0;
            if shift > 0.0 {
                let a = self.get_ancestor(vil, n, default);
                self.move_subtree(a, n, shift);
                sir += shift;
                sor += shift;
            }
            sil += self.nodes[vil].modifier;
            sir += self.nodes[vir].modifier;
            sol += self.nodes[vol].modifier;
            sor += self.nodes[vor].modifier;
        }
        if self.next_or_thread(vil).is_some() && self.next_or_thread(vor).is_none() {
            self.nodes[vor].thread = self.next_or_thread(vil);
            self.nodes[vor].modifier += sil - sor;
        } else {
            if self.prev_or_thread(vir).is_some() && self.prev_or_thread(vol).is_none() {
                self.nodes[vol].thread = self.prev_or_thread(vir);
                self.nodes[vol].modifier += sir - sol;
            }
            default = n;
        }
        default
    }
}

fn parse_all(files: &BTreeMap<String, Value>) -> BTreeMap<String, Advancement> {
    let parse = |(id, v): (&String, &Value)| Some((id.clone(), Advancement::parse(id, v)?));
    files.iter().filter_map(parse).collect()
}

/// Whether a name from the settings means an advancement. It is an id or a namespace or a star.
pub fn names(name: &str, id: &str) -> bool {
    let space = id.split_once(':').map_or("minecraft", |(space, _)| space);
    name == "*" || name == space || norm(name) == id
}

// Takes out what the settings turn off. A root takes everything below it along.
fn turn_off(map: &mut BTreeMap<String, Advancement>, list: &[String]) -> BTreeSet<String> {
    let mut off = BTreeSet::new();
    if list.is_empty() {
        return off;
    }
    let hit = |id: &str| list.iter().any(|name| names(name, id));
    let above = |id: &str| map.get_key_value(map.get(id)?.parent.as_ref()?);
    let mut moved = Vec::new();
    for id in map.keys() {
        let up = |id: &str| above(id).map(|(p, _)| p.as_str());
        // Broken packs can hold advancements that are above each other.
        let way: Vec<&str> = std::iter::successors(up(id), |p| up(p))
            .take(map.len())
            .collect();
        if hit(id) || way.last().is_some_and(|root| hit(root)) {
            off.insert(id.clone());
        } else if way.first().is_some_and(|p| hit(p)) {
            let next = way.iter().find(|p| !hit(p));
            moved.push((id.clone(), next.map(|p| (*p).to_owned())));
        }
    }
    map.retain(|id, _| !off.contains(id));
    for (id, parent) in moved {
        if let Some(a) = map.get_mut(&id) {
            a.parent = parent;
        }
    }
    off
}

impl Registry {
    /// Builds the registry from advancement files by id.
    pub fn build(files: &BTreeMap<String, Value>) -> Registry {
        Self::arrange(parse_all(files))
    }

    fn arrange(map: BTreeMap<String, Advancement>) -> Registry {
        let mut reg = Registry {
            map,
            ..Registry::default()
        };
        for a in reg.map.values() {
            for c in &a.criteria {
                reg.by_trigger
                    .entry(c.trigger.clone())
                    .or_default()
                    .push((a.id.clone(), c.name.clone()));
            }
            if let Some(p) = &a.parent {
                reg.children
                    .entry(p.clone())
                    .or_default()
                    .push(a.id.clone());
            }
        }
        for list in reg.children.values_mut() {
            list.sort();
        }
        let roots: Vec<String> = reg
            .map
            .values()
            .filter(|a| a.parent.as_ref().is_none_or(|p| !reg.map.contains_key(p)))
            .filter(|a| a.display.is_some())
            .map(|a| a.id.clone())
            .collect();
        let mut positions = HashMap::new();
        for root in roots {
            let mut lay = Layout {
                nodes: Vec::new(),
                reg: &reg,
            };
            let top = lay.add(&root, None, None, 1, 0);
            lay.first_walk(top);
            let y0 = lay.nodes[top].y;
            let min = lay.second_walk(top, 0.0, 0, y0);
            if min < 0.0 {
                lay.third_walk(top, -min);
            }
            for n in &lay.nodes {
                positions.insert(n.id.clone(), (n.x as f32, n.y));
            }
        }
        reg.positions = positions;
        reg.roots = reg
            .map
            .values()
            .filter(|a| a.parent.as_ref().is_none_or(|p| !reg.map.contains_key(p)))
            .map(|a| a.id.clone())
            .collect();
        reg.auto = reg
            .map
            .values()
            .filter(|a| a.criteria.is_empty())
            .map(|a| a.id.clone())
            .collect();
        reg
    }

    /// Vanilla advancements plus the ones of data packs.
    pub fn vanilla_with(extra: &BTreeMap<String, Value>) -> Registry {
        Self::load(extra, &BTreeMap::new(), &[])
    }

    /// Everything but what the settings turn off. That never touches what plugins loaded.
    pub fn load(
        packs: &BTreeMap<String, Value>,
        plugins: &BTreeMap<String, Value>,
        list: &[String],
    ) -> Registry {
        let mut files = BTreeMap::new();
        for p in magnetite_data::files::list("advancement/") {
            let Some(name) = p
                .strip_prefix("advancement/")
                .and_then(|n| n.strip_suffix(".json"))
            else {
                continue;
            };
            if let Some(v) = magnetite_data::files::data_json(&p) {
                files.insert(format!("minecraft:{name}"), v);
            }
        }
        for (k, v) in packs {
            files.insert(k.clone(), v.clone());
        }
        let mut map = parse_all(&files);
        let off = turn_off(&mut map, list);
        map.extend(parse_all(plugins));
        Registry {
            off,
            ..Self::arrange(map)
        }
    }

    /// Children of an advancement in id order.
    pub fn children_of(&self, id: &str) -> &[String] {
        self.children.get(id).map_or(&[], Vec::as_slice)
    }

    /// The root an advancement hangs under.
    pub fn root_of(&self, id: &str) -> String {
        let mut cur = id.to_owned();
        while let Some(p) = self.map.get(&cur).and_then(|a| a.parent.clone()) {
            if !self.map.contains_key(&p) {
                break;
            }
            cur = p;
        }
        cur
    }

    /// The advancement and everything below it.
    pub fn descendants(&self, id: &str) -> Vec<String> {
        let mut out = vec![id.to_owned()];
        let mut i = 0;
        while i < out.len() {
            let kids = self.children_of(&out[i]).to_vec();
            out.extend(kids);
            i += 1;
        }
        out
    }

    /// The advancement and every parent above it.
    pub fn ancestors(&self, id: &str) -> Vec<String> {
        let mut out = vec![id.to_owned()];
        let mut cur = id.to_owned();
        while let Some(p) = self.map.get(&cur).and_then(|a| a.parent.clone()) {
            if !self.map.contains_key(&p) {
                break;
            }
            out.push(p.clone());
            cur = p;
        }
        out
    }

    /// Ids whose visibility to a player depends on progress.
    pub fn visible(&self, root: &str, done: &dyn Fn(&str) -> bool) -> Vec<String> {
        #[derive(Clone, Copy, PartialEq)]
        enum Rule {
            Show,
            Hide,
            Same,
        }
        fn walk(
            reg: &Registry,
            id: &str,
            stack: &mut Vec<Rule>,
            done: &dyn Fn(&str) -> bool,
            out: &mut Vec<String>,
        ) -> bool {
            let a = &reg.map[id];
            let me_done = done(id);
            let rule = match &a.display {
                None => Rule::Hide,
                Some(_) if me_done => Rule::Show,
                Some(d) if d.hidden => Rule::Hide,
                Some(_) => Rule::Same,
            };
            stack.push(rule);
            let mut any = me_done;
            for c in reg.children_of(id) {
                any |= walk(reg, c, stack, done, out);
            }
            let n = stack.len();
            let mut shown = any;
            if !shown {
                for i in 0..=2 {
                    match stack[n - 1 - i] {
                        Rule::Show => {
                            shown = true;
                            break;
                        }
                        Rule::Hide => break,
                        Rule::Same => {}
                    }
                }
            }
            stack.pop();
            if shown {
                out.push(id.to_owned());
            }
            any
        }
        let mut stack = vec![Rule::Same; 3];
        let mut out = Vec::new();
        if self.map.contains_key(root) {
            walk(self, root, &mut stack, done, &mut out);
        }
        out
    }
}

/// Progress of one player.
#[derive(Debug, Clone, Default)]
pub struct Progress {
    /// Advancement id to criterion to epoch milliseconds.
    pub done: BTreeMap<String, BTreeMap<String, i64>>,
    /// The saved progress of advancements that are turned off.
    pub off: BTreeMap<String, Value>,
}

impl Progress {
    /// Whether an advancement is complete.
    pub fn is_done(&self, a: &Advancement) -> bool {
        if a.criteria.is_empty() {
            return self.done.contains_key(&a.id);
        }
        let got = self.done.get(&a.id);
        a.requirements
            .iter()
            .all(|g| g.iter().any(|c| got.is_some_and(|m| m.contains_key(c))))
    }

    /// Whether a criterion is earned.
    pub fn has(&self, id: &str, crit: &str) -> bool {
        self.done.get(id).is_some_and(|m| m.contains_key(crit))
    }

    /// Earns a criterion.
    pub fn grant(&mut self, a: &Advancement, crit: &str, now: i64) -> bool {
        if !crit.is_empty() && !a.criteria.iter().any(|c| c.name == crit) {
            return false;
        }
        let m = self.done.entry(a.id.clone()).or_default();
        if m.contains_key(crit) {
            return false;
        }
        m.insert(crit.to_owned(), now);
        true
    }

    /// Loses a criterion.
    pub fn revoke(&mut self, a: &Advancement, crit: &str) -> bool {
        let Some(m) = self.done.get_mut(&a.id) else {
            return false;
        };
        let had = m.remove(crit).is_some();
        if m.is_empty() {
            self.done.remove(&a.id);
        }
        had
    }

    /// The vanilla player file content.
    pub fn to_json(&self, reg: &Registry, data_version: i64) -> Value {
        let mut root = serde_json::Map::new();
        root.insert("DataVersion".into(), Value::from(data_version));
        for (id, crits) in &self.done {
            let Some(a) = reg.map.get(id) else {
                continue;
            };
            let mut c = serde_json::Map::new();
            for (n, t) in crits {
                c.insert(n.clone(), Value::String(format_time(*t)));
            }
            let mut e = serde_json::Map::new();
            e.insert("criteria".into(), Value::Object(c));
            e.insert("done".into(), Value::Bool(self.is_done(a)));
            root.insert(id.clone(), Value::Object(e));
        }
        root.extend(self.off.clone());
        Value::Object(root)
    }

    /// Reads a vanilla player file.
    pub fn from_json(reg: &Registry, v: &Value) -> Progress {
        let mut p = Progress::default();
        let Some(o) = v.as_object() else {
            return p;
        };
        for (id, e) in o {
            if id == "DataVersion" {
                continue;
            }
            let id = norm(id);
            let Some(a) = reg.map.get(&id) else {
                if reg.off.contains(&id) {
                    p.off.insert(id, e.clone());
                }
                continue;
            };
            let Some(c) = e.get("criteria").and_then(Value::as_object) else {
                continue;
            };
            for (n, t) in c {
                if a.criteria.iter().any(|x| &x.name == n)
                    || (n.is_empty() && a.criteria.is_empty())
                {
                    let ms = t.as_str().and_then(parse_time).unwrap_or(0);
                    p.done.entry(id.clone()).or_default().insert(n.clone(), ms);
                }
            }
        }
        p
    }
}

fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn days_from(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Time as vanilla writes it.
pub fn format_time(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let (y, m, d) = civil(secs.div_euclid(86_400));
    let t = secs.rem_euclid(86_400);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02} +0000",
        t / 3600,
        t % 3600 / 60,
        t % 60
    )
}

/// Epoch milliseconds of a vanilla time text.
pub fn parse_time(s: &str) -> Option<i64> {
    let mut it = s.split_whitespace();
    let date = it.next()?;
    let time = it.next()?;
    let zone = it.next().unwrap_or("+0000");
    let mut d = date.split('-');
    let (y, m, day): (i64, i64, i64) = (
        d.next()?.parse().ok()?,
        d.next()?.parse().ok()?,
        d.next()?.parse().ok()?,
    );
    let mut t = time.split(':');
    let (h, mi, sec): (i64, i64, i64) = (
        t.next()?.parse().ok()?,
        t.next()?.parse().ok()?,
        t.next()?.parse().ok()?,
    );
    let sign = if zone.starts_with('-') { -1 } else { 1 };
    let z: i64 = zone.trim_start_matches(['+', '-']).parse().unwrap_or(0);
    let off = sign * ((z / 100) * 3600 + (z % 100) * 60);
    Some((days_from(y, m, day) * 86_400 + h * 3600 + mi * 60 + sec - off) * 1000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vanilla_registry_loads_with_layout() {
        let reg = Registry::vanilla_with(&BTreeMap::new());
        assert!(reg.map.len() > 1000);
        let stone = &reg.map["minecraft:story/mine_stone"];
        assert_eq!(stone.parent.as_deref(), Some("minecraft:story/root"));
        let (x, y) = reg.positions["minecraft:story/mine_stone"];
        assert_eq!(x, 1.0);
        assert!(y >= 0.0);
        assert_eq!(reg.positions["minecraft:story/root"].0, 0.0);
        let logs = &reg.by_trigger["minecraft:inventory_changed"];
        assert!(
            logs.iter()
                .any(|(a, _)| a == "minecraft:recipes/building_blocks/oak_planks")
        );
    }

    #[test]
    fn settings_turn_advancements_off() {
        let none = BTreeMap::new();
        let load = |list: &[&str]| {
            let list: Vec<String> = list.iter().map(|&n| n.into()).collect();
            Registry::load(&none, &none, &list)
        };
        let all = load(&[]);
        let (root, stone, tools) = (
            "minecraft:story/root",
            "minecraft:story/mine_stone",
            "minecraft:story/upgrade_tools",
        );
        assert_eq!(all.map[tools].parent.as_deref(), Some(stone));
        // The ones below move up.
        let some = load(&["story/mine_stone"]);
        assert_eq!(some.map.len(), all.map.len() - 1);
        assert_eq!(some.map[tools].parent.as_deref(), Some(root));
        assert_eq!(some.roots, all.roots);
        // A root takes its tab along.
        let tab = load(&[root]);
        assert!(!tab.map.keys().any(|id| id.starts_with("minecraft:story/")));
        assert!(tab.map.contains_key("minecraft:nether/root"));
        for everything in ["*", "minecraft"] {
            assert!(load(&[everything]).map.is_empty());
        }
        // Plugins load their own whatever the settings say.
        let own = magnetite_data::files::data_json("advancement/story/root.json").unwrap();
        let own = BTreeMap::from([("shop:toast".to_owned(), own)]);
        let reg = Registry::load(&none, &own, &["*".into()]);
        assert!(reg.map.keys().eq(["shop:toast"]));
        // Progress outlives the time an advancement is off.
        let mut p = Progress::default();
        assert!(p.grant(&all.map[stone], "get_stone", 1000));
        let away = Progress::from_json(&some, &p.to_json(&all, 5023));
        assert!(away.done.is_empty());
        let back = Progress::from_json(&all, &away.to_json(&some, 5023));
        assert!(back.has(stone, "get_stone"));
    }

    #[test]
    fn progress_requirements() {
        let reg = Registry::vanilla_with(&BTreeMap::new());
        let a = &reg.map["minecraft:recipes/building_blocks/oak_planks"];
        let mut p = Progress::default();
        assert!(!p.is_done(a));
        assert!(p.grant(a, "has_logs", 1000));
        assert!(p.is_done(a));
        let back = Progress::from_json(&reg, &p.to_json(&reg, 5023));
        assert!(back.has(&a.id, "has_logs"));
    }
}
