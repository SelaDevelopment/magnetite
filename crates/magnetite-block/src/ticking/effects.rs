// What blocks do to entities that touch them, step on them or land on them.

use crate::level::{EntityRef, Level, Pos};
use crate::state::{self, name};
use magnetite_data::blocks::STATE_COUNT;
use std::sync::OnceLock;

/// Something the game should do to an entity after a block reacted.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// Damage by a damage type name.
    Hurt {
        /// Victim.
        id: i32,
        /// Damage type without namespace.
        damage: &'static str,
        /// Damage before armor.
        amount: f32,
    },
    /// Adds velocity.
    Push {
        /// Entity.
        id: i32,
        /// Added velocity.
        vel: [f64; 3],
    },
    /// Sets the entity on fire.
    Ignite {
        /// Entity.
        id: i32,
        /// Ticks of fire.
        ticks: i32,
        /// The burning block.
        pos: Pos,
    },
    /// Slows the next move by factors, like cobwebs.
    Stick {
        /// Entity.
        id: i32,
        /// Multipliers per axis.
        mult: [f64; 3],
    },
}

/// An entity touching a block with what the block needs to know.
#[derive(Debug, Clone)]
pub struct Touch<'a> {
    pub entity: &'a EntityRef,
    /// Velocity.
    pub vel: [f64; 3],
    /// Moved horizontally since the last check.
    pub moved: bool,
    /// Already burning.
    pub on_fire: bool,
    /// Stepping carefully, like a sneaking player.
    pub careful: bool,
}

const TOUCH: u8 = 1;
const STEP: u8 = 2;
const LAND: u8 = 4;

fn table() -> &'static [u8] {
    static T: OnceLock<Vec<u8>> = OnceLock::new();
    T.get_or_init(|| {
        (0..STATE_COUNT)
            .map(|s| {
                let n = name(s);
                match n.strip_prefix("minecraft:").unwrap_or(n) {
                    "cactus" | "fire" | "soul_fire" | "lava" | "cobweb" | "powder_snow"
                    | "bubble_column" => TOUCH,
                    "sweet_berry_bush" | "campfire" | "soul_campfire" => TOUCH,
                    "magma_block" => STEP,
                    "farmland" => LAND,
                    _ => 0,
                }
            })
            .collect()
    })
}

/// True when entities overlapping the state are of interest.
pub fn is_touch_block(state: u32) -> bool {
    table().get(state as usize).is_some_and(|f| f & TOUCH != 0)
}

/// True when standing on the state does something.
pub fn is_step_block(state: u32) -> bool {
    table().get(state as usize).is_some_and(|f| f & STEP != 0)
}

/// True when landing on the state does something.
pub fn is_land_block(state: u32) -> bool {
    table().get(state as usize).is_some_and(|f| f & LAND != 0)
}

/// An entity overlaps a block, like entityInside.
pub fn touch(level: &mut dyn Level, s: u32, pos: Pos, t: &Touch, out: &mut Vec<Action>) {
    let id = t.entity.id;
    if t.entity.spectator {
        return;
    }
    let n = name(s);
    match n.strip_prefix("minecraft:").unwrap_or(n) {
        "cactus" if t.entity.living => out.push(Action::Hurt {
            id,
            damage: "cactus",
            amount: 1.0,
        }),
        "sweet_berry_bush" if state::int(s, "age") > 0 && t.entity.kind != "minecraft:fox" => {
            out.push(Action::Stick {
                id,
                mult: [0.8, 0.75, 0.8],
            });
            if t.entity.living && t.moved {
                out.push(Action::Hurt {
                    id,
                    damage: "sweet_berry_bush",
                    amount: 1.0,
                });
            }
        }
        "cobweb" => out.push(Action::Stick {
            id,
            mult: [0.25, 0.05, 0.25],
        }),
        // Frostbites wade through powder snow, like Frostbite makeStuckInBlock.
        "powder_snow" if t.entity.kind != "minecraft:frostbite" => out.push(Action::Stick {
            id,
            mult: [0.9, 1.5, 0.9],
        }),
        "fire" | "soul_fire" => {
            let soul = n.ends_with("soul_fire");
            if !t.on_fire {
                out.push(Action::Ignite {
                    id,
                    ticks: 160,
                    pos,
                });
            }
            out.push(Action::Hurt {
                id,
                damage: "in_fire",
                amount: if soul { 2.0 } else { 1.0 },
            });
        }
        "campfire" | "soul_campfire" if t.entity.living && state::flag(s, "lit") => {
            out.push(Action::Hurt {
                id,
                damage: "in_fire",
                amount: if n.starts_with("soul") { 2.0 } else { 1.0 },
            });
        }
        "lava" => {
            out.push(Action::Ignite {
                id,
                ticks: 300,
                pos,
            });
            out.push(Action::Hurt {
                id,
                damage: "lava",
                amount: 4.0,
            });
        }
        "bubble_column" => {
            let drag = state::flag(s, "drag");
            let above = is_clear_above(level, pos);
            let vy = t.vel[1];
            let target = match (above, drag) {
                (true, true) => (vy - 0.03).max(-0.9),
                (true, false) => (vy + 0.1).min(1.8),
                (false, true) => (vy - 0.03).max(-0.3),
                (false, false) => (vy + 0.06).min(0.7),
            };
            out.push(Action::Push {
                id,
                vel: [0.0, target - vy, 0.0],
            });
        }
        _ => {}
    }
}

// True when nothing solid or wet sits above the block.
fn is_clear_above(level: &dyn Level, pos: Pos) -> bool {
    let above = level.block([pos[0], pos[1] + 1, pos[2]]);
    magnetite_data::blocks::collision_boxes(above).is_empty()
        && magnetite_data::blocks::fluid(above) == magnetite_data::blocks::Fluid::None
}

/// An entity stands on a block, like stepOn.
pub fn step_on(s: u32, t: &Touch, out: &mut Vec<Action>) {
    if state::is(s, "magma_block") && t.entity.living && !t.entity.spectator && !t.careful {
        out.push(Action::Hurt {
            id: t.entity.id,
            damage: "hot_floor",
            amount: 1.0,
        });
    }
}

/// Factor applied to fall damage when landing on a block, like the fallOn variants.
pub fn fall_multiplier(state: u32, sneaking: bool) -> f32 {
    let n = name(state);
    let n = n.strip_prefix("minecraft:").unwrap_or(n);
    match n {
        "hay_block" | "honey_block" => 0.2,
        "slime_block" if !sneaking => 0.0,
        "pointed_dripstone" | "icicle"
            if state::prop(state, "vertical_direction") == Some("up")
                && state::prop(state, "thickness") == Some("tip") =>
        {
            2.0
        }
        _ if n.ends_with("_bed") => 0.5,
        _ => 1.0,
    }
}

/// Extra fall distance counted when landing on a block, a stalagmite tip adds two blocks.
pub fn fall_distance_bonus(state: u32) -> f64 {
    if fall_multiplier(state, false) == 2.0 {
        2.0
    } else {
        0.0
    }
}

/// Vertical bounce of a block, the factor the downward speed turns into, none when it does not bounce.
pub fn bounce_factor(state: u32, sneaking: bool, living: bool) -> Option<f64> {
    let n = name(state);
    let n = n.strip_prefix("minecraft:").unwrap_or(n);
    let d = if living { 1.0 } else { 0.8 };
    match n {
        "slime_block" if !sneaking => Some(d),
        _ if n.ends_with("_bed") && !sneaking => Some(0.66 * d),
        _ => None,
    }
}

/// An entity landed on farmland after a fall. True when trampled, and plugins may stop it.
pub fn landed(
    level: &mut dyn Level,
    s: u32,
    pos: Pos,
    fall_distance: f64,
    by: Option<&EntityRef>,
) -> bool {
    if state::is(s, "farmland") {
        let roll = level.next_float();
        return super::spread::fall_on_farmland(level, pos, fall_distance, roll, by);
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ticking::testlevel::TestLevel;

    fn mob() -> EntityRef {
        EntityRef {
            id: 5,
            kind: "minecraft:cow".into(),
            pos: [0.5, 1.0, 0.5],
            living: true,
            spectator: false,
            ignores_triggers: false,
        }
    }

    fn run(name: &str, moved: bool) -> Vec<Action> {
        let mut l = TestLevel::new();
        l.put([0, 1, 0], name);
        let s = l.block([0, 1, 0]);
        let e = mob();
        let t = Touch {
            entity: &e,
            vel: [0.0; 3],
            moved,
            on_fire: false,
            careful: false,
        };
        let mut out = Vec::new();
        touch(&mut l, s, [0, 1, 0], &t, &mut out);
        out
    }

    #[test]
    fn fall_variants() {
        let d = crate::state::default_of;
        assert_eq!(fall_multiplier(d("minecraft:hay_block"), false), 0.2);
        assert_eq!(fall_multiplier(d("minecraft:red_bed"), false), 0.5);
        assert_eq!(fall_multiplier(d("minecraft:slime_block"), false), 0.0);
        assert_eq!(fall_multiplier(d("minecraft:slime_block"), true), 1.0);
        assert_eq!(fall_multiplier(d("minecraft:stone"), false), 1.0);
        // An upward icicle tip hurts like a stalagmite, like IcicleBlock fallOn.
        let tip = |n: &str, dir: &str| {
            let s = crate::state::with(d(n), "vertical_direction", dir);
            crate::state::with(s, "thickness", "tip")
        };
        assert_eq!(fall_multiplier(tip("minecraft:icicle", "up"), false), 2.0);
        assert_eq!(fall_multiplier(tip("minecraft:icicle", "down"), false), 1.0);
        assert_eq!(
            fall_multiplier(tip("minecraft:sulfur_spike", "up"), false),
            1.0
        );
        assert_eq!(
            bounce_factor(d("minecraft:slime_block"), false, true),
            Some(1.0)
        );
    }

    #[test]
    fn cactus_hurts() {
        assert!(matches!(
            run("minecraft:cactus", false)[0],
            Action::Hurt {
                damage: "cactus",
                ..
            }
        ));
    }

    #[test]
    fn berry_bush_needs_movement() {
        let mut l = TestLevel::new();
        let bush = state::with_int(
            crate::state::default_of("minecraft:sweet_berry_bush"),
            "age",
            3,
        );
        l.put_state([0, 1, 0], bush);
        let e = mob();
        let mut out = Vec::new();
        let t = |moved| Touch {
            entity: &e,
            vel: [0.0; 3],
            moved,
            on_fire: false,
            careful: false,
        };
        touch(&mut l, bush, [0, 1, 0], &t(false), &mut out);
        assert_eq!(out.len(), 1);
        touch(&mut l, bush, [0, 1, 0], &t(true), &mut out);
        assert!(out.iter().any(|a| matches!(a, Action::Hurt { .. })));
    }

    #[test]
    fn lava_burns_and_fire_ignites() {
        assert_eq!(run("minecraft:lava", false).len(), 2);
        assert!(
            run("minecraft:fire", false)
                .iter()
                .any(|a| matches!(a, Action::Ignite { .. }))
        );
    }

    #[test]
    fn magma_hurts_from_below() {
        let mut l = TestLevel::new();
        l.put([0, 0, 0], "minecraft:magma_block");
        let s = l.block([0, 0, 0]);
        let e = mob();
        let mut t = Touch {
            entity: &e,
            vel: [0.0; 3],
            moved: false,
            on_fire: false,
            careful: false,
        };
        let mut out = Vec::new();
        step_on(s, &t, &mut out);
        assert_eq!(out.len(), 1);
        t.careful = true;
        step_on(s, &t, &mut out);
        assert_eq!(out.len(), 1, "sneaking is safe on magma");
    }

    #[test]
    fn falling_onto_farmland_tramples_it() {
        let mut l = TestLevel::new();
        l.put([0, 1, 0], "minecraft:farmland");
        let s = l.block([0, 1, 0]);
        let mut any = false;
        for _ in 0..50 {
            l.put([0, 1, 0], "minecraft:farmland");
            any |= landed(&mut l, s, [0, 1, 0], 3.0, None);
        }
        assert!(any);
    }

    #[test]
    fn plugins_may_keep_farmland_from_a_landing_mob() {
        use magnetite_entity::plugin_hooks::{CANCELLED, fake, ids};
        fake::listen();
        fake::answer(ids::ENTITY_CHANGE_BLOCK, vec![CANCELLED]);
        let mut l = TestLevel::new();
        let cow = mob();
        for _ in 0..50 {
            l.put([0, 1, 0], "minecraft:farmland");
            let s = l.block([0, 1, 0]);
            assert!(!landed(&mut l, s, [0, 1, 0], 3.0, Some(&cow)));
        }
        let fired = fake::fired();
        assert!(!fired.is_empty(), "a roll that tramples asks plugins");
        let mut r = fake::read(&fired[0].1);
        assert_eq!(r.int(), Some(5));
        assert_eq!(r.str().as_deref(), Some("minecraft:cow"));
        r.double();
        r.double();
        r.double();
        assert_eq!((r.int(), r.int(), r.int()), (Some(0), Some(1), Some(0)));
        assert_eq!(r.int(), Some(crate::dflt!("minecraft:dirt") as i32));
        fake::clear_answers();
    }
}
