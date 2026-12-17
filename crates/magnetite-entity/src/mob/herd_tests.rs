// Unit tests of caravans, schools and parrots that look for company.

use super::*;
use crate::entity::spawned;
use crate::mob::meadow_tests::{HOME, ME, Meadow, animal, herd_ops, live, near, sounds, until};

const FIRST: i32 = 20;
const NEXT: i32 = 21;
const PLAYER: i32 = 60;

fn links(ahead: Option<i32>, behind: Option<i32>) -> Links {
    Links {
        ahead,
        behind,
        size: 1,
    }
}

fn llamas() -> Meadow {
    Meadow::default().with(vec![
        near(FIRST, "llama", Vec3::new(6.5, 0.0, 0.5)),
        near(NEXT, "llama", Vec3::new(4.5, 0.0, 0.5)),
    ])
}

fn joins(fx: &[Effect]) -> Vec<(i32, i32)> {
    let join = |op: HerdOp| match op {
        HerdOp::Join { mob, leader } => Some((mob, leader)),
        _ => None,
    };
    herd_ops(fx).into_iter().filter_map(join).collect()
}

#[test]
fn a_llama_lines_up_behind_a_led_one() {
    let mut w = llamas();
    let mut e = animal("llama", HOME, 3);
    assert!(joins(&live(&mut e, &w, 60)).is_empty(), "nobody is led");
    w.links(FIRST, Links::default(), Some(PLAYER));
    let mut fx = Vec::new();
    until(&mut e, &w, 60, &mut fx, |_, fx| !joins(fx).is_empty());
    assert_eq!(joins(&fx)[0], (ME, FIRST));

    // The end of the caravan comes before the llama on the lead.
    w.links(FIRST, links(None, Some(NEXT)), Some(PLAYER));
    w.links(NEXT, links(Some(FIRST), None), None);
    let mut e = animal("llama", HOME, 3);
    let mut fx = Vec::new();
    until(&mut e, &w, 60, &mut fx, |_, fx| !joins(fx).is_empty());
    assert_eq!(joins(&fx)[0], (ME, NEXT));
}

#[test]
fn a_llama_walks_behind_the_one_ahead() {
    let mut w = llamas();
    w.crowd[1].pos = Vec3::new(9.5, 0.0, 0.5);
    w.links(FIRST, links(None, Some(ME)), Some(PLAYER));
    w.crowd[0].pos = Vec3::new(8.5, 0.0, 0.5);
    let mut e = animal("llama", HOME, 3);
    let mut goal = HerdGoal::caravan();
    e.set_links(links(Some(FIRST), None));
    w.links(ME, e.links(), None);
    let mut fx = Vec::new();
    for _ in 0..100 {
        assert!(goal.can_continue(&mut e, &w));
        goal.tick(&mut e, &w, &mut fx);
        nav::tick(&mut e, &w);
        crate::mob::control::walk_tick(&mut e, &w);
        let walk = Vec3::new(0.0, 0.0, f64::from(e.m().zza));
        e.travel(&w, walk, 0, &mut fx);
    }
    let gap = 8.5 - e.pos.x;
    assert!((1.0..3.5).contains(&gap), "{gap}");

    // The lead is gone and so is the caravan.
    w.links(FIRST, links(None, Some(ME)), None);
    assert!(!goal.can_continue(&mut e, &w));
    goal.stop(&mut e, &mut fx);
    assert_eq!(herd_ops(&fx), [HerdOp::Leave(ME)]);
}

#[test]
fn fish_gather_behind_a_leader() {
    let mut w = Meadow::sea();
    let deep = |x: f64| Vec3::new(x, 9.0, 0.5);
    w.crowd = (0..10)
        .map(|i| near(FIRST + i, "salmon", deep(1.5 + f64::from(i) * 0.5)))
        .collect();
    let e = animal("salmon", deep(0.5), 3);
    let mut fx = Vec::new();
    gather(&e, &w, &mut fx);
    // Five salmon make a school with their leader.
    let school = joins(&fx);
    assert!(school.len() <= most_in_school("minecraft:salmon") as usize);
    assert!(school.len() >= 3 && school.iter().all(|j| j.1 == ME));
}

#[test]
fn a_fish_follows_its_leader() {
    let mut w = Meadow::sea();
    w.crowd = vec![near(FIRST, "cod", Vec3::new(8.5, 9.0, 0.5))];
    let mut e = animal("cod", Vec3::new(0.5, 9.0, 0.5), 3);
    e.on_ground = false;
    e.set_links(links(Some(FIRST), None));
    let mut fx = Vec::new();
    let there = until(&mut e, &w, 400, &mut fx, |e, _| {
        e.pos.distance_sqr(Vec3::new(8.5, 9.0, 0.5)) < 4.0
    });
    assert!(there.is_some(), "{:?}", e.pos);
}

#[test]
fn a_fish_alone_swims_around() {
    let w = Meadow::sea();
    let mut e = animal("cod", Vec3::new(0.5, 9.0, 0.5), 3);
    e.on_ground = false;
    let start = e.pos;
    live(&mut e, &w, 600);
    assert!(e.pos.distance_sqr(start) > 1.0);
}

#[test]
fn a_fish_flees_from_a_player() {
    let mut w = Meadow::sea();
    w.crowd = vec![near(PLAYER, "player", Vec3::new(2.5, 9.0, 0.5))];
    let mut e = animal("cod", Vec3::new(0.5, 9.0, 0.5), 3);
    e.on_ground = false;
    live(&mut e, &w, 100);
    assert!(e.pos.distance_sqr(w.crowd[0].pos) > 16.0, "{:?}", e.pos);
}

#[test]
fn a_stranded_fish_flops() {
    let w = Meadow::default();
    let mut e = animal("cod", HOME, 3);
    let fx = live(&mut e, &w, 20);
    assert!(sounds(&fx, "minecraft:entity.cod.flop") > 0);
}

#[test]
fn a_leader_left_alone_leads_no_more() {
    let w = Meadow::sea();
    let mut e = animal("cod", Vec3::new(0.5, 9.0, 0.5), 3);
    e.set_links(Links {
        size: 4,
        ..Links::default()
    });
    let mut fx = Vec::new();
    assert!(until(&mut e, &w, 4000, &mut fx, |e, _| e.links().size == 1).is_some());
}

#[test]
fn a_parrot_follows_another_mob() {
    let w = Meadow::default().with(vec![near(FIRST, "pig", Vec3::new(6.5, 0.0, 0.5))]);
    let mut e = animal("parrot", HOME, 3);
    let mut goal = HerdGoal::follow_mob();
    assert!(goal.can_use(&mut e, &w));
    goal.start(&mut e, &w, &mut Vec::new());
    assert!(!e.m().nav.is_done());
    let alone = Meadow::default().with(vec![near(FIRST, "parrot", Vec3::new(6.5, 0.0, 0.5))]);
    assert!(
        !goal.can_use(&mut e, &alone),
        "parrots do not follow parrots"
    );
}

#[test]
fn a_tame_parrot_lands_on_its_owner() {
    let mut w = Meadow::default().with(vec![near(PLAYER, "player", HOME)]);
    let perch = HerdOp::Perch {
        parrot: ME,
        owner: PLAYER,
    };
    let tame = || {
        let mut e = animal("parrot", HOME, 3);
        e.m().x.owner = Some(PLAYER);
        e
    };
    let mut e = tame();
    assert!(
        herd_ops(&live(&mut e, &w, 200)).is_empty(),
        "no free shoulder"
    );
    w.hosts = vec![PLAYER];
    let mut fx = Vec::new();
    let mut e = tame();
    let landed = (1..=6000).find(|_| {
        // A player close by keeps it lively.
        e.m().no_action_time = 0;
        fx.extend(live(&mut e, &w, 1));
        herd_ops(&fx).contains(&perch)
    });
    assert!(landed.is_some_and(|t| t > 100), "{landed:?}");
    let mut sits = tame();
    sits.m().x.sitting = true;
    assert!(herd_ops(&live(&mut sits, &w, 200)).is_empty());
}

#[test]
fn links_survive_only_while_needed() {
    let kind = entities::by_name("cod").expect("a cod");
    let mut e: Entity<()> =
        spawned(crate::mob::new_mob(ME, kind, HOME, crate::math::Rng::new(1)).expect("a mob"));
    e.set_links(links(Some(3), None));
    assert_eq!(e.links().ahead, Some(3));
    e.set_links(Links::default());
    assert!(e.m().x.links.is_none());
}
