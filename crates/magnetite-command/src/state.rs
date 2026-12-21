use crate::border::WorldBorder;
use crate::bossbar::BossBars;
use crate::datapack::PackChoice;
use crate::function::FunctionLibrary;
use crate::outbox::Outbox;
use crate::rules::GameRules;
use crate::score::Scoreboard;
use crate::tickrate::TickState;
use magnetite_nbt::{Compound, Tag};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use uuid::Uuid;

/// Color and style of a locator bar icon.
pub type WaypointLook = (Option<i32>, Option<String>);

/// A function or tag scheduled for later.
#[derive(Debug, Clone, PartialEq)]
pub struct Scheduled {
    /// The function id or the tag id with a hash sign.
    pub id: String,
    /// Game time to run at.
    pub time: i64,
    /// Order among events with the same time.
    pub seq: u64,
}

/// Everything the vanilla command set keeps in the world.
#[derive(Debug, Clone, Default)]
pub struct CommandState {
    /// Game rules of the dimension commands act on.
    pub rules: GameRules,
    /// Game rules of the other dimensions by dimension id.
    pub other_rules: BTreeMap<String, GameRules>,
    /// Objectives, scores and teams.
    pub scoreboard: Scoreboard,
    /// Custom boss bars.
    pub bossbars: BossBars,
    /// The world border of the dimension commands act on.
    pub border: WorldBorder,
    /// Dimension id of that border and those game rules.
    pub border_dim: String,
    /// World borders of the other dimensions by dimension id.
    pub other_borders: BTreeMap<String, WorldBorder>,
    /// Tick rate and freeze state.
    pub tick: TickState,
    /// Command storage by full id such as minecraft:foo.
    pub storage: BTreeMap<String, Compound>,
    /// Entity tags by UUID.
    pub tags: HashMap<Uuid, BTreeSet<String>>,
    /// Loaded data pack functions.
    pub library: FunctionLibrary,
    /// Scheduled functions.
    pub scheduled: Vec<Scheduled>,
    /// Next order number for scheduled events.
    pub next_seq: u64,
    /// Chunks kept loaded by forceload.
    pub forceloaded: BTreeSet<[i32; 2]>,
    /// Stopwatch start times in milliseconds by id.
    pub stopwatches: BTreeMap<String, i64>,
    /// Packets other commands queued.
    pub out: Outbox,
    /// Messages for the server console queued by functions.
    pub console: Vec<String>,
    /// Set when command storage or scheduled events changed.
    pub dirty: bool,
    /// Post effects shown to a player by UUID.
    pub post_effects: HashMap<Uuid, Vec<String>>,
    /// Waypoint color and style set by commands by UUID.
    pub waypoint_icons: HashMap<Uuid, WaypointLook>,
    /// Data packs that were turned on and off. None keeps every pack on.
    pub pack_choice: Option<PackChoice>,
    /// Whether data packs were loaded.
    pub loaded: bool,
    /// Whether the load tag functions should run.
    pub pending_load: bool,
    /// Named random sequences of the random command and loot tables.
    pub sequences: std::sync::Arc<std::sync::Mutex<crate::sequences::RandomSequences>>,
    /// Tick profiler of the debug and perf commands.
    pub profiler: crate::profile::Profiler,
}

impl CommandState {
    /// Command storage of an id.
    pub fn storage_get(&self, id: &str) -> Compound {
        self.storage
            .get(&normalize(id))
            .cloned()
            .unwrap_or_default()
    }

    /// Replaces command storage of an id.
    pub fn storage_set(&mut self, id: &str, c: Compound) {
        self.storage.insert(normalize(id), c);
        self.dirty = true;
    }

    /// Tags of an entity.
    pub fn tags_of(&self, uuid: &Uuid) -> Vec<String> {
        self.tags
            .get(uuid)
            .map(|t| t.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// Replaces the tags of an entity.
    pub fn set_tags(&mut self, uuid: Uuid, tags: BTreeSet<String>) {
        if tags.is_empty() {
            self.tags.remove(&uuid);
        } else {
            self.tags.insert(uuid, tags);
        }
    }

    /// Replaces the locator bar icon of an entity.
    pub fn set_icon(&mut self, uuid: Uuid, icon: WaypointLook) {
        if icon == (None, None) {
            self.waypoint_icons.remove(&uuid);
        } else {
            self.waypoint_icons.insert(uuid, icon);
        }
    }

    /// Forgets everything about a removed entity.
    pub fn entity_removed(&mut self, uuid: &Uuid, scoreboard_name: &str) {
        self.tags.remove(uuid);
        self.waypoint_icons.remove(uuid);
        self.scoreboard.reset_all(scoreboard_name);
        self.scoreboard.leave_team(scoreboard_name);
    }

    /// Schedules an event and returns its trigger time.
    pub fn schedule(&mut self, id: &str, time: i64, replace: bool) {
        if replace {
            self.unschedule(id);
        }
        if self.scheduled.iter().any(|s| s.id == id && s.time == time) {
            return;
        }
        self.next_seq += 1;
        self.scheduled.push(Scheduled {
            id: id.to_owned(),
            time,
            seq: self.next_seq,
        });
        self.dirty = true;
    }

    /// Removes scheduled events of an id and returns how many.
    pub fn unschedule(&mut self, id: &str) -> usize {
        let before = self.scheduled.len();
        self.scheduled.retain(|s| s.id != id);
        self.dirty = true;
        before - self.scheduled.len()
    }

    /// Takes the events due at a game time in trigger order.
    pub fn take_due(&mut self, now: i64) -> Vec<Scheduled> {
        let mut due: Vec<Scheduled> = Vec::new();
        self.scheduled.retain(|s| {
            if s.time <= now {
                due.push(s.clone());
                false
            } else {
                true
            }
        });
        if !due.is_empty() {
            self.dirty = true;
        }
        due.sort_by_key(|s| (s.time, s.seq));
        due
    }

    /// Saved data files as name and content.
    pub fn saved(&self) -> Vec<(String, Compound)> {
        let mut v = vec![
            (
                "game_rules".to_owned(),
                self.rules_of(crate::border::OVERWORLD).to_nbt(),
            ),
            ("scoreboard".to_owned(), self.scoreboard.to_nbt()),
            ("custom_boss_events".to_owned(), self.bossbars.to_nbt()),
            ("scheduled_events".to_owned(), self.events_nbt()),
            ("random_sequences".to_owned(), self.seq().to_nbt()),
        ];
        if let Some(choice) = &self.pack_choice {
            let mut c = Compound::new();
            let tag = |ids: &[String]| Tag::List(ids.iter().cloned().map(Tag::String).collect());
            c.insert("Enabled".into(), tag(&choice.on));
            if let Some(off) = &choice.off {
                c.insert("Disabled".into(), tag(off));
            }
            v.push(("magnetite_datapacks".to_owned(), c));
        }
        let mut by_ns: BTreeMap<String, Compound> = BTreeMap::new();
        for (id, c) in &self.storage {
            let (ns, path) = id.split_once(':').unwrap_or(("minecraft", id));
            by_ns
                .entry(ns.to_owned())
                .or_default()
                .insert(path.to_owned(), Tag::Compound(c.clone()));
        }
        for (ns, contents) in by_ns {
            let mut root = Compound::new();
            root.insert("contents".into(), Tag::Compound(contents));
            let name = if ns == "minecraft" {
                "command_storage_minecraft".to_owned()
            } else {
                format!("command_storage_{ns}")
            };
            v.push((name, root));
        }
        v
    }

    /// Loads one saved data file by name.
    pub fn load_saved(&mut self, name: &str, data: &Compound) {
        match name {
            "game_rules" => self.rules_of_mut(crate::border::OVERWORLD).load_nbt(data),
            "scoreboard" => self.scoreboard.load_nbt(data),
            "custom_boss_events" => self.bossbars.load_nbt(data),
            "scheduled_events" => self.load_events(data),
            "random_sequences" => self.seq().load_nbt(data),
            "magnetite_datapacks" => {
                let ids = |key: &str| match data.get(key) {
                    Some(Tag::List(l)) => {
                        let names = l.iter().filter_map(Tag::as_str);
                        Some(names.map(str::to_owned).collect())
                    }
                    _ => None,
                };
                if let Some(on) = ids("Enabled") {
                    let off = ids("Disabled");
                    self.pack_choice = Some(PackChoice { on, off });
                }
            }
            n => {
                if let Some(ns) = n.strip_prefix("command_storage_")
                    && let Some(Tag::Compound(contents)) = data.get("contents")
                {
                    for (path, t) in contents {
                        if let Tag::Compound(c) = t {
                            self.storage.insert(format!("{ns}:{path}"), c.clone());
                        }
                    }
                }
            }
        }
    }

    fn events_nbt(&self) -> Compound {
        let mut sorted = self.scheduled.clone();
        sorted.sort_by_key(|s| (s.time, s.seq));
        let list = sorted
            .iter()
            .map(|s| {
                let mut e = Compound::new();
                e.insert("trigger_time".into(), Tag::Long(s.time));
                e.insert("id".into(), Tag::String(s.id.clone()));
                let mut cb = Compound::new();
                match s.id.strip_prefix('#') {
                    Some(tag) => {
                        cb.insert("type".into(), Tag::String("minecraft:function_tag".into()));
                        cb.insert("id".into(), Tag::String(tag.to_owned()));
                    }
                    None => {
                        cb.insert("type".into(), Tag::String("minecraft:function".into()));
                        cb.insert("id".into(), Tag::String(s.id.clone()));
                    }
                }
                e.insert("callback".into(), Tag::Compound(cb));
                Tag::Compound(e)
            })
            .collect();
        let mut root = Compound::new();
        root.insert("events".into(), Tag::List(list));
        root
    }

    fn load_events(&mut self, data: &Compound) {
        self.scheduled.clear();
        if let Some(Tag::List(l)) = data.get("events") {
            for e in l.iter().filter_map(Tag::as_compound) {
                let (Some(time), Some(id)) = (
                    e.get("trigger_time").and_then(Tag::as_i64),
                    e.get("id").and_then(Tag::as_str),
                ) else {
                    continue;
                };
                self.next_seq += 1;
                self.scheduled.push(Scheduled {
                    id: id.to_owned(),
                    time,
                    seq: self.next_seq,
                });
            }
        }
        self.dirty = false;
    }

    /// The random sequences.
    pub fn seq(&self) -> std::sync::MutexGuard<'_, crate::sequences::RandomSequences> {
        self.sequences.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Dimension id of the active border.
    pub fn active_border_dim(&self) -> &str {
        if self.border_dim.is_empty() {
            crate::border::OVERWORLD
        } else {
            &self.border_dim
        }
    }

    /// Makes the border and game rules of a dimension the ones commands act on.
    pub fn switch_world(&mut self, dim: &str) {
        if dim == self.active_border_dim() {
            return;
        }
        let next = self.other_rules.remove(dim).unwrap_or_default();
        let rules = std::mem::replace(&mut self.rules, next);
        let old_dim = self.active_border_dim().to_owned();
        self.other_rules.insert(old_dim, rules);
        let next = self.other_borders.remove(dim);
        let next = next.unwrap_or_else(|| WorldBorder::of(dim));
        let old = std::mem::replace(&mut self.border, next);
        let old_dim = self.active_border_dim().to_owned();
        self.other_borders.insert(old_dim, old);
        self.border_dim = dim.to_owned();
    }

    /// Game rules of a dimension.
    pub fn rules_of(&self, dim: &str) -> std::borrow::Cow<'_, GameRules> {
        use std::borrow::Cow;
        if dim == self.active_border_dim() {
            return Cow::Borrowed(&self.rules);
        }
        let other = self.other_rules.get(dim);
        other.map_or_else(|| Cow::Owned(GameRules::default()), Cow::Borrowed)
    }

    /// Game rules of a dimension.
    pub fn rules_of_mut(&mut self, dim: &str) -> &mut GameRules {
        if dim == self.active_border_dim() {
            &mut self.rules
        } else {
            self.other_rules.entry(dim.to_owned()).or_default()
        }
    }

    /// Border of a dimension.
    pub fn border_of(&self, dim: &str) -> Option<&WorldBorder> {
        if dim == self.active_border_dim() {
            Some(&self.border)
        } else {
            self.other_borders.get(dim)
        }
    }

    /// Border of a dimension.
    pub fn border_of_mut(&mut self, dim: &str) -> &mut WorldBorder {
        if dim == self.active_border_dim() {
            &mut self.border
        } else {
            let others = self.other_borders.entry(dim.to_owned());
            others.or_insert_with(|| WorldBorder::of(dim))
        }
    }

    /// Every border with its dimension id.
    pub fn borders(&self) -> Vec<(&str, &WorldBorder)> {
        let mut v = vec![(self.active_border_dim(), &self.border)];
        v.extend(self.other_borders.iter().map(|(d, b)| (d.as_str(), b)));
        v
    }

    /// Advances every moving border by one tick.
    pub fn tick_borders(&mut self) {
        self.border.tick();
        for b in self.other_borders.values_mut() {
            b.tick();
        }
    }

    /// Takes the queued border packets.
    pub fn border_packets(&mut self) -> Vec<(String, Vec<u8>)> {
        let mut v: Vec<(String, Vec<u8>)> = std::mem::take(&mut self.border.out.all)
            .into_iter()
            .map(|b| (self.active_border_dim().to_owned(), b))
            .collect();
        for (d, b) in &mut self.other_borders {
            v.extend(
                std::mem::take(&mut b.out.all)
                    .into_iter()
                    .map(|p| (d.clone(), p)),
            );
        }
        v
    }

    /// Takes every queued packet but those of borders and the scoreboard.
    pub fn drain_outbox(&mut self) -> Outbox {
        let mut all = Outbox::default();
        all.absorb(&mut self.out);
        all.absorb(&mut self.bossbars.out);
        all.absorb(&mut self.tick.out);
        all
    }

    /// Packets that bring a joining player up to date.
    pub fn join_packets(&self) -> Vec<Vec<u8>> {
        use magnetite_protocol::Packet;
        vec![
            self.border.init_packet().to_bytes(),
            self.tick.state_packet().to_bytes(),
            self.tick.step_packet().to_bytes(),
        ]
    }
}

/// Id with the minecraft namespace when none is given.
pub fn normalize(id: &str) -> String {
    if id.contains(':') {
        id.to_owned()
    } else {
        format!("minecraft:{id}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schedule_replace_and_due_order() {
        let mut s = CommandState::default();
        s.schedule("a:b", 10, true);
        s.schedule("c:d", 5, true);
        s.schedule("a:b", 7, true);
        assert_eq!(s.scheduled.len(), 2);
        let due = s.take_due(10);
        assert_eq!(due[0].id, "c:d");
        assert_eq!(due[1].id, "a:b");
        assert!(s.scheduled.is_empty());
    }

    #[test]
    fn saved_roundtrip_keeps_storage() {
        let mut s = CommandState::default();
        let mut c = Compound::new();
        c.insert("x".into(), Tag::Int(1));
        s.storage_set("foo:bar", c);
        s.schedule("a:b", 3, true);
        let saved = s.saved();
        let mut t = CommandState::default();
        for (n, d) in &saved {
            t.load_saved(n, d);
        }
        assert_eq!(t.storage_get("foo:bar").get("x"), Some(&Tag::Int(1)));
        assert_eq!(t.scheduled.len(), 1);
    }
}
