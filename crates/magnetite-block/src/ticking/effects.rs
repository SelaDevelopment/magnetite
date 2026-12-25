// What blocks do to entities that touch them, step on them or land on them.

use crate::level::{EntityRef, Level, Pos};
use crate::state::{self, name};
use magnetite_data::blocks::STATE_COUNT;
use magnetite_entity::entity_events::{Who, cause, change_block, change_block_as};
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
    /// A bubble column lifts the entity or drags it down.
    Bubbles {
        /// Entity.
        id: i32,
        /// A block of the column.
        pos: Pos,
        /// It drags down.
        down: bool,
        /// Air sits on top of it.
        open: bool,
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
    /// Gives a status effect.
    Give {
        /// Entity.
        id: i32,
        /// Effect without namespace.
        effect: &'static str,
        /// Ticks the effect lasts.
        ticks: i32,
        /// Why the effect comes.
        why: &'static str,
    },
    /// Slides down the side of a honey block.
    Slide {
        /// Entity.
        id: i32,
        /// The honey block.
        pos: Pos,
    },
    /// Walks on a slime block.
    Slime {
        /// Entity.
        id: i32,
    },
    /// Stands in powder snow.
    Chill {
        /// Entity.
        id: i32,
    },
    /// Throws up a snowflake.
    Flake {
        /// Entity.
        id: i32,
        /// Height of the snow.
        y: f64,
    },
}

/// An entity touching a block with what the block needs to know.
#[derive(Debug, Clone)]
pub struct Touch<'a> {
    pub entity: &'a EntityRef,
    /// Moved horizontally since the last check.
    pub moved: bool,
    /// On fire.
    pub burning: bool,
    /// Allowed to change the block.
    pub may_change: bool,
    /// Moves by a player.
    pub player: bool,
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
                    "wheat" | "carrots" | "potatoes" | "beetroots" => TOUCH,
                    "torchflower_crop" | "pitcher_crop" | "lily_pad" | "frogspawn" => TOUCH,
                    "open_eyeblossom" | "closed_eyeblossom" | "wither_rose" => TOUCH,
                    "honey_block" => TOUCH,
                    "magma_block" | "slime_block" => STEP,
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

/// True when plugins hear of entities in the state.
pub fn is_told(state: u32) -> bool {
    !state::is(state, "lava")
}

/// True when standing on the state does something.
pub fn is_step_block(state: u32) -> bool {
    table().get(state as usize).is_some_and(|f| f & STEP != 0)
}

/// True when landing on the state does something.
pub fn is_land_block(state: u32) -> bool {
    table().get(state as usize).is_some_and(|f| f & LAND != 0)
}

/// The two corners of what an entity has to touch in a block. None when that is the whole block.
pub fn content(s: u32) -> Option<[[f64; 3]; 2]> {
    let (side, low, high) = match name(s) {
        "minecraft:lava_cauldron" => (2.0, 4.0, 15.0),
        "minecraft:water_cauldron" | "minecraft:powder_snow_cauldron" => {
            (2.0, 4.0, 6.0 + 3.0 * f64::from(state::int(s, "level")))
        }
        "minecraft:end_portal" => (0.0, 6.0, 12.0),
        "minecraft:tripwire" if state::flag(s, "attached") => (0.0, 1.0, 2.5),
        "minecraft:tripwire" => (0.0, 0.0, 8.0),
        _ => return None,
    };
    Some([[side, low, side], [16.0 - side, high, 16.0 - side]].map(|c| c.map(|v| v / 16.0)))
}

fn who(e: &EntityRef) -> Who<'_> {
    Who {
        id: e.id,
        kind: &e.kind,
        pos: e.pos,
    }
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
        "cactus" => out.push(Action::Hurt {
            id,
            damage: "cactus",
            amount: 1.0,
            pos,
        }),
        "sweet_berry_bush"
            if t.entity.living
                && !matches!(t.entity.kind.as_str(), "minecraft:fox" | "minecraft:bee") =>
        {
            out.extend(stick(t, "sweet_berry_bush", [0.8, 0.75, 0.8]));
            if t.moved && state::int(s, "age") > 0 {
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
                if t.moved && level.next_int(2) == 0 {
                    let y = f64::from(pos[1] + 1);
                    out.push(Action::Flake { id, y });
                }
            }
            if t.burning {
                let asks = t.may_change || !t.player;
                if asks && !change_block_as(who(t.entity), pos, 0, !t.may_change) {
                    crate::destroy_block(level, pos, false, 512);
                }
                out.push(Action::PutOut { id });
            }
            out.push(Action::Chill { id });
        }
        "wheat" | "carrots" | "potatoes" | "beetroots" | "torchflower_crop" | "pitcher_crop"
            if t.entity.kind == "minecraft:ravager" =>
        {
            let kept = change_block_as(who(t.entity), pos, 0, !t.may_change);
            if !kept {
                crate::update::destroy_block_by(level, pos, true, Some(id), 512);
            }
        }
        "lily_pad"
            if ["_boat", "_raft"]
                .iter()
                .any(|k| t.entity.kind.ends_with(k)) =>
        {
            let kept = change_block(who(t.entity), pos, 0);
            if !kept {
                crate::update::destroy_block_by(level, pos, true, Some(id), 512);
            }
        }
        "frogspawn" if t.entity.kind == "minecraft:falling_block" => {
            crate::destroy_block(level, pos, false, 512);
        }
        "open_eyeblossom" if t.entity.kind == "minecraft:bee" => out.push(Action::Give {
            id,
            effect: "poison",
            ticks: 25,
            why: cause::UNKNOWN,
        }),
        "wither_rose" if t.entity.living => out.push(Action::Give {
            id,
            effect: "wither",
            ticks: 40,
            why: cause::WITHER_ROSE,
        }),
        "honey_block" => out.push(Action::Slide { id, pos }),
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
            out.push(Action::Bubbles {
                id,
                pos,
                down: state::flag(s, "drag"),
                open: is_clear_above(level, pos),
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
    if t.careful {
        return;
    }
    let id = t.entity.id;
    if state::is(s, "magma_block") && t.entity.living && !t.entity.spectator {
        out.push(Action::Hurt {
            id,
            damage: "hot_floor",
            amount: 1.0,
            pos,
        });
    }
    if state::is(s, "slime_block") {
        out.push(Action::Slime { id });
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
            on_ground: true,
        }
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
