// Mobs that run from others.

use super::nav;
use super::path::Path;
use super::random_pos::{HALF_PI, bottom_center};
use super::targets::{living, may_fight, sees};
use crate::entity::{Entity, Level, NearEntity, NearPlayer, kind_name};
use crate::gameevent::containing;
use crate::math::Vec3;
use magnetite_data::blocks::{Fluid, fluid};
use magnetite_data::{entity_data as ed, entity_facts};
use magnetite_protocol::types::MetaValue;

/// Squared distance below which a mob runs faster.
const CLOSE: f64 = 49.0;
/// Wild wolves leave the strongest llamas alone.
const STRONGEST: i32 = 5;

/// Whom a mob runs from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Threat {
    Player,
    /// Some types.
    Kinds(&'static [&'static str]),
    /// Every monster.
    Monster,
    /// Armadillos that are not rolled up.
    Armadillo,
    /// Llamas that look strong.
    Llama,
    /// Wolves without an owner.
    WildWolf,
}

/// A mob keeps its distance.
pub(crate) struct Avoid {
    threat: Threat,
    dist: f64,
    walk: f64,
    sprint: f64,
    from: Option<i32>,
    path: Path,
    to: Vec3,
}

impl Avoid {
    fn new(threat: Threat, dist: f64, walk: f64, sprint: f64) -> Self {
        Self {
            threat,
            dist,
            walk,
            sprint,
            from: None,
            path: Path::default(),
            to: Vec3::ZERO,
        }
    }

    /// The Paper VanillaGoal key name of the goal.
    pub(crate) fn paper_key(mob: &str) -> &'static str {
        match mob {
            "cat" => "cat_avoid_entity",
            "ocelot" => "ocelot_avoid_entity",
            "wolf" => "wolf_avoid_entity",
            "rabbit" => "rabbit_avoid_entity",
            "panda" => "panda_avoid",
            _ => "avoid_entity",
        }
    }
}

/// Whom a mob type runs from with the goal priority.
pub(super) fn goals_for(name: &str) -> Vec<(i32, Avoid)> {
    let a = Avoid::new;
    let kinds = Threat::Kinds;
    match name {
        "creeper" => vec![
            (3, a(kinds(&["minecraft:ocelot"]), 6.0, 1.0, 1.2)),
            (3, a(kinds(&["minecraft:cat"]), 6.0, 1.0, 1.2)),
        ],
        "skeleton" | "stray" | "bogged" | "parched" | "wither_skeleton" => {
            vec![(3, a(kinds(&["minecraft:wolf"]), 6.0, 1.0, 1.2))]
        }
        "spider" | "cave_spider" => vec![(2, a(Threat::Armadillo, 6.0, 1.0, 1.2))],
        "wolf" => vec![(3, a(Threat::Llama, 24.0, 1.5, 1.5))],
        "cod" | "salmon" | "tropical_fish" | "pufferfish" => {
            vec![(2, a(Threat::Player, 8.0, 1.6, 1.4))]
        }
        "dolphin" => {
            let guardians = kinds(&["minecraft:guardian", "minecraft:elder_guardian"]);
            vec![(9, a(guardians, 8.0, 1.0, 1.0))]
        }
        "fox" => vec![
            (4, a(Threat::Player, 16.0, 1.6, 1.4)),
            (4, a(Threat::WildWolf, 8.0, 1.6, 1.4)),
            (4, a(kinds(&["minecraft:polar_bear"]), 8.0, 1.6, 1.4)),
        ],
        "evoker" => vec![
            (2, a(Threat::Player, 8.0, 0.6, 1.0)),
            (3, a(kinds(&["minecraft:creaking"]), 8.0, 0.6, 1.0)),
        ],
        "illusioner" => vec![(3, a(kinds(&["minecraft:creaking"]), 8.0, 1.0, 1.2))],
        "pillager" | "vindicator" => {
            vec![(1, a(kinds(&["minecraft:creaking"]), 8.0, 1.0, 1.2))]
        }
        "cat" | "ocelot" => vec![(4, a(Threat::Player, 16.0, 0.8, 1.33))],
        "rabbit" => vec![
            (4, a(Threat::Player, 8.0, 2.2, 2.2)),
            (4, a(kinds(&["minecraft:wolf"]), 10.0, 2.2, 2.2)),
            (4, a(Threat::Monster, 4.0, 2.2, 2.2)),
        ],
        "panda" => vec![
            (6, a(Threat::Player, 8.0, 2.0, 2.0)),
            (6, a(Threat::Monster, 4.0, 2.0, 2.0)),
        ],
        _ => Vec::new(),
    }
}

impl<P> Entity<P> {
    // True while this mob is one that runs from others.
    fn timid(&mut self) -> bool {
        match self.m().x.name {
            "wolf" | "cat" => !self.has_owner(),
            "ocelot" => !self.trusts_players(),
            "rabbit" => !self.killer_rabbit(),
            "panda" => self.panda_worried() && self.panda_can_act(),
            "fox" => !self.fox_defends(),
            _ => true,
        }
    }

    fn flees_from(&self, threat: Threat, n: &NearEntity, level: &impl Level) -> bool {
        match threat {
            Threat::Player => {
                let fox = self.kind.name == "minecraft:fox";
                let trusted = || {
                    let who = level.uuid_of(n.id);
                    level.quiet(n.id) || who.is_some_and(|u| self.fox_trusts(u))
                };
                n.is_player && n.attackable && !(fox && trusted())
            }
            Threat::Kinds(kinds) => kinds.contains(&kind_name(n.kind)),
            Threat::Monster => entity_facts::of(n.kind).monster,
            Threat::Armadillo => {
                let state = level.meta_of(n.id, ed::armadillo::ARMADILLO_STATE.index);
                let calm = matches!(
                    state,
                    None | Some(MetaValue::ArmadilloState(super::armadillo::IDLE))
                );
                kind_name(n.kind) == "minecraft:armadillo" && calm
            }
            Threat::Llama => matches!(
                kind_name(n.kind),
                "minecraft:llama" | "minecraft:trader_llama"
            ),
            Threat::WildWolf => kind_name(n.kind) == "minecraft:wolf" && !level.tamed(n.id),
        }
    }

    // Where a swimmer flees to.
    fn swim_away(&mut self, level: &impl Level, from: Vec3) -> Option<Vec3> {
        (0..10).find_map(|_| {
            let d = self.offset_toward(16, 7, self.pos - from, HALF_PI)?;
            let at = self.pos + Vec3::new(f64::from(d[0]), f64::from(d[1]), f64::from(d[2]));
            let p = containing(at.to_array());
            let wet = fluid(level.block(p[0], p[1], p[2])) == Fluid::Water;
            wet.then(|| bottom_center(p))
        })
    }
}

// The nearest threat a mob notices.
fn nearest<P>(g: &Avoid, e: &Entity<P>, level: &impl Level) -> Option<NearPlayer> {
    if g.threat == Threat::Player {
        // Most animals have no player around.
        level.nearest_player_where(e.pos, g.dist * 2.0, &|p| p.attackable)?;
    }
    let area = e.bbox().inflate(g.dist, 3.0, g.dist);
    let mut near = Vec::new();
    level.entities_near(&area, &mut near);
    near.retain(|n| {
        let seen = (g.dist * level.visibility(n.id, e.kind.id)).max(2.0);
        n.id != e.id
            && n.alive
            && e.flees_from(g.threat, n, level)
            && n.bbox().intersects(&area)
            && n.pos.distance_sqr(e.pos) <= seen * seen
    });
    let far = |n: &NearEntity| n.pos.distance_sqr(e.pos);
    near.sort_by(|a, b| far(a).total_cmp(&far(b)));
    near.into_iter()
        .filter_map(|n| living(level, n.id))
        .find(|p| sees(e, level, p) && may_fight(e, level, p.id))
}

/// Vanilla canUse of an avoid goal.
pub(crate) fn can_use<P>(g: &mut Avoid, e: &mut Entity<P>, level: &impl Level) -> bool {
    if !e.timid() {
        return false;
    }
    let Some(t) = nearest(g, e, level) else {
        return false;
    };
    let swims = e.m().x.fly_mode != 0;
    let spot = if swims {
        e.swim_away(level, t.pos)
    } else {
        e.spot_toward(level, 16, 7, e.pos - t.pos)
    };
    let Some(to) = spot.filter(|to| t.pos.distance_sqr(*to) >= t.pos.distance_sqr(e.pos)) else {
        return false;
    };
    if !swims {
        let Some(path) = nav::plan(e, level, containing(to.to_array()), 0) else {
            return false;
        };
        g.path = path;
    }
    g.from = Some(t.id);
    g.to = to;
    // A wolf only fears llamas that look strong to it.
    g.threat != Threat::Llama || {
        let at = ed::llama::DATA_STRENGTH_ID.index;
        let strength = match level.meta_of(t.id, at) {
            Some(MetaValue::Int(s)) => s,
            _ => 0,
        };
        strength >= e.rng.next_int(STRONGEST)
    }
}

/// Vanilla canContinueToUse of an avoid goal.
pub(crate) fn can_continue<P>(e: &mut Entity<P>) -> bool {
    if e.m().x.name == "ocelot" && e.trusts_players() {
        return false;
    }
    if e.m().x.fly_mode != 0 {
        e.m().x.fly_to.is_some()
    } else {
        !e.m().nav.is_done()
    }
}

/// Vanilla start of an avoid goal.
pub(crate) fn start<P>(g: &mut Avoid, e: &mut Entity<P>, level: &impl Level) {
    forget_prey(g, e, level);
    if e.m().x.fly_mode != 0 {
        e.m().x.fly_to = Some(g.to);
        e.m().x.fly_speed = g.walk;
    } else {
        nav::follow_path(e, level, std::mem::take(&mut g.path), g.walk);
    }
}

// A wolf that flees from a llama no longer hunts.
fn forget_prey<P>(g: &Avoid, e: &mut Entity<P>, level: &impl Level) {
    if g.threat == Threat::Llama && e.m().x.target.is_some() {
        e.set_target(level, None, crate::entity_events::reason::FORGOT_TARGET);
    }
}

/// Vanilla stop of an avoid goal.
pub(crate) fn stop<P>(g: &mut Avoid, e: &mut Entity<P>) {
    g.from = None;
    e.m().x.fly_speed = 1.0;
}

/// Vanilla tick of an avoid goal.
pub(crate) fn tick<P>(g: &mut Avoid, e: &mut Entity<P>, level: &impl Level) {
    forget_prey(g, e, level);
    let close = g
        .from
        .and_then(|id| living(level, id))
        .is_some_and(|t| t.pos.distance_sqr(e.pos) < CLOSE);
    let speed = if close { g.sprint } else { g.walk };
    if e.m().x.fly_mode != 0 {
        e.m().x.fly_speed = speed;
    } else {
        e.m().nav.set_speed(speed);
    }
}
