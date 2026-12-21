// Slimes and magma cubes that hop around.

use super::Species;
use super::control::rotlerp;
use super::goals::{cube_wanders, line_of_sight, live_target, reduced, within_reach};
use super::sulfur::item_in_tag;
use super::tempt::Lure;
use crate::entity::{Effect, Entity, GameOp, Level};
use crate::math::{Vec3, mth};
use crate::mob_hooks::{self, CubeMove};

/// Where a cube mob is heading and when it hops next.
#[derive(Debug, Clone, Default)]
pub(crate) struct CubeSteer {
    want_yaw: f32,
    aggressive: bool,
    pub(super) wanted: Option<f64>,
    jump_delay: i32,
    grounded: bool,
}

/// What a cube mob decides to do.
#[derive(Debug, Clone)]
pub(crate) enum CubeGoal {
    /// Swims up in liquids.
    Float,
    /// Turns to its target until it grows tired.
    Attack { tired: i32 },
    /// Turns to a random direction now and then.
    Turn { next: i32, chosen: Option<f32> },
    /// Hops along.
    Hop,
    /// A sulfur cube follows a player with a block it can swallow.
    Lure(Lure),
    /// A sulfur cube goes for an item it can swallow.
    Search(Option<Vec3>),
}

impl CubeGoal {
    pub fn every_tick(&self) -> bool {
        matches!(self, Self::Float | Self::Attack { .. })
    }

    pub fn name(&self) -> &'static str {
        match self {
            Self::Float => "cube_mob_float",
            Self::Attack { .. } => "cube_mob_attack",
            Self::Turn { .. } => "cube_mob_random_direction",
            Self::Hop => "cube_mob_keep_on_jumping",
            Self::Lure(_) => "sulfur_cube_tempt",
            Self::Search(_) => "sulfur_cube_search_for_items",
        }
    }

    pub fn debug_name(&self) -> &'static str {
        match self {
            Self::Float => "SlimeFloatGoal",
            Self::Attack { .. } => "SlimeAttackGoal",
            Self::Turn { .. } => "SlimeRandomDirectionGoal",
            Self::Hop => "SlimeKeepOnJumpingGoal",
            Self::Lure(_) => "SulfurCubeTemptGoal",
            Self::Search(_) => "SulfurCubeSearchForItemsGoal",
        }
    }
}

fn in_liquid<P>(e: &Entity<P>) -> bool {
    e.in_water || e.in_lava
}

fn hunts<P>(e: &mut Entity<P>, level: &impl Level) -> bool {
    let Some(t) = live_target(e, level) else {
        return false;
    };
    cube_wanders(e) && mob_hooks::cube_move(e, CubeMove::Target(t.id)).is_some()
}

pub(crate) fn can_use<P>(g: &mut CubeGoal, e: &mut Entity<P>, level: &impl Level) -> bool {
    match g {
        CubeGoal::Float => {
            in_liquid(e) && cube_wanders(e) && mob_hooks::cube_move(e, CubeMove::Swim).is_some()
        }
        CubeGoal::Attack { .. } => hunts(e, level),
        CubeGoal::Turn { .. } => {
            e.m().x.target.is_none()
                && (e.on_ground || in_liquid(e) || e.has_mob_effect("levitation"))
        }
        CubeGoal::Hop => {
            e.vehicle.is_none()
                && cube_wanders(e)
                && mob_hooks::cube_move(e, CubeMove::Wander).is_some()
        }
        CubeGoal::Lure(lure) => {
            let food = e.sulfur_food();
            lure.pulls(e, level, &|item| item_in_tag(food, item))
        }
        CubeGoal::Search(item) => {
            *item = e.sulfur_prey(level);
            item.is_some()
        }
    }
}

pub(crate) fn can_continue<P>(g: &mut CubeGoal, e: &mut Entity<P>, level: &impl Level) -> bool {
    if let CubeGoal::Attack { tired } = g {
        *tired -= 1;
        return *tired > 0 && hunts(e, level);
    }
    can_use(g, e, level)
}

pub(crate) fn start(g: &mut CubeGoal) {
    if let CubeGoal::Attack { tired } = g {
        *tired = reduced(300);
    }
}

pub(crate) fn stop<P>(g: &mut CubeGoal, e: &mut Entity<P>) {
    if let CubeGoal::Lure(lure) = g {
        lure.lose();
        e.cube().wanted = Some(0.0);
    }
}

pub(crate) fn tick<P>(g: &mut CubeGoal, e: &mut Entity<P>, level: &impl Level) {
    match g {
        CubeGoal::Float => {
            if e.rng.next_float() < 0.8 {
                e.m().jump_requested = true;
            }
            e.cube().wanted = Some(1.2);
        }
        CubeGoal::Attack { .. } => {
            if let Some(t) = live_target(e, level) {
                e.cube_face(t.pos);
            }
            let aggressive = e.cube_hurts();
            e.cube_head_on(aggressive);
        }
        CubeGoal::Turn { next, chosen } => {
            *next -= 1;
            if *next <= 0 {
                *next = reduced(40 + e.rng.next_int(60));
                let yaw = e.rng.next_int(360) as f32;
                let turned = mob_hooks::cube_move(e, CubeMove::Turn(yaw));
                let Some(yaw) = turned.filter(|_| cube_wanders(e)) else {
                    return;
                };
                *chosen = Some(yaw);
            }
            let Some(yaw) = *chosen else {
                return;
            };
            let c = e.cube();
            c.want_yaw = yaw;
            c.aggressive = false;
        }
        CubeGoal::Hop => e.cube().wanted = Some(1.0),
        CubeGoal::Lure(lure) => {
            let Some(p) = lure.player(level) else {
                return;
            };
            if e.pos.distance_sqr(p.pos) < 1.0 {
                e.cube().wanted = Some(0.0);
            } else {
                e.cube_face(p.pos);
                e.cube_head_on(true);
            }
        }
        CubeGoal::Search(item) => {
            if let Some(at) = *item {
                e.cube_face(at);
                e.cube_head_on(true);
            }
        }
    }
}

impl<P> Entity<P> {
    pub(super) fn cube(&mut self) -> &mut CubeSteer {
        let yaw = self.yaw;
        self.m().x.cube.get_or_insert_with(|| {
            Box::new(CubeSteer {
                want_yaw: yaw,
                ..CubeSteer::default()
            })
        })
    }

    // Turns toward a place.
    fn cube_face(&mut self, at: Vec3) {
        let d = at - self.pos;
        let yaw = (d.z.atan2(d.x) * 57.2957763671875) as f32 - 90.0;
        self.yaw = mth::rotate_if_necessary(self.yaw, yaw, 10.0);
    }

    // Keeps going where it faces.
    fn cube_head_on(&mut self, aggressive: bool) {
        let yaw = self.yaw;
        let c = self.cube();
        c.want_yaw = yaw;
        c.aggressive = aggressive;
    }

    /// True for slimes and magma cubes.
    pub(crate) fn hops(&self) -> bool {
        self.mob()
            .is_some_and(|m| m.species == Species::Cube && m.x.name != "sulfur_cube")
    }

    // The smallest slime does no harm.
    fn cube_hurts(&self) -> bool {
        self.mob().is_some_and(|m| {
            (m.x.size > 1 || m.x.name == "magma_cube") && !m.x.no_ai && !m.is_dead_or_dying()
        })
    }

    pub(super) fn cube_size(&self) -> i32 {
        self.mob().map_or(1, |m| m.x.size)
    }

    // Bigger cubes are louder and the smallest have their own sounds.
    fn cube_sound(&mut self, what: &str, pitch: f32, fx: &mut Vec<Effect>) {
        let size = self.cube_size();
        let name = match (self.kind.name, what) {
            ("minecraft:magma_cube", "jump") => "minecraft:entity.magma_cube.jump",
            ("minecraft:sulfur_cube", "jump") if size <= 1 => {
                "minecraft:entity.sulfur_cube.small.jump"
            }
            ("minecraft:sulfur_cube", "jump") => "minecraft:entity.sulfur_cube.jump",
            ("minecraft:magma_cube", _) if size <= 1 => "minecraft:entity.magma_cube.squish_small",
            ("minecraft:magma_cube", _) => "minecraft:entity.magma_cube.squish",
            (_, "jump") if size <= 1 => "minecraft:entity.slime.jump_small",
            (_, "jump") => "minecraft:entity.slime.jump",
            _ if size <= 1 => "minecraft:entity.slime.squish_small",
            _ => "minecraft:entity.slime.squish",
        };
        self.play_sound(name, 0.4 * size as f32, pitch, fx);
    }

    fn cube_wobble(&mut self) -> f32 {
        (self.rng.next_float() - self.rng.next_float()) * 0.2 + 1.0
    }

    /// Steering of a cube mob. It only pushes off when it hops.
    pub(crate) fn cube_steer(&mut self, fx: &mut Vec<Effect>) {
        let want = self.cube().want_yaw;
        self.yaw = rotlerp(self.yaw, want, 90.0);
        self.head_yaw = self.yaw;
        self.body_yaw = self.yaw;
        let Some(speed) = self.cube().wanted.take() else {
            self.m().zza = 0.0;
            return;
        };
        let speed = (speed * self.m().movement_speed()) as f32;
        let m = self.m();
        m.speed = speed;
        m.zza = speed;
        if !self.on_ground {
            return;
        }
        let delay = self.cube().jump_delay;
        self.cube().jump_delay = delay - 1;
        if delay > 0 {
            let m = self.m();
            m.xxa = 0.0;
            m.zza = 0.0;
            m.speed = 0.0;
            return;
        }
        let mut next = self.rng.next_int(20) + 10;
        if self.kind.name == "minecraft:magma_cube" {
            next *= 4;
        }
        if self.cube().aggressive {
            next /= 3;
        }
        self.cube().jump_delay = next;
        self.m().jump_requested = true;
        let tiny = self.cube_size() <= 1;
        let pitch = self.cube_wobble() * if tiny { 1.4 } else { 0.8 };
        self.cube_sound("jump", pitch, fx);
    }

    /// The landing sound and the harm a cube mob does to whom it touches.
    pub(crate) fn cube_touch(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let on_ground = self.on_ground;
        if !std::mem::replace(&mut self.cube().grounded, on_ground) && on_ground {
            let pitch = self.cube_wobble() / 0.8;
            self.cube_sound("squish", pitch, fx);
        }
        if !self.cube_hurts() {
            return;
        }
        let mine = self.bbox();
        let mut near = Vec::new();
        level.entities_near(&mine.inflate(1.0, 0.5, 1.0), &mut near);
        let id = self.id;
        for n in near.iter().filter(|n| n.id != id && n.alive) {
            let golem = crate::entity::kind_name(n.kind) == "minecraft:iron_golem";
            let reach = if n.is_player {
                n.bbox().inflate(1.0, 0.5, 1.0)
            } else if golem {
                n.bbox()
            } else {
                continue;
            };
            let Some(t) = level.player(n.id).or_else(|| level.living(n.id)) else {
                continue;
            };
            if !t.attackable
                || !level.teams_allow(id, n.id)
                || !reach.intersects(&mine)
                || !within_reach(self, level, &t)
                || !line_of_sight(self, level, &t)
            {
                continue;
            }
            let extra = if self.kind.name == "minecraft:magma_cube" {
                2.0
            } else {
                0.0
            };
            fx.push(Effect::Game(GameOp::Melee {
                attacker: self.id,
                target: n.id,
                damage: self.m().x.attack + extra,
            }));
        }
    }
}
