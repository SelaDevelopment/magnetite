// Feeding and taming animals by hand.

use crate::game::test_server::TestServer;
use crate::menu_asks::tests::{Fired, held, hold, run, server};
use magnetite_entity::mob::HORSES;
use magnetite_entity::mob::equip::{BODY, MAINHAND};
use magnetite_entity::plugin_hooks::{CANCELLED, fake, ids};
use magnetite_entity::{Effect, VehicleOp};
use magnetite_inventory::stack::item_id;
use magnetite_protocol::types::ItemStack;

type Mob = crate::game::GameEntity;

fn near(s: &mut TestServer, id: i32, kind: &str) -> i32 {
    s.game.run_console_capture("gamerule spawn_mobs false");
    let p = s.game.entities.get(id).expect("a player").pos;
    s.game
        .summon(kind, [p.x + 1.0, p.y, p.z])
        .expect("an animal")
}

fn mob(s: &mut TestServer, id: i32) -> &mut Mob {
    s.game.entities.get_mut(id).expect("a mob")
}

fn own(s: &mut TestServer, id: i32, pet: i32) {
    let uuid = s.game.entities.get(id).expect("a player").uuid;
    let e = mob(s, pet);
    assert!(e.tame(id));
    e.set_owner_uuid(uuid);
}

// Clicks with five of an item. Returns the events and what is left.
fn offer(s: &mut TestServer, id: i32, to: i32, item: &str) -> (Fired, i32) {
    let (fired, _, left) = offer_with(s, id, to, item, &|| ());
    (fired, left)
}

fn offer_with(
    s: &mut TestServer,
    id: i32,
    to: i32,
    item: &str,
    answers: &(dyn Fn() + Sync),
) -> (Fired, Vec<Effect>, i32) {
    let stack = match item {
        "" => ItemStack::empty(),
        _ => ItemStack::new(item_id(&format!("minecraft:{item}")), 5),
    };
    hold(s, id, stack);
    let (fired, out) = run(s, id, answers, &|ctx| {
        let fx = &mut ctx.out.effects;
        crate::mobs::interact(ctx.lease, ctx.shared, ctx.player, to, fx);
    });
    (fired, out.effects, held(s, id).count)
}

fn says(fired: &Fired, event: u16, word: &str) -> bool {
    fired
        .iter()
        .any(|(id, p)| *id == event && String::from_utf8_lossy(p).contains(word))
}

fn love(s: &mut TestServer, id: i32) -> i32 {
    mob(s, id).mob().expect("a mob").x.love
}

fn health(s: &mut TestServer, id: i32) -> f32 {
    mob(s, id).mob().expect("a mob").health
}

#[test]
fn food_heals_a_hurt_pet_before_it_falls_in_love() {
    let (mut s, id) = server("feed-heal");
    for (kind, food, gain) in [("wolf", "beef", 6.0), ("cat", "cod", 2.0)] {
        let pet = near(&mut s, id, &format!("minecraft:{kind}"));
        own(&mut s, id, pet);
        mob(&mut s, pet).set_health(3.0);
        let (fired, left) = offer(&mut s, id, pet, food);
        assert!(says(&fired, ids::REGAIN_HEALTH, "EATING"));
        assert_eq!((health(&mut s, pet), left), (3.0 + gain, 4));
        assert_eq!(love(&mut s, pet), 0);
        let full = mob(&mut s, pet).mob().unwrap().max_health;
        mob(&mut s, pet).set_health(full);
        let (_, left) = offer(&mut s, id, pet, food);
        assert_eq!((love(&mut s, pet), left), (600, 4));
        // A full pet in love sits down.
        let (_, left) = offer(&mut s, id, pet, food);
        assert_eq!(left, 5);
        assert!(mob(&mut s, pet).mob().unwrap().x.sitting);
    }
}

#[test]
fn fish_makes_a_dolphin_lead_and_its_calf_grow() {
    let (mut s, id) = server("feed-dolphin");
    let dolphin = near(&mut s, id, "minecraft:dolphin");
    assert!(!mob(&mut s, dolphin).got_fish());
    assert_eq!(offer(&mut s, id, dolphin, "stick").1, 5);
    let (_, left) = offer(&mut s, id, dolphin, "cod");
    assert!(left == 4 && mob(&mut s, dolphin).got_fish());
    let calf = near(&mut s, id, "minecraft:dolphin");
    mob(&mut s, calf).mob_mut().unwrap().x.age = -24000;
    let (_, left) = offer(&mut s, id, calf, "salmon");
    let age = mob(&mut s, calf).mob().unwrap().x.age;
    assert!(left == 4 && age > -24000 && !mob(&mut s, calf).got_fish());
}

#[test]
fn a_bone_tames_a_calm_wolf() {
    let (mut s, id) = server("feed-bone");
    let wolf = near(&mut s, id, "minecraft:wolf");
    let refuse = || fake::answer(ids::BREED_TAME, vec![CANCELLED]);
    for _ in 0..20 {
        let (_, _, left) = offer_with(&mut s, id, wolf, "bone", &refuse);
        assert_eq!(left, 4);
        assert!(!mob(&mut s, wolf).is_tame());
    }
    let end = s.game.world_info().game_time + 100;
    mob(&mut s, wolf).set_anger_end(end);
    assert_eq!(offer(&mut s, id, wolf, "bone").1, 5);
    mob(&mut s, wolf).set_anger_end(0);
    for _ in 0..80 {
        if mob(&mut s, wolf).is_tame() {
            break;
        }
        offer(&mut s, id, wolf, "bone");
    }
    let m = mob(&mut s, wolf).mob().unwrap();
    assert!(m.x.owner == Some(id) && m.x.sitting && m.max_health == 40.0);
}

#[test]
fn seeds_tame_a_parrot_and_a_cookie_kills_it() {
    let (mut s, id) = server("feed-parrot");
    let bird = near(&mut s, id, "minecraft:parrot");
    mob(&mut s, bird).on_ground = true;
    for _ in 0..200 {
        if mob(&mut s, bird).is_tame() {
            break;
        }
        assert_eq!(offer(&mut s, id, bird, "wheat_seeds").1, 4);
    }
    assert!(mob(&mut s, bird).is_tame());
    assert!(!mob(&mut s, bird).mob().unwrap().x.sitting);
    offer(&mut s, id, bird, "wheat_seeds");
    assert!(mob(&mut s, bird).mob().unwrap().x.sitting);
    let (fired, fx, left) = offer_with(&mut s, id, bird, "cookie", &|| ());
    assert_eq!(left, 4);
    assert!(says(&fired, ids::POTION_EFFECT, "FOOD"));
    assert!(health(&mut s, bird) <= 0.0, "before the poison hurts");
    assert!(fired.iter().any(|(id, _)| *id == ids::KNOCKBACK));
    s.game.apply_effects(fx);
}

#[test]
fn an_ocelot_learns_to_trust_whoever_feeds_it() {
    let (mut s, id) = server("feed-ocelot");
    let cat = near(&mut s, id, "minecraft:ocelot");
    hold(&mut s, id, ItemStack::new(item_id("minecraft:cod"), 5));
    for _ in 0..400 {
        s.tick();
        let at = s.game.entities.get(id).unwrap().pos;
        let e = mob(&mut s, cat);
        e.pos = at + magnetite_entity::Vec3::new(2.0, 0.0, 0.0);
        if !e.follows_food() {
            continue;
        }
        if e.trusts_players() {
            break;
        }
        offer(&mut s, id, cat, "cod");
    }
    assert!(mob(&mut s, cat).trusts_players());
    mob(&mut s, cat).mob_mut().unwrap().x.love = 0;
    offer(&mut s, id, cat, "cod");
    assert_eq!(love(&mut s, cat), 600);
}

#[test]
fn horses_and_llamas_calm_down_and_heal_with_food() {
    let (mut s, id) = server("feed-horse");
    for (kind, food, temper, heal) in [
        ("horse", "sugar", 3, 1.0),
        ("donkey", "apple", 3, 3.0),
        ("llama", "wheat", 3, 2.0),
        ("trader_llama", "hay_block", 6, 10.0),
    ] {
        assert!(HORSES.contains(&kind));
        let e = near(&mut s, id, &format!("minecraft:{kind}"));
        let full = mob(&mut s, e).mob().unwrap().max_health;
        mob(&mut s, e).set_health(1.0);
        let (fired, left) = offer(&mut s, id, e, food);
        assert!(says(&fired, ids::REGAIN_HEALTH, "EATING"), "{kind}");
        assert_eq!((mob(&mut s, e).horse_temper(), left), (temper, 4), "{kind}");
        assert_eq!(health(&mut s, e), f32::min(1.0 + heal, full));
        // Anything else makes a wild one angry.
        let (_, fx, left) = offer_with(&mut s, id, e, "stone", &|| ());
        assert!(left == 5 && fx.iter().any(|f| matches!(f, Effect::Sound { .. })));
        mob(&mut s, e).set_health(full);
        mob(&mut s, e).add_temper(1000);
        let top = if kind.ends_with("llama") { 30 } else { 100 };
        assert_eq!(mob(&mut s, e).horse_temper(), top);
        assert_eq!(offer(&mut s, id, e, food).1, 5, "a full {kind} refuses");
    }
}

#[test]
fn llamas_are_ridden_tamed_dressed_and_bred() {
    let (mut s, id) = server("feed-llama");
    let llama = near(&mut s, id, "minecraft:llama");
    let rides = |fx: &[Effect]| {
        fx.iter()
            .any(|f| matches!(f, Effect::Vehicle(VehicleOp::Mount { .. })))
    };
    let (_, fx, _) = offer_with(&mut s, id, llama, "", &|| ());
    assert!(rides(&fx));
    offer(&mut s, id, llama, "hay_block");
    assert_eq!(love(&mut s, llama), 0, "a wild one never falls in love");
    s.game.horse_tamed(llama, id);
    assert!(mob(&mut s, llama).horse_tamed());
    let (_, left) = offer(&mut s, id, llama, "hay_block");
    assert_eq!((love(&mut s, llama), left), (600, 4));
    offer(&mut s, id, llama, "red_carpet");
    let worn = mob(&mut s, llama).equipment(BODY);
    assert_eq!(worn.item, item_id("minecraft:red_carpet"));
    // A trader keeps its own llamas.
    let trader = near(&mut s, id, "minecraft:wandering_trader");
    let led = near(&mut s, id, "minecraft:trader_llama");
    mob(&mut s, led).leash = Some(trader);
    let (_, fx, _) = offer_with(&mut s, id, led, "", &|| ());
    assert!(!rides(&fx));
}

#[test]
fn food_makes_babies_grow_unless_their_age_is_locked() {
    let (mut s, id) = server("feed-baby");
    for (kind, food, grown) in [
        ("cow", "wheat", 2400),
        ("horse", "wheat", 400),
        ("llama", "wheat", 200),
        ("camel", "cactus", 200),
        ("strider", "warped_fungus", 2400),
    ] {
        let e = near(&mut s, id, &format!("minecraft:{kind}"));
        mob(&mut s, e).apply_age(-24000);
        let full = mob(&mut s, e).mob().unwrap().max_health;
        mob(&mut s, e).set_health(full);
        mob(&mut s, e).add_temper(1000);
        let (_, left) = offer(&mut s, id, e, food);
        let age = mob(&mut s, e).mob().unwrap().x.age;
        assert_eq!((age, left), (grown - 24000, 4), "{kind}");
        let mut fx = Vec::new();
        mob(&mut s, e).toggle_age_lock(&mut fx);
        assert_eq!(offer(&mut s, id, e, food).1, 5, "a locked {kind} refuses");
    }
}

#[test]
fn some_flowers_hurt_bees() {
    let (mut s, id) = server("feed-bee");
    let bee = near(&mut s, id, "minecraft:bee");
    for flower in ["wither_rose", "open_eyeblossom"] {
        let (fired, left) = offer(&mut s, id, bee, flower);
        assert!(left == 4 && says(&fired, ids::POTION_EFFECT, "FOOD"));
    }
    assert_eq!(love(&mut s, bee), 0);
    offer(&mut s, id, bee, "poppy");
    assert_eq!(love(&mut s, bee), 600);
}

#[test]
fn a_panda_in_love_sits_down_to_eat() {
    let (mut s, id) = server("feed-panda");
    let panda = near(&mut s, id, "minecraft:panda");
    offer(&mut s, id, panda, "bamboo");
    assert_eq!(love(&mut s, panda), 600);
    let (_, left) = offer(&mut s, id, panda, "bamboo");
    assert_eq!(left, 4);
    let paw = mob(&mut s, panda).equipment(MAINHAND);
    assert_eq!((paw.item, paw.count), (item_id("minecraft:bamboo"), 1));
    assert_eq!(offer(&mut s, id, panda, "bamboo").1, 5);
}

#[test]
fn dyes_color_collars_once() {
    let (mut s, id) = server("feed-dye");
    let wolf = near(&mut s, id, "minecraft:wolf");
    own(&mut s, id, wolf);
    assert_eq!(offer(&mut s, id, wolf, "blue_dye").1, 4);
    assert!(!mob(&mut s, wolf).mob().unwrap().x.sitting);
    assert_eq!(offer(&mut s, id, wolf, "blue_dye").1, 5);
    assert!(mob(&mut s, wolf).mob().unwrap().x.sitting);
}

#[test]
fn the_off_hand_feeds_and_shears_too() {
    let (mut s, id) = server("feed-off-hand");
    let fill = |s: &mut TestServer, item: &str| {
        let stack = ItemStack::new(item_id(&format!("minecraft:{item}")), 1);
        let e = s.game.entities.get_mut(id).expect("player");
        e.player_mut().expect("player").inventory.slots[40] = stack;
    };
    let left = |s: &mut TestServer| {
        let e = s.game.entities.get_mut(id).expect("player");
        let slots = &e.player().expect("player").inventory;
        assert!(slots.selected < 9, "the main hand is selected again");
        slots.slots[40].count
    };
    let click = |s: &mut TestServer, to: i32| {
        run(s, id, &|| {}, &|ctx| {
            crate::vehicles::with_hand(ctx.player, 1, |p| {
                crate::vehicles::click_entity(ctx.lease, ctx.shared, p, to, ctx.out);
            });
        })
        .0
    };
    let cow = near(&mut s, id, "minecraft:cow");
    fill(&mut s, "wheat");
    click(&mut s, cow);
    assert_eq!((love(&mut s, cow), left(&mut s)), (600, 0));

    let sheep = near(&mut s, id, "minecraft:sheep");
    fill(&mut s, "shears");
    let fired = click(&mut s, sheep);
    let shear = fired.iter().find(|(kind, _)| *kind == ids::SHEAR);
    let (_, payload) = shear.expect("a shear event");
    let mut p = fake::read(payload);
    assert_eq!((p.int(), p.int()), (Some(id), Some(sheep)));
    assert_eq!(p.str().as_deref(), Some("minecraft:sheep"));
    for _ in 0..3 {
        p.double();
    }
    assert_eq!(p.item().map(|i| i.count), Some(1));
    assert_eq!(p.int(), Some(1), "the off hand");
    assert!(mob(&mut s, sheep).mob().expect("a mob").sheared);
}

#[test]
fn a_wolf_leaves_the_bowl_of_its_stew() {
    let (mut s, id) = server("feed-stew");
    let wolf = near(&mut s, id, "minecraft:wolf");
    own(&mut s, id, wolf);
    mob(&mut s, wolf).mob_mut().expect("a mob").health = 5.0;
    let (_, left) = offer(&mut s, id, wolf, "rabbit_stew");
    assert_eq!(left, 4);
    let p = s.game.ent(id).and_then(|e| e.player()).expect("a player");
    let bowl = item_id("minecraft:bowl");
    assert!(p.inventory.slots.iter().any(|i| i.item == bowl));
}
