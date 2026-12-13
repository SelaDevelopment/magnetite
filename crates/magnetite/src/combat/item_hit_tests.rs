use crate::combat::tests::{health, mob, world};
use crate::game::test_server::TestServer;
use magnetite_entity::Vec3;
use magnetite_entity::enchant_fx::enchanted_stack;

// Drops an ice ball with one enchantment on a fresh cow, true when the cow was hurt and burns.
fn cow_burns(s: &mut TestServer, y: f64, owner: Option<i32>, enchantment: &str) -> bool {
    let at = Vec3::new(8.5, y, 8.5);
    let cow = mob(s, "minecraft:cow", at);
    let before = health(s, cow);
    let from = [at.x, at.y + 3.0, at.z];
    let ball = s.game.summon("minecraft:ice_ball", from).expect("ball");
    let e = s.game.entities.get_mut(ball).expect("ball");
    e.vel = Vec3::new(0.0, -1.2, 0.0);
    magnetite_entity::set_thrown_item(e, &enchanted_stack("ice_ball", &[(enchantment, 2)]));
    let t = e.thing_mut().expect("thrown");
    t.owner = owner;
    t.owner_is_player = owner.is_some();
    for _ in 0..5 {
        s.tick();
    }
    assert!(health(s, cow) < before, "the ball hurts the cow");
    let e = s.game.entities.get(cow).expect("cow");
    let burns = e.mob().is_some_and(|m| m.x.fire_ticks > 0);
    // The next ball must not land on this cow.
    s.game.remove_entity(cow);
    burns
}

#[test]
fn an_ice_ball_runs_the_enchantments_of_its_item_for_its_thrower() {
    let def = serde_json::json!({
        "description": {"text": "Kindling"},
        "supported_items": "minecraft:ice_ball",
        "weight": 1,
        "max_level": 2,
        "min_cost": {"base": 1, "per_level_above_first": 10},
        "max_cost": {"base": 21, "per_level_above_first": 10},
        "anvil_cost": 1,
        "slots": ["mainhand"],
        "effects": {"minecraft:post_attack": [{
            "enchanted": "attacker",
            "affected": "victim",
            "effect": {"type": "minecraft:ignite", "duration": 4.0}
        }]}
    });
    magnetite_data::network::add_pack_entry(
        "minecraft:enchantment",
        "combat_test:kindling",
        def,
        &[10, 0],
    )
    .expect("registry");
    let (mut s, ids, y) = world("ice-ball", 1);
    let thrower = Some(ids[0]);
    assert!(cow_burns(&mut s, y, thrower, "combat_test:kindling"));
    assert!(
        !cow_burns(&mut s, y, None, "combat_test:kindling"),
        "a ball nobody threw runs none"
    );
    assert!(
        !cow_burns(&mut s, y, thrower, "fire_aspect"),
        "fire aspect needs a direct hit"
    );
}
