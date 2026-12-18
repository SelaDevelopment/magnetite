// Animals that follow a player with their food.

use super::goals::{halt, reduced};
use super::nav;
use crate::entity::{Entity, Level, NearPlayer};
use crate::entity_events;
use crate::math::Vec3;
use magnetite_protocol::types::MetaValue;

/// The distance a mob stops at before the player.
const CLOSE: f64 = 2.5;

/// A mob walks after a player with its food.
pub(crate) struct Tempt {
    speed: f64,
    /// Item tag or item it follows.
    food: &'static str,
    /// Sudden moves of the player scare it off.
    scares: bool,
    /// Distances a grown and a young mob stop at.
    close: (f64, f64),
    player: Option<i32>,
    seen_at: Vec3,
    seen_look: (f32, f32),
    /// Goal runs before it follows food again.
    pub(super) calm: i32,
    /// The player a cat got used to.
    trusted: Option<i32>,
}

impl Tempt {
    fn new(speed: f64, food: &'static str) -> Self {
        Self {
            speed,
            food,
            scares: false,
            close: (CLOSE, CLOSE),
            player: None,
            seen_at: Vec3::ZERO,
            seen_look: (0.0, 0.0),
            calm: 0,
            trusted: None,
        }
    }

    fn shy(mut self) -> Self {
        self.scares = true;
        self
    }

    fn stops_at(mut self, grown: f64, young: f64) -> Self {
        self.close = (grown, young);
        self
    }
}

/// A player with food that a flying or hopping mob follows.
#[derive(Debug, Clone, Default)]
pub(crate) struct Lure {
    player: Option<i32>,
    calm: i32,
}

impl Lure {
    /// Looks for a player with the food. Rests first after the last one was gone.
    pub(super) fn pulls<P>(
        &mut self,
        e: &Entity<P>,
        level: &impl Level,
        food: &dyn Fn(i32) -> bool,
    ) -> bool {
        if self.calm > 0 {
            self.calm -= 1;
            return false;
        }
        self.player = e.tempting_player(level, food).map(|p| p.id);
        self.player.is_some()
    }

    /// The player it follows.
    pub(super) fn player(&self, level: &impl Level) -> Option<NearPlayer> {
        let id = self.player?;
        level.player(id).or_else(|| level.living(id))
    }

    /// The player is gone.
    pub(super) fn lose(&mut self) {
        *self = Self {
            player: None,
            calm: reduced(100),
        };
    }
}

/// The Paper VanillaGoal key name of the goal.
pub(super) fn paper_key(mob: &str) -> &'static str {
    match mob {
        "cat" => "cat_tempt",
        "ocelot" => "ocelot_tempt",
        _ => "tempt",
    }
}

/// The food a mob type follows with the goal priority.
pub(super) fn goals_for(name: &str) -> Vec<(i32, Tempt)> {
    let one = |priority: i32, t: Tempt| vec![(priority, t)];
    match name {
        "bee" => one(3, Tempt::new(1.25, "#minecraft:bee_food")),
        "chicken" => one(3, Tempt::new(1.0, "#minecraft:chicken_food")),
        "cow" | "mooshroom" => one(3, Tempt::new(1.25, "#minecraft:cow_food")),
        "sheep" => one(3, Tempt::new(1.1, "#minecraft:sheep_food")),
        "rabbit" => one(3, Tempt::new(1.0, "#minecraft:rabbit_food")),
        "pig" => vec![
            (4, Tempt::new(1.2, "minecraft:carrot_on_a_stick")),
            (4, Tempt::new(1.2, "#minecraft:pig_food")),
        ],
        "horse" | "donkey" | "mule" => one(3, Tempt::new(1.25, "#minecraft:horse_tempt_items")),
        "zombie_horse" => one(3, Tempt::new(1.25, "#minecraft:zombie_horse_food")),
        "llama" | "trader_llama" => one(5, Tempt::new(1.25, "#minecraft:llama_tempt_items")),
        "cat" => one(4, Tempt::new(0.6, "#minecraft:cat_food").shy()),
        "ocelot" => one(3, Tempt::new(0.6, "#minecraft:ocelot_food").shy()),
        "panda" => one(4, Tempt::new(1.0, "#minecraft:panda_food")),
        "turtle" => one(2, Tempt::new(1.1, "#minecraft:turtle_food")),
        "strider" => one(3, Tempt::new(1.4, "#minecraft:strider_tempt_items")),
        "armadillo" => one(
            3,
            Tempt::new(1.25, "#minecraft:armadillo_food").stops_at(2.0, 1.0),
        ),
        "camel" => one(
            3,
            Tempt::new(2.5, "#minecraft:camel_food").stops_at(3.5, 2.5),
        ),
        "camel_husk" => one(
            3,
            Tempt::new(2.5, "#minecraft:camel_husk_food").stops_at(3.5, 2.5),
        ),
        "goat" => one(2, Tempt::new(1.25, "#minecraft:goat_food")),
        "frog" | "tadpole" => one(4, Tempt::new(1.25, "#minecraft:frog_food")),
        "axolotl" => one(4, Tempt::new(0.5, "#minecraft:axolotl_food")),
        "nautilus" => one(
            3,
            Tempt::new(1.3, "#minecraft:nautilus_food").stops_at(3.5, 2.5),
        ),
        "zombie_nautilus" => one(
            3,
            Tempt::new(0.9, "#minecraft:nautilus_food").stops_at(3.5, 2.5),
        ),
        _ => Vec::new(),
    }
}

// True when an item is in a tag or is the item itself.
fn matches(food: &str, item: i32) -> bool {
    match food.strip_prefix('#') {
        Some(tag) => super::sulfur::item_in_tag(tag, item),
        None => magnetite_data::registries::ITEM.id(food).map(|i| i as i32) == Some(item),
    }
}

impl<P> Entity<P> {
    /// True for an ocelot that trusts players.
    pub fn trusts_players(&self) -> bool {
        let at = magnetite_data::entity_data::ocelot::DATA_TRUSTING.index;
        matches!(self.meta.get(at), Some(MetaValue::Boolean(true)))
    }

    /// The player whose food this mob follows after plugins were asked.
    pub(crate) fn tempting_player(
        &self,
        level: &impl Level,
        food: &dyn Fn(i32) -> bool,
    ) -> Option<NearPlayer> {
        let range = self.mob_attribute("tempt_range").map_or(10.0, |(_, v)| v);
        let found = level.nearest_player_where(self.pos, range.max(2.0), &|p| {
            // Sneaking and invisible players are noticed from closer by.
            let seen = (range * level.visibility(p.id, self.kind.id)).max(2.0);
            p.pos.distance_sqr(self.pos) <= seen * seen
                && !level.spectator(p.id)
                && level.holds(p.id, food)
        })?;
        let Some(to) = entity_events::tempted(self, level, found.id) else {
            return Some(found);
        };
        let id = to?;
        level.player(id).or_else(|| level.living(id))
    }
}

/// Vanilla canUse of the tempt goal.
pub(crate) fn can_use<P>(g: &mut Tempt, e: &mut Entity<P>, level: &impl Level) -> bool {
    if g.calm > 0 {
        g.calm -= 1;
        return false;
    }
    if e.m().x.name == "cat" && e.owner_uuid().is_some() {
        return false;
    }
    let food = g.food;
    g.player = e
        .tempting_player(level, &|item| matches(food, item))
        .map(|p| p.id);
    g.player.is_some()
}

/// Vanilla canContinueToUse of the tempt goal.
pub(crate) fn can_continue<P>(g: &mut Tempt, e: &mut Entity<P>, level: &impl Level) -> bool {
    let calm = g.trusted.is_some() && g.trusted == g.player
        || e.m().x.name == "ocelot" && e.trusts_players();
    if g.scares && !calm {
        let Some(p) = g
            .player
            .and_then(|id| level.player(id).or_else(|| level.living(id)))
        else {
            return false;
        };
        let look = level.look_of(p.id).unwrap_or(g.seen_look);
        if p.pos.distance_sqr(e.pos) < 36.0 {
            let turned =
                (look.1 - g.seen_look.1).abs() > 5.0 || (look.0 - g.seen_look.0).abs() > 5.0;
            if p.pos.distance_sqr(g.seen_at) > 0.010000000000000002 || turned {
                return false;
            }
        } else {
            g.seen_at = p.pos;
        }
        g.seen_look = look;
    }
    can_use(g, e, level)
}

/// Vanilla start of the tempt goal.
pub(crate) fn start(g: &mut Tempt, level: &impl Level) {
    if let Some(p) = g
        .player
        .and_then(|id| level.player(id).or_else(|| level.living(id)))
    {
        g.seen_at = p.pos;
    }
}

/// Vanilla stop of the tempt goal.
pub(crate) fn stop<P>(g: &mut Tempt, e: &mut Entity<P>) {
    g.player = None;
    g.calm = reduced(100);
    halt(e);
}

/// Vanilla tick of the tempt goal.
pub(crate) fn tick<P>(g: &mut Tempt, e: &mut Entity<P>, level: &impl Level) {
    let Some(p) = g
        .player
        .and_then(|id| level.player(id).or_else(|| level.living(id)))
    else {
        return;
    };
    let eye = Vec3::new(p.pos.x, p.pos.y + p.eye_height, p.pos.z);
    e.m().look.set_look_at(eye);
    let close = if e.m().x.age < 0 {
        g.close.1
    } else {
        g.close.0
    };
    if e.pos.distance_sqr(p.pos) < close * close {
        halt(e);
    } else {
        let speed = e.wet_pace(g.speed);
        nav::move_to(e, level, p.pos, speed);
    }
    if e.m().x.name != "cat" {
        return;
    }
    if g.trusted.is_none() && e.rng.next_int(reduced(600)) == 0 {
        g.trusted = g.player;
    } else if e.rng.next_int(reduced(500)) == 0 {
        g.trusted = None;
    }
}
