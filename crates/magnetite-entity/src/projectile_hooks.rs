// Plugin events of projectiles and potions.

use crate::entity::Entity;
use crate::fresh::Fresh;
use crate::math::Vec3;
use crate::physics::BlockView;
use crate::plugin_hooks::{self as hooks, ids};
use magnetite_protocol::types::ItemStack;

/// Sub kind of the splash event for a splash potion.
const SPLASH: i32 = 0;
/// Sub kind of the splash event for a lingering potion.
const LINGERING: i32 = 1;
/// Sub kind of the splash event for an area effect cloud.
const CLOUD: i32 = 2;

/// An entity an event names.
#[derive(Debug, Clone, Copy)]
pub struct Named<'a> {
    /// Network id.
    pub id: i32,
    /// Entity type name.
    pub kind: &'a str,
    /// Feet position.
    pub pos: Vec3,
}

impl Named<'static> {
    /// The facts of an entity.
    pub fn of<P>(e: &Entity<P>) -> Self {
        Self {
            id: if e.id > 0 { e.id } else { -1 },
            kind: e.kind.name,
            pos: e.pos,
        }
    }
}

impl Named<'_> {
    fn write(self, p: &mut hooks::Payload) {
        p.entity(self.id, self.kind, self.pos.to_array());
    }
}

/// True for the entity types Bukkit counts as projectiles.
pub fn is_projectile(name: &str) -> bool {
    matches!(
        name,
        "minecraft:arrow"
            | "minecraft:spectral_arrow"
            | "minecraft:trident"
            | "minecraft:snowball"
            | "minecraft:ice_ball"
            | "minecraft:egg"
            | "minecraft:ender_pearl"
            | "minecraft:experience_bottle"
            | "minecraft:splash_potion"
            | "minecraft:lingering_potion"
            | "minecraft:fireball"
            | "minecraft:small_fireball"
            | "minecraft:dragon_fireball"
            | "minecraft:wither_skull"
            | "minecraft:wind_charge"
            | "minecraft:breeze_wind_charge"
            | "minecraft:shulker_bullet"
            | "minecraft:llama_spit"
            | "minecraft:firework_rocket"
            | "minecraft:fishing_bobber"
    )
}

/// True when a plugin listens to the shoot bow event here.
pub fn shoot_bow_listening() -> bool {
    hooks::listening(ids::SHOOT_BOW)
}

/// A shot from a bow or crossbow.
#[derive(Debug, Clone, Copy)]
pub struct Shot<'a> {
    pub shooter: Named<'a>,
    pub bow: &'a ItemStack,
    pub ammo: &'a ItemStack,
    /// 1 for the off hand.
    pub hand: u8,
    pub force: f32,
    /// The shot uses up its ammo.
    pub consume: bool,
}

/// A shot plugins let go on.
pub struct Loosed {
    /// None when a plugin put another projectile in its place.
    pub projectile: Option<Fresh>,
    pub consume: bool,
}

/// Asks plugins about a shot while they can change its projectile. None when cancelled.
pub fn shoot_bow(shot: &Shot<'_>, projectile: Fresh) -> Option<Loosed> {
    let (mut left, asked) = crate::fresh::show_all(None, vec![projectile], |names| {
        let mut a = hooks::fire(ids::SHOOT_BOW, |p| {
            shot.shooter.write(p);
            p.item(shot.bow).item(shot.ammo);
            names[0].write(p);
            p.int(i32::from(shot.hand))
                .double(f64::from(shot.force))
                .int(i32::from(shot.consume));
        })?;
        let consume = a.int().map_or(shot.consume, |c| c != 0);
        Some((a.cancelled(), consume, a.int().is_none_or(|f| f != 0)))
    });
    let (cancelled, consume, flies) = asked.flatten().unwrap_or((false, shot.consume, true));
    if cancelled {
        return None;
    }
    let projectile = if flies { Some(left.pop()?) } else { None };
    Some(Loosed {
        projectile,
        consume,
    })
}

/// True when a plugin listens to the launch event here.
pub fn launch_listening() -> bool {
    hooks::listening(ids::PROJECTILE_LAUNCH)
}

/// A projectile about to be added to the world. True when a listener cancelled it.
pub fn launch(projectile: Named<'_>, shooter: Option<i32>) -> bool {
    hooks::cancelled(ids::PROJECTILE_LAUNCH, |p| {
        projectile.write(p);
        p.int(shooter.unwrap_or(-1));
    })
}

/// Bukkit face index of a hit face normal.
pub fn face_id(normal: Vec3) -> i32 {
    if normal.y < -0.5 {
        0
    } else if normal.y > 0.5 {
        1
    } else if normal.z < -0.5 {
        2
    } else if normal.z > 0.5 {
        3
    } else if normal.x < -0.5 {
        4
    } else {
        5
    }
}

/// The way a face with a network id points.
pub(crate) fn face_normal(face: i32) -> Vec3 {
    match face {
        0 => Vec3::new(0.0, -1.0, 0.0),
        1 => Vec3::new(0.0, 1.0, 0.0),
        2 => Vec3::new(0.0, 0.0, -1.0),
        3 => Vec3::new(0.0, 0.0, 1.0),
        4 => Vec3::new(-1.0, 0.0, 0.0),
        _ => Vec3::new(1.0, 0.0, 0.0),
    }
}

/// The block and face a move enters first.
pub fn block_hit(view: &impl BlockView, from: Vec3, to: Vec3) -> Option<([i32; 3], i32)> {
    crate::missile::clip_face(view, from, to, &crate::physics::Shaper::NONE)
        .map(|(_, normal, cell)| (cell, face_id(normal)))
}

fn write_hit(p: &mut hooks::Payload, victim: Option<i32>, block: Option<([i32; 3], i32)>) {
    p.int(victim.unwrap_or(-1));
    match block {
        Some((cell, face)) => p.int(1).pos(cell).int(face),
        None => p.int(0),
    };
}

/// True when a plugin listens to the projectile hit event here.
pub fn hit_listening() -> bool {
    hooks::listening(ids::PROJECTILE_HIT)
}

/// A projectile hit an entity or a block. True when cancelled.
pub fn hit<P>(
    e: &Entity<P>,
    victim: Option<i32>,
    block: impl FnOnce() -> Option<([i32; 3], i32)>,
) -> bool {
    hooks::cancelled(ids::PROJECTILE_HIT, |p| {
        Named::of(e).write(p);
        let block = if victim.is_some() { None } else { block() };
        write_hit(p, victim, block);
        p.int(e.thing().and_then(|t| t.owner).unwrap_or(-1));
    })
}

/// True when a plugin listens to splash.
pub fn splash_listening() -> bool {
    hooks::listening(ids::POTION_SPLASH)
}

/// A splash potion broke with the entities it reaches. None when cancelled.
pub fn splash(
    potion: Named<'_>,
    item: &ItemStack,
    victim: Option<i32>,
    block: Option<([i32; 3], i32)>,
    affected: &[(Named<'_>, f64)],
) -> Option<Vec<(i32, f64)>> {
    let keep = || affected.iter().map(|(n, d)| (n.id, *d)).collect();
    let Some(mut a) = hooks::fire(ids::POTION_SPLASH, |p| {
        p.int(SPLASH);
        potion.write(p);
        p.item(item);
        write_hit(p, victim, block);
        p.int(affected.len() as i32);
        for (n, d) in affected {
            n.write(p);
            p.double(*d);
        }
    }) else {
        return Some(keep());
    };
    if a.cancelled() {
        return None;
    }
    let Some(n) = a.int() else {
        return Some(keep());
    };
    let mut out = Vec::new();
    for _ in 0..n.clamp(0, 1 << 16) {
        let (Some(id), Some(d)) = (a.int(), a.double()) else {
            break;
        };
        out.push((id, d));
    }
    Some(out)
}

/// Entities a water bottle reaches.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WaterSplash {
    /// Entities water harms.
    pub hurt: Vec<i32>,
    /// Axolotls that get air.
    pub wet: Vec<i32>,
    /// Entities on fire.
    pub put_out: Vec<i32>,
}

/// True when a plugin listens to water bottles.
pub fn water_listening() -> bool {
    hooks::listening(ids::WATER_SPLASH)
}

/// A water bottle broke. None when cancelled.
pub fn water_splash(
    potion: Named<'_>,
    item: &ItemStack,
    (victim, block): (Option<i32>, Option<([i32; 3], i32)>),
    reached: &WaterSplash,
    name: &dyn Fn(i32) -> Option<Named<'static>>,
) -> Option<WaterSplash> {
    let Some(mut a) = hooks::fire(ids::WATER_SPLASH, |p| {
        potion.write(p);
        p.item(item);
        write_hit(p, victim, block);
        for list in [&reached.hurt, &reached.wet, &reached.put_out] {
            let names: Vec<_> = list.iter().filter_map(|&id| name(id)).collect();
            p.int(names.len() as i32);
            for n in names {
                n.write(p);
            }
        }
    }) else {
        return Some(reached.clone());
    };
    if a.cancelled() {
        return None;
    }
    let mut read = |old: &Vec<i32>| match a.int() {
        Some(n) => (0..n.clamp(0, 1 << 16)).map_while(|_| a.int()).collect(),
        None => old.clone(),
    };
    Some(WaterSplash {
        hurt: read(&reached.hurt),
        wet: read(&reached.wet),
        put_out: read(&reached.put_out),
    })
}

/// A lingering potion broke and is about to leave its cloud. Returns whether a cloud without effects may stay. None when cancelled.
pub fn lingering(
    potion: Named<'_>,
    item: &ItemStack,
    victim: Option<i32>,
    block: Option<([i32; 3], i32)>,
    cloud: Named<'_>,
) -> Option<bool> {
    let Some(mut a) = hooks::fire(ids::POTION_SPLASH, |p| {
        p.int(LINGERING);
        potion.write(p);
        p.item(item);
        write_hit(p, victim, block);
        cloud.write(p);
    }) else {
        return Some(false);
    };
    (!a.cancelled()).then(|| a.int().is_some_and(|e| e != 0))
}

/// An area effect cloud about to apply its effects. None when cancelled.
pub fn cloud_apply(cloud: Named<'_>, affected: &[Named<'_>]) -> Option<Vec<i32>> {
    let keep = || affected.iter().map(|n| n.id).collect();
    let Some(mut a) = hooks::fire(ids::POTION_SPLASH, |p| {
        p.int(CLOUD);
        cloud.write(p);
        p.int(affected.len() as i32);
        for n in affected {
            n.write(p);
        }
    }) else {
        return Some(keep());
    };
    if a.cancelled() {
        return None;
    }
    let Some(n) = a.int() else {
        return Some(keep());
    };
    Some(
        (0..n.clamp(0, 1 << 16))
            .map_while(|_| a.int())
            .collect::<Vec<_>>(),
    )
}

/// True when a plugin listens to mob pickups and drops here.
pub fn mob_item_listening() -> bool {
    hooks::listening(ids::MOB_ITEM)
}

/// True when a plugin listens to items joining a world here.
pub fn item_spawn_listening() -> bool {
    hooks::listening(ids::ITEM_SPAWN)
}

/// An item entity about to be added to the world. None when cancelled.
pub fn item_spawn(item: Named<'_>, stack: &ItemStack) -> Option<Option<ItemStack>> {
    let Some(mut a) = hooks::fire(ids::ITEM_SPAWN, |p| {
        item.write(p);
        p.item(stack);
    }) else {
        return Some(None);
    };
    if a.cancelled() {
        return None;
    }
    Some(a.item().filter(|s| s != stack))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin_hooks::{CANCELLED, fake};

    fn named(id: i32) -> Named<'static> {
        Named {
            id,
            kind: "minecraft:zombie",
            pos: Vec3::new(1.0, 2.0, 3.0),
        }
    }

    #[test]
    fn faces_follow_the_bukkit_order() {
        assert_eq!(face_id(Vec3::new(0.0, -1.0, 0.0)), 0);
        assert_eq!(face_id(Vec3::new(0.0, 1.0, 0.0)), 1);
        assert_eq!(face_id(Vec3::new(0.0, 0.0, -1.0)), 2);
        assert_eq!(face_id(Vec3::new(0.0, 0.0, 1.0)), 3);
        assert_eq!(face_id(Vec3::new(-1.0, 0.0, 0.0)), 4);
        assert_eq!(face_id(Vec3::new(1.0, 0.0, 0.0)), 5);
    }

    #[test]
    fn a_splash_keeps_the_trimmed_list_with_new_intensities() {
        fake::listen();
        fake::answer_with(ids::POTION_SPLASH, 0, |p| {
            p.int(1).int(7).double(0.25);
        });
        let item = ItemStack::empty();
        let kept = splash(
            named(5),
            &item,
            None,
            Some(([1, 2, 3], 1)),
            &[(named(7), 0.9), (named(8), 0.5)],
        );
        assert_eq!(kept, Some(vec![(7, 0.25)]));
        let fired = fake::fired();
        let mut r = fake::read(&fired[0].1);
        assert_eq!(r.int(), Some(SPLASH));
        assert_eq!(r.int(), Some(5));
        assert_eq!(r.str().as_deref(), Some("minecraft:zombie"));
        fake::answer(ids::POTION_SPLASH, vec![CANCELLED]);
        assert_eq!(splash(named(5), &item, None, None, &[]), None);
        fake::answer(ids::POTION_SPLASH, vec![CANCELLED]);
        assert_eq!(cloud_apply(named(5), &[named(7)]), None);
        fake::answer_with(ids::POTION_SPLASH, 0, |p| {
            p.int(1).int(9);
        });
        assert_eq!(cloud_apply(named(5), &[named(7), named(9)]), Some(vec![9]));
        fake::clear_answers();
        fake::fired();
    }

    #[test]
    fn shoot_bow_answers_cancel_and_the_consume_flag() {
        fake::listen();
        let bow = ItemStack::empty();
        let shot = Shot {
            shooter: named(1),
            bow: &bow,
            ammo: &bow,
            hand: 0,
            force: 1.0,
            consume: true,
        };
        let shoot = || {
            let bolt = crate::new_firework(
                9,
                ItemStack::empty(),
                Vec3::ZERO,
                None,
                true,
                None,
                None,
                crate::entity_rng(),
            );
            shoot_bow(&shot, bolt).map(|l| (l.projectile.map(|e| e.id), l.consume))
        };
        assert_eq!(shoot(), Some((Some(9), true)));
        for (flies, left) in [(1, Some(9)), (0, None)] {
            fake::answer_with(ids::SHOOT_BOW, 0, move |p| {
                p.int(0).int(flies);
            });
            assert_eq!(shoot(), Some((left, false)));
        }
        fake::answer(ids::SHOOT_BOW, vec![CANCELLED]);
        assert!(shoot().is_none());
        fake::answer(ids::PROJECTILE_LAUNCH, vec![CANCELLED]);
        assert!(launch(named(3), Some(1)));
        let fired = fake::fired();
        let (kind, payload) = fired.last().unwrap();
        assert_eq!(*kind, ids::PROJECTILE_LAUNCH);
        let mut r = fake::read(payload);
        assert_eq!(r.int(), Some(3));
        fake::clear_answers();
    }
}
