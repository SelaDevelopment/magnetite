use crate::lang::text;
use crate::outbox::Outbox;
use crate::util::component_from_nbt;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::packets::play::{BossEvent, BossEventOp};
use magnetite_text::{Component, NamedColor};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

/// Boss bar color names in ordinal order.
pub const COLORS: [&str; 7] = ["pink", "blue", "red", "green", "yellow", "purple", "white"];
/// Boss bar style names in ordinal order.
pub const STYLES: [&str; 5] = [
    "progress",
    "notched_6",
    "notched_10",
    "notched_12",
    "notched_20",
];

fn format_color(color: usize) -> NamedColor {
    [
        NamedColor::LightPurple,
        NamedColor::Blue,
        NamedColor::Red,
        NamedColor::Green,
        NamedColor::Yellow,
        NamedColor::DarkPurple,
        NamedColor::White,
    ][color]
}

/// A custom boss bar.
#[derive(Debug, Clone, PartialEq)]
pub struct Bar {
    /// Network id.
    pub uuid: Uuid,
    /// Command id such as minecraft:foo.
    pub id: String,
    /// Title.
    pub name: Component,
    /// Whether it is shown.
    pub visible: bool,
    /// Current value.
    pub value: i32,
    /// Maximum value.
    pub max: i32,
    /// Color ordinal.
    pub color: usize,
    /// Style ordinal.
    pub style: usize,
    /// Darken the screen.
    pub darken: bool,
    /// Play boss music.
    pub music: bool,
    /// Create fog.
    pub fog: bool,
    /// Players that should see the bar.
    pub players: BTreeSet<Uuid>,
}

impl Bar {
    /// Progress from zero to one.
    pub fn progress(&self) -> f32 {
        (self.value as f32 / self.max as f32).clamp(0.0, 1.0)
    }

    /// Name in brackets with the bar color for feedback.
    pub fn display_name(&self) -> Component {
        text("[")
            .append(self.name.clone())
            .append(text("]"))
            .color(format_color(self.color))
    }

    fn flags(&self) -> u8 {
        u8::from(self.darken) | (u8::from(self.music) << 1) | (u8::from(self.fog) << 2)
    }

    fn add_op(&self) -> BossEventOp {
        BossEventOp::Add {
            name: self.name.clone(),
            progress: self.progress(),
            color: self.color as i32,
            overlay: self.style as i32,
            flags: self.flags(),
        }
    }
}

/// All custom boss bars.
#[derive(Debug, Default, Clone)]
pub struct BossBars {
    /// Bars by command id.
    pub bars: BTreeMap<String, Bar>,
    online: BTreeSet<Uuid>,
    sig: (usize, u128, u128),
    /// Packets to send.
    pub out: Outbox,
}

impl BossBars {
    /// Normalized id with the minecraft namespace.
    pub fn normalize(id: &str) -> String {
        if id.contains(':') {
            id.to_owned()
        } else {
            format!("minecraft:{id}")
        }
    }

    /// Creates a bar.
    pub fn create(&mut self, id: &str, name: Component) {
        let id = Self::normalize(id);
        self.bars.insert(
            id.clone(),
            Bar {
                uuid: Uuid::new_v4(),
                id,
                name,
                visible: true,
                value: 0,
                max: 100,
                color: 6,
                style: 0,
                darken: false,
                music: false,
                fog: false,
                players: BTreeSet::new(),
            },
        );
    }

    /// Bar by id.
    pub fn get(&self, id: &str) -> Option<&Bar> {
        self.bars.get(&Self::normalize(id))
    }

    fn viewers(&self, b: &Bar) -> Vec<Uuid> {
        b.players.intersection(&self.online).copied().collect()
    }

    fn send_all(&mut self, id: &str, op: impl Fn(&Bar) -> BossEventOp) {
        let Some(b) = self.bars.get(id) else {
            return;
        };
        if !b.visible {
            return;
        }
        let packet = BossEvent {
            id: b.uuid,
            op: op(b),
        };
        for v in self.viewers(b) {
            self.out.send(v, &packet);
        }
    }

    /// Removes a bar and hides it from its players.
    pub fn remove(&mut self, id: &str) {
        let id = Self::normalize(id);
        let Some(b) = self.bars.get(&id) else {
            return;
        };
        if b.visible {
            let packet = BossEvent {
                id: b.uuid,
                op: BossEventOp::Remove,
            };
            for v in self.viewers(b) {
                self.out.send(v, &packet);
            }
        }
        self.bars.remove(&id);
    }

    /// Sets the value and updates progress.
    pub fn set_value(&mut self, id: &str, v: i32) {
        let id = Self::normalize(id);
        let Some(b) = self.bars.get_mut(&id) else {
            return;
        };
        let before = b.progress();
        b.value = v;
        if b.progress() != before {
            self.send_all(&id, |b| BossEventOp::UpdateProgress(b.progress()));
        }
    }

    /// Sets the maximum and updates progress.
    pub fn set_max(&mut self, id: &str, v: i32) {
        let id = Self::normalize(id);
        let Some(b) = self.bars.get_mut(&id) else {
            return;
        };
        let before = b.progress();
        b.max = v;
        if b.progress() != before {
            self.send_all(&id, |b| BossEventOp::UpdateProgress(b.progress()));
        }
    }

    /// Sets the title.
    pub fn set_name(&mut self, id: &str, n: Component) {
        let id = Self::normalize(id);
        if let Some(b) = self.bars.get_mut(&id) {
            b.name = n;
        }
        self.send_all(&id, |b| BossEventOp::UpdateName(b.name.clone()));
    }

    /// Sets the color.
    pub fn set_color(&mut self, id: &str, c: usize) {
        let id = Self::normalize(id);
        if let Some(b) = self.bars.get_mut(&id) {
            b.color = c;
        }
        self.send_all(&id, |b| BossEventOp::UpdateStyle {
            color: b.color as i32,
            overlay: b.style as i32,
        });
    }

    /// Sets the style.
    pub fn set_style(&mut self, id: &str, s: usize) {
        let id = Self::normalize(id);
        if let Some(b) = self.bars.get_mut(&id) {
            b.style = s;
        }
        self.send_all(&id, |b| BossEventOp::UpdateStyle {
            color: b.color as i32,
            overlay: b.style as i32,
        });
    }

    /// Shows or hides the bar.
    pub fn set_visible(&mut self, id: &str, v: bool) {
        let id = Self::normalize(id);
        let Some(b) = self.bars.get_mut(&id) else {
            return;
        };
        if b.visible == v {
            return;
        }
        b.visible = v;
        let packet = BossEvent {
            id: b.uuid,
            op: if v { b.add_op() } else { BossEventOp::Remove },
        };
        for u in self.viewers(&self.bars[&id]) {
            self.out.send(u, &packet);
        }
    }

    /// Replaces the players of a bar, true when something changed.
    pub fn set_players(&mut self, id: &str, players: &[Uuid]) -> bool {
        let id = Self::normalize(id);
        let Some(b) = self.bars.get(&id) else {
            return false;
        };
        let want: BTreeSet<Uuid> = players.iter().copied().collect();
        if b.players == want {
            return false;
        }
        let (add, remove): (Vec<Uuid>, Vec<Uuid>) = (
            want.difference(&b.players).copied().collect(),
            b.players.difference(&want).copied().collect(),
        );
        for u in remove {
            self.hide_from(&id, u);
            if let Some(b) = self.bars.get_mut(&id) {
                b.players.remove(&u);
            }
        }
        for u in add {
            if let Some(b) = self.bars.get_mut(&id) {
                b.players.insert(u);
            }
            self.show_to(&id, u);
        }
        true
    }

    /// Removes every player from a bar.
    pub fn clear_players(&mut self, id: &str) {
        self.set_players(id, &[]);
    }

    fn show_to(&mut self, id: &str, u: Uuid) {
        if !self.online.contains(&u) {
            return;
        }
        if let Some(b) = self.bars.get(id).filter(|b| b.visible) {
            let p = BossEvent {
                id: b.uuid,
                op: b.add_op(),
            };
            self.out.send(u, &p);
        }
    }

    fn hide_from(&mut self, id: &str, u: Uuid) {
        if !self.online.contains(&u) {
            return;
        }
        if let Some(b) = self.bars.get(id).filter(|b| b.visible) {
            let p = BossEvent {
                id: b.uuid,
                op: BossEventOp::Remove,
            };
            self.out.send(u, &p);
        }
    }

    /// Brings the online set in line with the players when their signature changed.
    pub fn sync_if_changed(&mut self, sig: (usize, u128, u128), now: impl FnOnce() -> Vec<Uuid>) {
        if self.sig != sig {
            self.sig = sig;
            let list = now();
            self.sync_online(&list);
        }
    }

    /// Brings the online set in line with the given players.
    pub fn sync_online(&mut self, now: &[Uuid]) {
        let gone: Vec<Uuid> = self
            .online
            .iter()
            .filter(|u| !now.contains(u))
            .copied()
            .collect();
        for u in gone {
            self.player_left(u);
        }
        for u in now {
            if !self.online.contains(u) {
                self.player_joined(*u);
            }
        }
    }

    /// Called when a player joins, shows bars they are on.
    pub fn player_joined(&mut self, u: Uuid) {
        self.online.insert(u);
        let ids: Vec<String> = self
            .bars
            .values()
            .filter(|b| b.players.contains(&u))
            .map(|b| b.id.clone())
            .collect();
        for id in ids {
            self.show_to(&id, u);
        }
    }

    /// Called when a player leaves.
    pub fn player_left(&mut self, u: Uuid) {
        self.online.remove(&u);
    }

    /// Saved form, a compound per bar id in the vanilla custom boss events layout.
    pub fn to_nbt(&self) -> Compound {
        let mut root = Compound::new();
        for b in self.bars.values() {
            let mut c = Compound::new();
            c.insert("Name".into(), b.name.to_nbt());
            c.insert("Visible".into(), Tag::from(b.visible));
            c.insert("Value".into(), Tag::Int(b.value));
            c.insert("Max".into(), Tag::Int(b.max));
            c.insert("Color".into(), Tag::String(COLORS[b.color].into()));
            c.insert("Overlay".into(), Tag::String(STYLES[b.style].into()));
            c.insert("DarkenScreen".into(), Tag::from(b.darken));
            c.insert("PlayBossMusic".into(), Tag::from(b.music));
            c.insert("CreateWorldFog".into(), Tag::from(b.fog));
            c.insert(
                "Players".into(),
                Tag::List(
                    b.players
                        .iter()
                        .map(|u| {
                            let (a, bb) = u.as_u64_pair();
                            Tag::IntArray(vec![
                                (a >> 32) as i32,
                                a as i32,
                                (bb >> 32) as i32,
                                bb as i32,
                            ])
                        })
                        .collect(),
                ),
            );
            c.insert("Uuid".into(), uuid_tag(&b.uuid));
            root.insert(b.id.clone(), Tag::Compound(c));
        }
        root
    }

    /// Loads the saved form, replacing all bars.
    pub fn load_nbt(&mut self, root: &Compound) {
        self.bars.clear();
        for (id, t) in root {
            let Some(c) = t.as_compound() else { continue };
            let get_i = |k: &str, d: i64| c.get(k).and_then(Tag::as_i64).unwrap_or(d);
            let get_b = |k: &str, d: bool| c.get(k).and_then(Tag::as_i64).map_or(d, |v| v != 0);
            let color = c
                .get("Color")
                .and_then(Tag::as_str)
                .and_then(|n| COLORS.iter().position(|x| *x == n))
                .unwrap_or(6);
            let style = c
                .get("Overlay")
                .and_then(Tag::as_str)
                .and_then(|n| STYLES.iter().position(|x| *x == n))
                .unwrap_or(0);
            let mut players = BTreeSet::new();
            if let Some(Tag::List(l)) = c.get("Players") {
                players.extend(l.iter().filter_map(uuid_from_tag));
            }
            let id = Self::normalize(id);
            self.bars.insert(
                id.clone(),
                Bar {
                    uuid: c
                        .get("Uuid")
                        .and_then(uuid_from_tag)
                        .unwrap_or_else(Uuid::new_v4),
                    id,
                    name: c.get("Name").map_or_else(|| text(""), component_from_nbt),
                    visible: get_b("Visible", true),
                    value: get_i("Value", 0) as i32,
                    max: (get_i("Max", 100) as i32).max(1),
                    color,
                    style,
                    darken: get_b("DarkenScreen", false),
                    music: get_b("PlayBossMusic", false),
                    fog: get_b("CreateWorldFog", false),
                    players,
                },
            );
        }
    }
}

fn uuid_tag(u: &Uuid) -> Tag {
    let (a, b) = u.as_u64_pair();
    Tag::IntArray(vec![(a >> 32) as i32, a as i32, (b >> 32) as i32, b as i32])
}

fn uuid_from_tag(t: &Tag) -> Option<Uuid> {
    match t {
        Tag::IntArray(v) if v.len() == 4 => {
            let a = ((v[0] as u32 as u64) << 32) | v[1] as u32 as u64;
            let b = ((v[2] as u32 as u64) << 32) | v[3] as u32 as u64;
            Some(Uuid::from_u64_pair(a, b))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn players_and_updates_send_packets() {
        let mut b = BossBars::default();
        let me = Uuid::from_u128(1);
        b.player_joined(me);
        b.create("foo", text("Foo"));
        assert!(b.set_players("foo", &[me]));
        assert_eq!(b.out.to.len(), 1);
        b.set_value("foo", 50);
        assert_eq!(b.out.to.len(), 2);
        b.set_visible("foo", false);
        assert_eq!(b.out.to.len(), 3);
        assert!(!b.set_players("foo", &[me]));
        b.remove("foo");
        assert!(b.get("foo").is_none());
    }

    #[test]
    fn save_roundtrip() {
        let mut b = BossBars::default();
        b.create("minecraft:x", text("X"));
        b.set_color("x", 2);
        b.set_players("x", &[Uuid::from_u128(5)]);
        let saved = b.to_nbt();
        let mut c = BossBars::default();
        c.load_nbt(&saved);
        let bar = c.get("x").unwrap();
        assert_eq!(bar.color, 2);
        assert!(bar.players.contains(&Uuid::from_u128(5)));
        assert_eq!(bar.uuid, b.get("x").unwrap().uuid);
    }
}
