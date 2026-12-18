// Plugin events about what mobs and thrown things do.

use crate::entity::Entity;
use crate::fresh::{self, Fresh};
use crate::math::Vec3;
use crate::plugin_hooks::{self as hooks, Payload, ids};
use crate::projectile_hooks::Named;
use magnetite_protocol::types::ItemStack;

fn put<P>(p: &mut Payload, e: &Entity<P>) {
    p.entity(e.id, e.kind.name, e.pos.to_array());
}

fn named(p: &mut Payload, n: Named<'_>) {
    p.entity(n.id, n.kind, n.pos.to_array());
}

/// A mob is about to jump. True when cancelled.
pub(crate) fn jump<P>(e: &Entity<P>) -> bool {
    hooks::cancelled(ids::ENTITY_JUMP, |p| put(p, e))
}

/// A mob looks for a path to a place or an entity. True when cancelled.
pub(crate) fn pathfind<P>(e: &Entity<P>, to: Vec3, target: Option<i32>) -> bool {
    hooks::cancelled(ids::PATHFIND, |p| {
        // A rider looks for a way for the mount it leads.
        match e.led_frame() {
            Some(f) => {
                p.entity(f.id, f.kind.name, f.pos.to_array());
            }
            None => put(p, e),
        }
        p.vec(to.to_array()).int(target.unwrap_or(-1));
    })
}

/// What a slime or another cube decides to do.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum CubeMove {
    /// It jumps around.
    Wander,
    /// It swims up.
    Swim,
    /// It turns to a new direction.
    Turn(f32),
    /// It goes for a target.
    Target(i32),
}

/// A cube decides where to go. Returns the direction it turns to and none when cancelled.
pub(crate) fn cube_move<P>(e: &Entity<P>, what: CubeMove) -> Option<f32> {
    let (kind, yaw, target) = match what {
        CubeMove::Wander => (0, 0.0, -1),
        CubeMove::Swim => (1, 0.0, -1),
        CubeMove::Turn(yaw) => (2, yaw, -1),
        CubeMove::Target(id) => (3, 0.0, id),
    };
    let Some(mut a) = hooks::fire(ids::CUBE_MOVE, |p| {
        put(p, e);
        p.int(kind).double(f64::from(yaw)).int(target);
    }) else {
        return Some(yaw);
    };
    (!a.cancelled()).then(|| a.double().map_or(yaw, |v| v as f32))
}

/// What a turtle does on its beach.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TurtleAct {
    GoHome,
    Dig,
    Lay,
}

/// A turtle goes home, digs or lays eggs. Returns the number of eggs and none when cancelled.
pub(crate) fn turtle<P>(e: &Entity<P>, act: TurtleAct, at: [i32; 3], eggs: i32) -> Option<i32> {
    let Some(mut a) = hooks::fire(ids::TURTLE, |p| {
        put(p, e);
        p.int(act as i32).pos(at).int(eggs);
    }) else {
        return Some(eggs);
    };
    (!a.cancelled()).then(|| a.int().unwrap_or(eggs).clamp(1, 4))
}

/// What a witch does with a potion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WitchAct {
    Drink,
    Ready,
    Throw(i32),
}

/// A witch readies, drinks or throws a potion. Returns an empty stack when cancelled.
pub(crate) fn witch<P>(e: &Entity<P>, act: WitchAct, potion: ItemStack) -> ItemStack {
    let (kind, target) = match act {
        WitchAct::Drink => (0, -1),
        WitchAct::Ready => (1, -1),
        WitchAct::Throw(id) => (2, id),
    };
    let Some(mut a) = hooks::fire(ids::WITCH_POTION, |p| {
        put(p, e);
        p.int(kind).int(target).item(&potion);
    }) else {
        return potion;
    };
    if a.cancelled() {
        return ItemStack::empty();
    }
    a.item().unwrap_or(potion)
}

/// The dragon is about to change its phase. Returns the new phase id and none when cancelled.
pub(crate) fn dragon_phase<P>(e: &Entity<P>, old: i32, new: i32) -> Option<i32> {
    phase_change(|p| put(p, e), old, new)
}

/// True when some plugin listens to the phases of dragons.
pub fn dragon_phase_listening() -> bool {
    hooks::listening(ids::DRAGON_PHASE)
}

/// The first phase of a new dragon. A cancel changes nothing.
pub(crate) fn first_phase(e: Named<'_>, new: i32) -> i32 {
    phase_change(|p| named(p, e), -1, new).unwrap_or(new)
}

/// A dragon that is not in a world yet changes its phase.
pub(crate) fn new_phase(e: Named<'_>, old: i32, new: i32) -> Option<i32> {
    phase_change(|p| named(p, e), old, new)
}

fn phase_change(who: impl FnOnce(&mut Payload), old: i32, new: i32) -> Option<i32> {
    let Some(mut a) = hooks::fire(ids::DRAGON_PHASE, |p| {
        who(p);
        p.int(old).int(new);
    }) else {
        return Some(new);
    };
    (!a.cancelled()).then(|| a.int().unwrap_or(new))
}

/// The dragon shoots a fireball or breathes a cloud. None when cancelled.
pub(crate) fn dragon_breath<P>(e: &Entity<P>, new: Fresh) -> Option<Fresh> {
    if !hooks::listening(ids::DRAGON_BREATH) {
        return Some(new);
    }
    let (new, denied) = fresh::show(None, new, |what| {
        hooks::cancelled(ids::DRAGON_BREATH, |p| {
            put(p, e);
            named(p, what);
        })
    })?;
    (!denied).then_some(new)
}

/// A dragon fireball leaves its cloud. None when cancelled.
pub(crate) fn dragon_fireball<P>(e: &Entity<P>, cloud: Fresh, targets: &[i32]) -> Option<Fresh> {
    if !hooks::listening(ids::DRAGON_FIREBALL) {
        return Some(cloud);
    }
    let (cloud, denied) = fresh::show(None, cloud, |what| {
        hooks::cancelled(ids::DRAGON_FIREBALL, |p| {
            put(p, e);
            named(p, what);
            p.int(targets.len() as i32);
            for &id in targets {
                p.int(id);
            }
        })
    })?;
    (!denied).then_some(cloud)
}

/// Id and position of a lightning bolt.
pub type Bolt = (i32, [f64; 3]);

const LIGHTNING: &str = "minecraft:lightning_bolt";

/// Lightning is about to charge a creeper. True when cancelled.
pub(crate) fn creeper_power<P>(e: &Entity<P>, bolt: Bolt) -> bool {
    hooks::cancelled(ids::CREEPER_POWER, |p| {
        put(p, e);
        p.entity(bolt.0, LIGHTNING, bolt.1);
    })
}

/// A creeper is about to be lit. Returns whether it burns and none when cancelled.
pub(crate) fn creeper_ignite<P>(e: &Entity<P>) -> Option<bool> {
    let Some(mut a) = hooks::fire(ids::CREEPER_IGNITE, |p| put(p, e)) else {
        return Some(true);
    };
    (!a.cancelled()).then(|| a.int().is_none_or(|v| v != 0))
}

/// A fuse is about to burn. Returns its ticks and none when cancelled.
pub fn ignite<P>(e: &Entity<P>, fuse: i32) -> Option<i32> {
    let Some(mut a) = hooks::fire(ids::ENTITY_IGNITE, |p| {
        put(p, e);
        p.int(fuse);
    }) else {
        return Some(fuse);
    };
    (!a.cancelled()).then(|| a.int().unwrap_or(fuse).max(0))
}

/// Why an enderman teleports away.
pub(crate) mod escape {
    pub const RUNAWAY: &str = "RUNAWAY";
    pub const INDIRECT: &str = "INDIRECT";
    pub const CRITICAL_HIT: &str = "CRITICAL_HIT";
    pub const STARE: &str = "STARE";
}

/// An enderman is about to teleport away. True when cancelled.
pub(crate) fn enderman_escape<P>(e: &Entity<P>, why: &str) -> bool {
    hooks::cancelled(ids::ENDERMAN_ESCAPE, |p| {
        put(p, e);
        p.str(why);
    })
}

/// Whether an enderman takes offence at a player.
pub(crate) fn enderman_attack<P>(e: &Entity<P>, player: i32, stared: bool) -> bool {
    let asked = hooks::fire(ids::ENDERMAN_ATTACK, |p| {
        put(p, e);
        p.int(player).int(i32::from(stared));
    });
    match asked {
        Some(a) if !a.is_empty() => !a.cancelled(),
        _ => stared,
    }
}

/// A bee is about to enter a hive. True when cancelled.
pub(crate) fn enter_block<P>(e: &Entity<P>, at: [i32; 3]) -> bool {
    hooks::cancelled(ids::ENTER_BLOCK, |p| {
        put(p, e);
        p.pos(at);
    })
}

/// An animal falls in love. Returns the ticks it lasts and none when cancelled.
pub fn love_mode<P>(e: &Entity<P>, player: Option<i32>, ticks: i32) -> Option<i32> {
    let Some(mut a) = hooks::fire(ids::LOVE_MODE, |p| {
        put(p, e);
        p.int(player.unwrap_or(-1)).int(ticks);
    }) else {
        return Some(ticks);
    };
    (!a.cancelled()).then(|| a.int().unwrap_or(ticks))
}

/// A spell is about to be cast. True when cancelled.
pub(crate) fn spell<P>(e: &Entity<P>, spell: u8) -> bool {
    hooks::cancelled(ids::SPELL_CAST, |p| {
        put(p, e);
        p.int(i32::from(spell));
    })
}

/// A bottle of experience breaks. Returns the experience and whether the splash shows.
pub(crate) fn exp_bottle<P>(
    e: &Entity<P>,
    victim: Option<i32>,
    block: Option<([i32; 3], i32)>,
    amount: i32,
) -> (i32, bool) {
    let Some(mut a) = hooks::fire(ids::EXP_BOTTLE, |p| {
        put(p, e);
        p.int(victim.unwrap_or(-1));
        match block {
            Some((cell, face)) => p.int(1).pos(cell).int(face),
            None => p.int(0),
        };
        p.int(amount);
    }) else {
        return (amount, true);
    };
    let left = a.int().unwrap_or(amount).max(0);
    (left, a.int().is_none_or(|v| v != 0))
}

/// A firework rocket is about to explode. True when cancelled.
pub(crate) fn firework<P>(e: &Entity<P>) -> bool {
    hooks::cancelled(ids::FIREWORK_EXPLODE, |p| put(p, e))
}

/// Lightning is about to turn an entity into another one. None when cancelled.
pub fn zap<P>(e: &Entity<P>, bolt: Bolt, new: Fresh) -> Option<Fresh> {
    if !hooks::listening(ids::ZAP) {
        return Some(new);
    }
    let (new, denied) = fresh::show(None, new, |into| {
        hooks::cancelled(ids::ZAP, |p| {
            put(p, e);
            p.entity(bolt.0, LIGHTNING, bolt.1);
            named(p, into);
        })
    })?;
    (!denied).then_some(new)
}

/// A zombified piglin gets angry. Returns the ticks it stays so and none when cancelled.
pub(crate) fn piglin_anger<P>(e: &Entity<P>, target: Option<i32>, ticks: i32) -> Option<i32> {
    let Some(mut a) = hooks::fire(ids::PIGLIN_ANGER, |p| {
        put(p, e);
        p.int(target.unwrap_or(-1)).int(ticks);
    }) else {
        return Some(ticks);
    };
    (!a.cancelled()).then(|| a.int().unwrap_or(ticks))
}

/// A sheep is about to grow its wool back. True when cancelled.
pub(crate) fn regrow_wool<P>(e: &Entity<P>) -> bool {
    hooks::cancelled(ids::WOOL_REGROW, |p| put(p, e))
}

/// A villager takes or loses a job. Returns the profession and none when cancelled.
pub(crate) fn career<P>(e: &Entity<P>, profession: &str, employed: bool) -> Option<String> {
    let Some(mut a) = hooks::fire(ids::CAREER, |p| {
        put(p, e);
        p.str(profession).int(i32::from(employed));
    }) else {
        return Some(profession.to_owned());
    };
    (!a.cancelled()).then(|| a.str().unwrap_or_else(|| profession.to_owned()))
}

/// What comes out of a thrown egg.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Hatch {
    /// The egg hatches.
    pub hatching: bool,
    /// How many come out.
    pub count: i32,
    /// Entity type name.
    pub kind: String,
}

/// A thrown egg breaks. The player is the one who threw it.
pub(crate) fn egg_hatch<P>(e: &Entity<P>, player: Option<i32>, h: Hatch) -> Hatch {
    let Some(mut a) = hooks::fire(ids::EGG_HATCH, |p| {
        put(p, e);
        p.int(player.unwrap_or(-1))
            .int(i32::from(h.hatching))
            .int(h.count)
            .str(&h.kind);
    }) else {
        return h;
    };
    let (Some(hatching), Some(count), Some(kind)) = (a.int(), a.int(), a.str()) else {
        return h;
    };
    Hatch {
        hatching: hatching != 0,
        count: count.clamp(0, 127),
        kind,
    }
}

/// An experience orb is about to take in another one. True when cancelled.
pub fn orb_merge<P>(e: &Entity<P>, other: &Entity<P>) -> bool {
    hooks::cancelled(ids::ORB_MERGE, |p| {
        put(p, e);
        put(p, other);
    })
}

/// A skeleton horse trap is about to spring. True when cancelled.
pub(crate) fn horse_trap<P>(e: &Entity<P>, players: &[i32]) -> bool {
    hooks::cancelled(ids::HORSE_TRAP, |p| {
        put(p, e);
        p.int(players.len() as i32);
        for &id in players {
            p.int(id);
        }
    })
}

/// A ridden horse starts a jump. True when cancelled.
pub(crate) fn horse_jump<P>(e: &Entity<P>, power: f32) -> bool {
    hooks::cancelled(ids::HORSE_JUMP, |p| {
        put(p, e);
        p.double(f64::from(power));
    })
}

/// A bat wakes or falls asleep. True when cancelled.
pub(crate) fn bat_sleep<P>(e: &Entity<P>, awake: bool) -> bool {
    hooks::cancelled(ids::BAT_SLEEP, |p| {
        put(p, e);
        p.int(i32::from(awake));
    })
}

/// A puffer fish blows up or shrinks to a state. True when cancelled.
pub(crate) fn puff<P>(e: &Entity<P>, state: i32) -> bool {
    hooks::cancelled(ids::PUFF, |p| {
        put(p, e);
        p.int(state);
    })
}

/// A strider starts or stops shivering. True when cancelled.
pub(crate) fn strider_cold<P>(e: &Entity<P>, cold: bool) -> bool {
    hooks::cancelled(ids::STRIDER_COLD, |p| {
        put(p, e);
        p.int(i32::from(cold));
    })
}

/// A shulker makes another one. None when cancelled.
pub(crate) fn shulker_duplicate<P>(e: &Entity<P>, new: Fresh) -> Option<Fresh> {
    if !hooks::listening(ids::SHULKER_DUPLICATE) {
        return Some(new);
    }
    let (new, denied) = fresh::show(None, new, |what| {
        hooks::cancelled(ids::SHULKER_DUPLICATE, |p| {
            put(p, e);
            named(p, what);
        })
    })?;
    (!denied).then_some(new)
}
