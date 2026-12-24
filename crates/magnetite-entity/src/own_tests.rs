use super::*;
use crate::mob::new_mob;
use crate::plugin_hooks::fake;
use crate::{Gone, Rng};
use std::convert::Infallible;

const NOTHING: u8 = 0;

fn mob(kind: &str, answers: i32) -> Entity<Infallible> {
    fake::listen();
    let kind = magnetite_data::entities::by_name(kind).expect("kind");
    let at = Vec3::new(0.5, 64.0, 0.5);
    let mut e = new_mob(7, kind, at, Rng::new(3)).expect("mob");
    e.plugin_state_mut().own.answers = answers;
    e
}

fn asked(what: i32) -> usize {
    let mut seen = 0;
    for (kind, payload) in fake::fired() {
        if kind == ids::OWN_ENTITY {
            let mut r = fake::read(&payload);
            assert_eq!(r.int(), Some(7));
            seen += usize::from(r.int() == Some(what));
        }
    }
    seen
}

fn health(e: &Entity<Infallible>) -> f32 {
    e.mob().expect("mob").health
}

#[test]
fn only_what_the_class_answers_is_asked() {
    let mut e = mob("minecraft:cow", method::DIE);
    let src = DamageSource::plain("minecraft:generic");
    assert!(e.hurt(&src, 1.0, 1, &mut Vec::new()));
    assert_eq!(asked(method::HURT), 0);
    let mut plain = mob("minecraft:cow", 0);
    plain.kill(1, &mut Vec::new());
    assert!(!plain.is_alive());
    assert_eq!(asked(method::DIE) + asked(method::KILL), 0);
}

#[test]
fn a_class_that_takes_a_hit_itself_keeps_the_health() {
    let src = DamageSource::plain("minecraft:generic");
    for (flags, hit) in [(DONE, false), (DONE | YES, true)] {
        let mut e = mob("minecraft:cow", method::HURT);
        fake::answer(ids::OWN_ENTITY, vec![flags]);
        let full = health(&e);
        assert_eq!(e.hurt(&src, 4.0, 1, &mut Vec::new()), hit);
        assert_eq!(health(&e), full);
        assert_eq!(asked(method::HURT), 1);
        fake::clear_answers();
    }
    let mut e = mob("minecraft:cow", method::HURT);
    fake::answer(ids::OWN_ENTITY, vec![NOTHING]);
    assert!(e.hurt(&src, 4.0, 1, &mut Vec::new()));
    assert_eq!(
        health(&e),
        6.0,
        "a class that does not answer changes nothing"
    );
    fake::clear_answers();
}

#[test]
fn the_parent_class_hurts_while_the_question_runs() {
    let mut e = mob("minecraft:cow", method::HURT);
    assert_eq!(e.as_parent(method::HURT, 2.0, None), None, "nobody asks");
    let mut fx = Vec::new();
    let src = DamageSource::plain("minecraft:generic");
    let asked = Asked {
        src,
        tick: 1,
        loud: true,
        ran: false,
        fx: Vec::new(),
    };
    e.plugin_state_mut().own.asked = Some(Box::new(asked));
    assert_eq!(e.as_parent(method::HURT, 3.0, None), Some(true));
    assert_eq!(health(&e), 7.0);
    assert_eq!(
        e.as_parent(method::HURT, 3.0, None),
        Some(false),
        "still immune"
    );
    let left = e.plugin_state_mut().own.asked.take().expect("the question");
    fx.extend(left.fx);
    assert!(!fx.is_empty());
}

#[test]
fn a_death_the_class_takes_over_drops_nothing() {
    let src = DamageSource::plain("minecraft:generic");
    let mut e = mob("minecraft:cow", method::DIE);
    fake::answer(ids::OWN_ENTITY, vec![DONE]);
    let mut fx = Vec::new();
    e.die_at_once(&src, &mut fx);
    assert_eq!(asked(method::DIE), 1);
    assert!(!e.is_alive());
    assert!(
        !fx.iter()
            .any(|f| matches!(f, Effect::Killed(_) | Effect::Spawn(_)))
    );
    fake::clear_answers();
}

#[test]
fn a_kill_the_class_ignores_does_not_happen() {
    let mut e = mob("minecraft:cow", method::KILL);
    fake::answer(ids::OWN_ENTITY, vec![DONE]);
    e.kill(1, &mut Vec::new());
    assert!(e.is_alive());
    fake::clear_answers();
}

#[test]
fn the_class_hears_why_its_entity_goes() {
    for (why, died) in [
        (Gone::Death, Some(1)),
        (Gone::Discard, Some(0)),
        (Gone::Unload, None),
    ] {
        let mut e = mob("minecraft:cow", method::REMOVE);
        e.removed = true;
        crate::entity_hooks::gone(&mut e, why);
        assert!(e.removed);
        let told = fake::fired()
            .into_iter()
            .find(|(k, _)| *k == ids::OWN_ENTITY)
            .and_then(|(_, p)| {
                let mut r = fake::read(&p);
                (r.int(), r.int()).1.and(r.int())
            });
        assert_eq!(told, died);
    }
}

#[test]
fn the_class_changes_a_push_and_a_touch_and_a_ride() {
    let mut e = mob("minecraft:cow", method::PUSH | method::TOUCH | method::RIDE);
    let push = Some(Vec3::new(0.1, 0.0, 0.0));
    assert_eq!(e.own_push(3, push), push, "no answer keeps the push");
    assert!(e.own_touch(3) && e.own_ride(method::RIDE, 3, false));
    fake::answer_with(ids::OWN_ENTITY, DONE, |p| {
        p.vec([0.0; 3]);
    });
    assert_eq!(e.own_push(3, push), None);
    assert!(!e.own_touch(3) && !e.own_ride(method::RIDE, 3, false));
    assert!(e.own_ride(method::CARRY, 3, false), "this one is not asked");
    fake::clear_answers();
}

#[test]
fn the_class_picks_the_sounds() {
    let mut e = mob("minecraft:cow", method::VOICE);
    fake::answer_with(ids::OWN_ENTITY, DONE | YES, |p| {
        p.str("test:moo").double(0.25).double(f64::NAN);
    });
    let v = e.own_voice(0, None).expect("a voice");
    assert_eq!(v.sound.as_deref(), Some("test:moo"));
    assert_eq!((v.volume, v.pitch), (Some(0.25), None));
    fake::clear_answers();
    fake::answer_with(ids::OWN_ENTITY, DONE, |p| {
        p.str("").double(f64::NAN).double(f64::NAN);
    });
    let v = e.own_voice(0, None).expect("a voice");
    assert!(v.usual && v.sound.is_none());
    fake::clear_answers();
}

#[test]
fn a_class_strikes_its_own_way_or_leaves_it() {
    let mut e = mob("minecraft:zombie", method::ATTACK);
    fake::answer(ids::OWN_ENTITY, vec![NOTHING]);
    assert!(!e.own_attack(9));
    fake::clear_answers();
    fake::answer(ids::OWN_ENTITY, vec![DONE]);
    assert!(e.own_attack(9));
    assert_eq!(asked(method::ATTACK), 2);
    assert!(!mob("minecraft:zombie", 0).own_attack(9));
}

// Ticks a mob that goes after a player for a while. Counts what it made.
fn hunts(kind: &str, held: &str, answers: i32) -> usize {
    let mut e = mob(kind, answers);
    e.on_ground = true;
    if let Some(item) = magnetite_data::registries::ITEM.id(held) {
        let stack = magnetite_protocol::types::ItemStack::new(item as i32, 1);
        e.set_equipment(crate::mob::equip::MAINHAND, stack);
    }
    let range = Range::default();
    let mut fx = Vec::new();
    for tick in 1..400 {
        range.now.set(tick);
        e.mob_mut().expect("mob").x.target = Some(9);
        e.tick_mob(&range, &mut fx);
    }
    fx.iter().filter(|f| matches!(f, Effect::Spawn(_))).count()
}

#[derive(Default)]
struct Range {
    blocks: crate::physics::tests::TestWorld,
    now: std::cell::Cell<u64>,
}

impl crate::BlockView for Range {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.blocks.block(x, y - 64, z)
    }
}

impl crate::Level for Range {
    fn tick(&self) -> u64 {
        self.now.get()
    }

    fn nearest_player(&self, _: Vec3, _: f64) -> Option<crate::NearPlayer> {
        self.player(9)
    }

    fn player(&self, id: i32) -> Option<crate::NearPlayer> {
        (id == 9).then(|| crate::NearPlayer {
            id,
            pos: Vec3::new(6.5, 64.0, 0.5),
            eye_height: 1.62,
            attackable: true,
        })
    }

    fn living(&self, id: i32) -> Option<crate::NearPlayer> {
        self.player(id)
    }
}

const SHOOTERS: [(&str, &str); 11] = [
    ("minecraft:skeleton", "bow"),
    ("minecraft:stray", "bow"),
    ("minecraft:illusioner", "bow"),
    ("minecraft:pillager", "crossbow"),
    ("minecraft:piglin", "crossbow"),
    ("minecraft:drowned", "trident"),
    ("minecraft:frostbite", "ice_ball"),
    ("minecraft:snow_golem", ""),
    ("minecraft:witch", ""),
    ("minecraft:llama", ""),
    ("minecraft:wither", ""),
];

#[test]
fn every_shot_of_a_goal_asks_the_class() {
    for (kind, held) in SHOOTERS {
        fake::answer(ids::OWN_ENTITY, vec![DONE]);
        fake::fired();
        let made = hunts(kind, held, method::SHOOT);
        // The side heads of a wither shoot on their own.
        assert!(
            made == 0 || kind == "minecraft:wither",
            "{kind} made {made}"
        );
        let shots: Vec<(i32, f64)> = fake::fired()
            .into_iter()
            .filter(|(id, _)| *id == ids::OWN_ENTITY)
            .filter_map(|(_, p)| {
                let mut r = fake::read(&p);
                assert_eq!((r.int(), r.int()), (Some(7), Some(method::SHOOT)));
                Some((r.int()?, r.double()?))
            })
            .collect();
        assert!(!shots.is_empty(), "{kind} never asked");
        assert!(
            shots
                .iter()
                .all(|&(at, power)| at == 9 && (0.099..=1.0).contains(&power)),
            "{kind} asked for {shots:?}"
        );
        fake::clear_answers();
    }
}

#[test]
fn a_class_that_leaves_the_shot_shoots_as_usual() {
    for (kind, held) in SHOOTERS {
        fake::answer(ids::OWN_ENTITY, vec![NOTHING]);
        assert!(hunts(kind, held, method::SHOOT) > 0, "{kind} left it");
        assert!(asked(method::SHOOT) > 0, "{kind} never asked");
        assert!(
            hunts(kind, held, method::ATTACK) > 0,
            "{kind} without a class"
        );
        assert_eq!(asked(method::SHOOT), 0, "{kind} answers other things");
        fake::clear_answers();
    }
}
