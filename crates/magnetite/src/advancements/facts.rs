// Snapshots of what happened.

use crate::game::{Game, GameEntity};
use crate::host_loot_env::common_components;
use magnetite_entity::loot::LootEntity;
use magnetite_entity::nbt::entity_to_nbt;
use magnetite_entity::{DamageSource, EffectSpec, Entity, item_to_nbt};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::ItemStack;

/// An item stack in saved form.
#[derive(Debug, Clone, Default)]
pub(crate) struct ItemF {
    pub id: String,
    pub count: i32,
    pub comps: Compound,
}

impl ItemF {
    /// An empty slot.
    pub(crate) fn air() -> ItemF {
        ItemF {
            id: "minecraft:air".into(),
            ..Default::default()
        }
    }

    pub(crate) fn of(s: &ItemStack) -> ItemF {
        if s.is_empty() {
            return ItemF::air();
        }
        ItemF {
            count: s.count,
            ..ItemF::from_saved(&item_to_nbt(s))
        }
    }

    /// Reads the saved form. An empty compound is an empty slot.
    pub(crate) fn from_saved(t: &Compound) -> ItemF {
        let Some(id) = t.get("id").and_then(Tag::as_str) else {
            return ItemF::air();
        };
        ItemF {
            id: id.to_owned(),
            count: t.get("count").and_then(Tag::as_i64).unwrap_or(1) as i32,
            comps: match t.get("components") {
                Some(Tag::Compound(c)) => c.clone(),
                _ => Compound::new(),
            },
        }
    }

    /// The saved form.
    pub(crate) fn saved(&self) -> Compound {
        Compound::from_iter([
            ("id".to_owned(), Tag::String(self.id.clone())),
            ("count".to_owned(), Tag::Int(self.count)),
            ("components".to_owned(), Tag::Compound(self.comps.clone())),
        ])
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.id == "minecraft:air" || self.count <= 0
    }
}

/// An entity at the time of an event.
#[derive(Debug, Clone, Default)]
pub(crate) struct EntF {
    /// What loot rules know of it.
    pub seen: LootEntity,
    pub uuid: uuid::Uuid,
    pub pos: [f64; 3],
    pub effects: Vec<EffectSpec>,
    pub vehicle: Option<i32>,
    pub passengers: Vec<i32>,
    pub target: Option<i32>,
    /// Block it stands on.
    pub stands_on: [i32; 3],
    /// Block below that changes its movement.
    pub below: [i32; 3],
    /// Fires a lightning bolt lit and the entities it hit.
    pub bolt: Option<(i32, Vec<i32>)>,
    /// Saved data of an entity outside the world.
    pub saved: Option<Box<Compound>>,
}

impl EntF {
    pub(crate) fn of(e: &GameEntity) -> EntF {
        let mut f = EntF::from(e, crate::combat::loot_of(e));
        if let Some(p) = e.player() {
            f.effects.clone_from(&p.survival.effects);
        }
        f
    }

    /// An entity that is not in the world yet.
    pub(crate) fn unborn<P>(e: &Entity<P>) -> EntF {
        EntF {
            saved: entity_to_nbt(e).map(Box::new),
            ..EntF::from(e, e.loot_entity())
        }
    }

    fn from<P>(e: &Entity<P>, seen: LootEntity) -> EntF {
        let bolt = e
            .thing()
            .filter(|_| e.kind.name == "minecraft:lightning_bolt");
        EntF {
            seen,
            uuid: e.uuid,
            pos: e.pos.to_array(),
            effects: e.mob_effects.clone(),
            vehicle: e.vehicle,
            passengers: e.passengers.clone(),
            target: e.mob().and_then(|m| m.x.target),
            stands_on: e.on_pos(1.0e-5),
            below: e.on_pos(0.500001),
            bolt: bolt.map(|t| (t.api.fires, t.api.struck.clone())),
            saved: None,
        }
    }

    /// The entity with the facts a loot roll took of it.
    pub(crate) fn rolled(e: &GameEntity, seen: &LootEntity) -> EntF {
        let mut f = EntF::of(e);
        f.seen.clone_from(seen);
        f
    }

    /// Components every entity has.
    pub(super) fn common(&self, game: &Game) -> Compound {
        self.data(game)
            .map_or_else(Compound::new, |d| common_components(&d))
    }

    /// The saved data of the entity.
    pub(crate) fn data(&self, game: &Game) -> Option<Compound> {
        match &self.saved {
            Some(own) => Some(own.as_ref().clone()),
            None => game.command_nbt(self.seen.id),
        }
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
    Items(std::sync::Arc<[ItemF]>),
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
    /// An entity looked up by uuid when the event is judged.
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

impl DmgF {
    /// What a damage source tells before its entities are looked up.
    pub(crate) fn of(src: &DamageSource) -> DmgF {
        DmgF {
            kind: src.type_name().to_owned(),
            source: src.attacker,
            direct: src.direct_entity(),
            ..Default::default()
        }
    }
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
            TArg::Tool(pos, state, s) => Arg::Loc(LocF {
                pos,
                state,
                tool: Some(ItemF::of(&s)),
            }),
        }
    }
}
