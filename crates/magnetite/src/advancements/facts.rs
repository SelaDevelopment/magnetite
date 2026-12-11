// Snapshots of what happened, taken at the hook and judged later with the world in hand.

use crate::game::GameEntity;
use magnetite_entity::item_to_nbt;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::ItemStack;
use std::collections::BTreeMap;

/// An item stack in saved form.
#[derive(Debug, Clone, Default)]
pub(crate) struct ItemF {
    pub id: String,
    pub count: i32,
    pub comps: Compound,
}

impl ItemF {
    pub(crate) fn of(s: &ItemStack) -> ItemF {
        if s.is_empty() {
            return ItemF {
                id: "minecraft:air".into(),
                ..Default::default()
            };
        }
        let t = item_to_nbt(s);
        ItemF {
            id: t
                .get("id")
                .and_then(Tag::as_str)
                .unwrap_or("minecraft:air")
                .to_owned(),
            count: s.count,
            comps: match t.get("components") {
                Some(Tag::Compound(c)) => c.clone(),
                _ => Compound::new(),
            },
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.id == "minecraft:air" || self.count <= 0
    }
}

/// An entity at the time of an event.
#[derive(Debug, Clone, Default)]
pub(crate) struct EntF {
    pub kind: String,
    pub pos: [f64; 3],
    pub nbt: Compound,
    pub baby: bool,
    pub on_fire: bool,
    pub sneaking: bool,
    pub sprinting: bool,
    pub on_ground: bool,
    pub equipment: BTreeMap<&'static str, ItemF>,
    pub vehicle: Option<Box<EntF>>,
    pub passengers: Vec<String>,
    pub effects: Vec<(String, i32, i32)>,
}

impl EntF {
    pub(crate) fn of(e: &GameEntity) -> EntF {
        let mut f = EntF {
            kind: e.kind.name.to_owned(),
            pos: [e.pos.x, e.pos.y, e.pos.z],
            on_ground: e.on_ground,
            ..Default::default()
        };
        if let Some(p) = e.player() {
            let flags = p.host.flags.load(std::sync::atomic::Ordering::Relaxed);
            f.sneaking = flags & crate::host::flag::SNEAKING != 0;
            f.sprinting = p.sprinting;
            f.effects = p
                .survival
                .effects
                .iter()
                .filter_map(|x| {
                    magnetite_data::registries::MOB_EFFECT
                        .name(x.id as u32)
                        .map(|n| (n.to_owned(), x.amplifier, x.duration))
                })
                .collect();
            let inv = &p.inventory.slots;
            for (name, slot) in [
                ("mainhand", p.inventory.selected),
                ("offhand", 40),
                ("feet", 36),
                ("legs", 37),
                ("chest", 38),
                ("head", 39),
            ] {
                if let Some(s) = inv.get(slot) {
                    f.equipment.insert(name, ItemF::of(s));
                }
            }
        } else if let Some(tag) = magnetite_entity::nbt::entity_to_nbt(e) {
            f.baby = tag.get("Age").and_then(Tag::as_i64).is_some_and(|a| a < 0);
            f.on_fire = tag.get("Fire").and_then(Tag::as_i64).is_some_and(|a| a > 0);
            if let Some(Tag::Compound(eq)) = tag.get("equipment") {
                for (name, key) in [
                    ("mainhand", "mainhand"),
                    ("offhand", "offhand"),
                    ("feet", "feet"),
                    ("legs", "legs"),
                    ("chest", "chest"),
                    ("head", "head"),
                    ("body", "body"),
                ] {
                    if let Some(Tag::Compound(it)) = eq.get(key)
                        && let Some(s) = magnetite_entity::item_from_nbt(it)
                    {
                        f.equipment.insert(name, ItemF::of(&s));
                    }
                }
            }
            f.nbt = tag;
        }
        f
    }
}

/// A place with what was there.
#[derive(Debug, Clone, Default)]
pub(crate) struct LocF {
    pub pos: [i32; 3],
    pub state: u32,
    pub tool: Option<ItemF>,
}

/// One value of an event.
#[derive(Debug, Clone)]
#[allow(clippy::large_enum_variant)]
pub(crate) enum Arg {
    Item(ItemF),
    Items(Vec<ItemF>),
    Entity(EntF),
    Loc(LocF),
    Num(f64),
    Str(String),
    Pos([f64; 3]),
    Ents(Vec<EntF>),
    /// An entity looked up by id when the event is judged.
    EntId(i32),
    /// Entities looked up by id when the event is judged.
    EntIds(Vec<i32>),
    /// A player looked up by uuid when the event is judged.
    Player(uuid::Uuid),
    Dmg(DmgF),
}

/// A hit with its damage numbers and who caused it.
#[derive(Debug, Clone, Default)]
pub(crate) struct DmgF {
    pub dealt: f64,
    pub taken: f64,
    pub blocked: bool,
    pub kind: String,
    pub source: Option<i32>,
    pub direct: Option<i32>,
    pub source_f: Option<EntF>,
    pub direct_f: Option<EntF>,
}

/// A trigger firing with its facts.
#[derive(Debug, Clone)]
pub(crate) struct Event {
    pub trigger: &'static str,
    pub args: Vec<(&'static str, Arg)>,
}

impl Arg {
    /// Converts a value an entity tick queued.
    pub(crate) fn from_t(t: magnetite_entity::TArg) -> Arg {
        use magnetite_entity::TArg;
        match t {
            TArg::Num(n) => Arg::Num(n),
            TArg::Str(s) => Arg::Str(s),
            TArg::Pos(p) => Arg::Pos(p),
            TArg::Ent(i) => Arg::EntId(i),
            TArg::Ents(i) => Arg::EntIds(i),
            TArg::Item(s) => Arg::Item(ItemF::of(&s)),
            TArg::Items(l) => Arg::Items(l.iter().map(ItemF::of).collect()),
            TArg::Loc(pos, state) => Arg::Loc(LocF {
                pos,
                state,
                tool: None,
            }),
        }
    }
}
