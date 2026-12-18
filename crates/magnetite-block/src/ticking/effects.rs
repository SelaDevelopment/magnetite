// What blocks do to entities that touch them, step on them or land on them.

use crate::level::{EntityRef, Level, Pos};
use crate::plugin::{Who, entity_change_block};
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
        /// The block that hurts.
        pos: Pos,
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
    /// Puts out the fire on the entity.
    PutOut {
        /// Entity.
        id: i32,
    },
    /// Slows the next move by factors.
    Stick {
        /// Entity.
        id: i32,
        /// Multipliers per axis.
        mult: [f64; 3],
        /// True for a web.
        web: bool,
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
    /// On fire.
    pub burning: bool,
    /// Allowed to change the block.
    pub may_change: bool,
    /// Stepping carefully.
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
                    "water_cauldron" | "powder_snow_cauldron" | "lava_cauldron" => TOUCH,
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

/// Whether a box reaches what fills a block.
pub fn reaches(s: u32, pos: Pos, low: [f64; 3], high: [f64; 3]) -> bool {
    let top = match name(s) {
        "minecraft:lava_cauldron" => 15.0,
        "minecraft:water_cauldron" | "minecraft:powder_snow_cauldron" => {
            6.0 + 3.0 * f64::from(state::int(s, "level"))
        }
        _ => return true,
    };
    let content = [[2.0, 14.0], [4.0, top], [2.0, 14.0]];
    (0..3).all(|i| {
        let [from, to] = content[i].map(|v| f64::from(pos[i]) + v / 16.0);
        low[i] < to && high[i] > from
    })
}

// Slows an entity down unless nothing of the kind holds it.
fn stick(t: &Touch, block: &str, mult: [f64; 3]) -> Option<Action> {
    let free = match t.entity.kind.as_str() {
        "minecraft:wither" => true,
        "minecraft:spider" | "minecraft:cave_spider" => block == "cobweb",
        "minecraft:frostbite" => block == "powder_snow",
        _ => false,
    };
    (!free).then_some(Action::Stick {
        id: t.entity.id,
        mult,
        web: block == "cobweb",
    })
}

/// An entity overlaps a block.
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
            pos,
        }),
        "sweet_berry_bush" if state::int(s, "age") > 0 && t.entity.kind != "minecraft:fox" => {
            out.extend(stick(t, "sweet_berry_bush", [0.8, 0.75, 0.8]));
            if t.entity.living && t.moved {
                out.push(Action::Hurt {
                    id,
                    damage: "sweet_berry_bush",
                    amount: 1.0,
                    pos,
                });
            }
        }
        "cobweb" => out.extend(stick(t, "cobweb", [0.25, 0.05, 0.25])),
        "powder_snow" => {
            // Only the feet of a living entity sink in.
            let feet = t.entity.pos.map(|v| v.floor() as i32);
            if !t.entity.living || name(level.block(feet)) == "minecraft:powder_snow" {
                out.extend(stick(t, "powder_snow", [0.9, 1.5, 0.9]));
            }
            if t.burning {
                let by = Who {
                    id,
                    kind: &t.entity.kind,
                    pos: t.entity.pos,
                };
                if t.may_change && !entity_change_block(by, pos, 0) {
                    crate::destroy_block(level, pos, false, 512);
                }
                out.push(Action::PutOut { id });
            }
        }
        "water_cauldron" | "powder_snow_cauldron" if t.burning && t.may_change => {
            let wet = crate::blocks::quench(level, s, pos, id);
            out.extend(wet.then_some(Action::PutOut { id }));
        }
        "fire" | "soul_fire" => {
            let soul = n.ends_with("soul_fire");
            out.push(Action::Ignite {
                id,
                ticks: 160,
                pos,
            });
            out.push(Action::Hurt {
                id,
                damage: "in_fire",
                amount: if soul { 2.0 } else { 1.0 },
                pos,
            });
        }
        "campfire" | "soul_campfire" if t.entity.living && state::flag(s, "lit") => {
            out.push(Action::Hurt {
                id,
                damage: "campfire",
                amount: if n.starts_with("soul") { 2.0 } else { 1.0 },
                pos,
            });
        }
        "lava" | "lava_cauldron" => {
            out.push(Action::Ignite {
                id,
                ticks: 300,
                pos,
            });
            out.push(Action::Hurt {
                id,
                damage: "lava",
                amount: 4.0,
                pos,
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

/// An entity stands on a block.
pub fn step_on(s: u32, pos: Pos, t: &Touch, out: &mut Vec<Action>) {
    if state::is(s, "magma_block") && t.entity.living && !t.entity.spectator && !t.careful {
        out.push(Action::Hurt {
            id: t.entity.id,
            damage: "hot_floor",
            amount: 1.0,
            pos,
        });
    }
}

/// An entity landed on farmland after a fall. True when trampled.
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
            burning: false,
            may_change: true,
            careful: false,
        };
        let mut out = Vec::new();
        touch(&mut l, s, [0, 1, 0], &t, &mut out);
        out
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
            burning: false,
            may_change: true,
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
    fn burning_entities_use_up_water_and_powder_snow() {
        let at = [0, 1, 0];
        let wet = crate::state::default_of("minecraft:water_cauldron");
        let cold = crate::state::default_of("minecraft:powder_snow_cauldron");
        let level = |s, n| state::with_int(s, "level", n);
        let empty = crate::state::default_of("minecraft:cauldron");
        let snow = crate::state::default_of("minecraft:powder_snow");
        let cases = [
            (level(wet, 3), true, level(wet, 2), true),
            (level(wet, 1), true, empty, true),
            (level(cold, 2), true, level(wet, 1), true),
            (level(wet, 3), false, level(wet, 3), false),
            (snow, true, 0, true),
            (snow, false, snow, true),
        ];
        for (before, may_change, after, out) in cases {
            for burning in [true, false] {
                let mut l = TestLevel::new();
                l.put_state(at, before);
                let e = mob();
                let t = Touch {
                    entity: &e,
                    vel: [0.0; 3],
                    moved: false,
                    burning,
                    may_change,
                    careful: false,
                };
                let mut acts = Vec::new();
                touch(&mut l, before, at, &t, &mut acts);
                let want = if burning { after } else { before };
                assert_eq!(l.block(at), want, "{}", name(before));
                let put_out = acts.contains(&Action::PutOut { id: 5 });
                assert_eq!(put_out, burning && out);
            }
        }
    }

    #[test]
    fn only_what_is_in_a_cauldron_touches_its_content() {
        let wet = crate::state::default_of("minecraft:water_cauldron");
        let one = state::with_int(wet, "level", 1);
        let full = state::with_int(wet, "level", 3);
        let lava = crate::state::default_of("minecraft:lava_cauldron");
        let held = |s, y: f64| reaches(s, [0, 0, 0], [0.3, y, 0.3], [0.7, y + 1.0, 0.7]);
        assert!(held(one, 0.3) && !held(one, 0.6));
        assert!(held(full, 0.9) && !held(full, 0.95));
        assert!(held(lava, 0.9) && !held(lava, 0.94));
        assert!(held(crate::state::default_of("minecraft:cactus"), 0.99));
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
            burning: false,
            may_change: true,
            careful: false,
        };
        let mut out = Vec::new();
        step_on(s, [0, 0, 0], &t, &mut out);
        assert_eq!(out.len(), 1);
        t.careful = true;
        step_on(s, [0, 0, 0], &t, &mut out);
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
        assert_eq!(fired[0].0, ids::PHYSICAL);
        assert_eq!(fired[1].0, ids::ENTITY_CHANGE_BLOCK);
        let mut r = fake::read(&fired[1].1);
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
