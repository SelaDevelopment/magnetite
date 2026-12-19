// Wear and breaking of the items players use.

use crate::entities::TileOut;
use crate::game::GameEntity;
use crate::game::test_server::TestServer;
use crate::menu_asks::tests::{beside, held, hold, put, run, send, server};
use crate::stats::{Kind, value_id};
use magnetite_entity::enchant_fx::{enchanted_stack, set_damage};
use magnetite_entity::item_info::{damage, max_damage};
use magnetite_entity::player_hooks::{self, ids};
use magnetite_entity::{Effect, Rng};
use magnetite_inventory::stack::make;
use magnetite_protocol::packets::play::{EntityEvent, UseItemOn};
use magnetite_protocol::types::{BlockPos, ItemStack};
use magnetite_protocol::{Decode, Packet, read_varint};

// An item one point of wear away from breaking.
fn worn_out(name: &str) -> ItemStack {
    let mut item = make(name, 1);
    let left = max_damage(&item) - 1;
    set_damage(&mut item, left);
    item
}

fn broken(s: &mut TestServer, id: i32, item: &str) -> i32 {
    let e = s.game.entities.get_mut(id).expect("player");
    let p = e.player().expect("player");
    p.stats
        .get(Kind::Broken, value_id(Kind::Broken, item).expect("an item"))
}

// The entity events others see of an entity.
fn events(out: &TileOut, id: i32) -> Vec<i8> {
    let event = |e: &Effect| match e {
        Effect::Tracking { packet, .. } => {
            let mut r = &packet[..];
            let ours = read_varint(&mut r).ok()? == EntityEvent::ID;
            let e = ours.then(|| EntityEvent::decode(&mut r).ok()).flatten()?;
            (e.entity_id == id).then_some(e.event)
        }
        _ => None,
    };
    out.effects.iter().filter_map(event).collect()
}

fn with_player(
    s: &mut TestServer,
    id: i32,
    work: &(dyn Fn(&mut GameEntity, &mut Vec<Effect>) + Sync),
) -> TileOut {
    run(s, id, &|| {}, &|ctx| {
        work(ctx.player, &mut ctx.out.effects);
    })
    .1
}

#[test]
fn unbreaking_helps_armor_less_than_tools() {
    let kept = |item: &str| {
        let mut rng = Rng::new(5);
        let fresh = enchanted_stack(item, &[("unbreaking", 3)]);
        let spared = |_: &i32| {
            let mut one = fresh.clone();
            player_hooks::wear(1, &mut one, 1, &mut rng);
            damage(&one) == 0
        };
        (0..4000).filter(spared).count()
    };
    let (tool, armor) = (kept("diamond_pickaxe"), kept("diamond_chestplate"));
    assert!((2880..3120).contains(&tool), "{tool}");
    assert!((1080..1320).contains(&armor), "{armor}");
}

#[test]
fn every_slot_shows_its_own_break() {
    let (mut s, id) = server("wear-slots");
    let slots = [
        ("mainhand", 47, "bow"),
        ("offhand", 48, "shield"),
        ("head", 49, "iron_helmet"),
        ("chest", 50, "elytra"),
        ("legs", 51, "iron_leggings"),
        ("feet", 52, "iron_boots"),
    ];
    for (slot, event, name) in slots {
        let out = with_player(&mut s, id, &|e, fx| {
            let mut item = worn_out(name);
            assert!(crate::wear::hurt(e, &mut item, 1, slot, fx));
            assert!(item.is_empty());
        });
        assert_eq!(events(&out, id), [event], "{slot}");
        assert_eq!(
            broken(&mut s, id, &format!("minecraft:{name}")),
            1,
            "{name}"
        );
    }
}

#[test]
fn creative_players_never_wear_their_items() {
    let (mut s, id) = server("wear-creative");
    s.game.run_console_capture("gamemode creative @a");
    s.tick();
    let out = with_player(&mut s, id, &|e, fx| {
        let mut item = worn_out("bow");
        assert!(!crate::wear::hurt(e, &mut item, 1, "mainhand", fx));
        assert!(!item.is_empty());
    });
    assert!(events(&out, id).is_empty());
}

#[test]
fn a_tool_that_breaks_on_a_block_shows_it_for_its_hand() {
    let (mut s, id) = server("wear-block");
    let at = beside(&mut s, id);
    put(&mut s, at, "minecraft:netherrack", &[]);
    hold(&mut s, id, worn_out("flint_and_steel"));
    let [x, y, z] = at;
    let packet = UseItemOn {
        hand: 0,
        pos: BlockPos { x, y, z },
        face: 1,
        click_x: 0.5,
        click_y: 1.0,
        click_z: 0.5,
        inside: false,
        world_border: false,
        sequence: 1,
    };
    let (_, out) = run(&mut s, id, &|| {}, &|ctx| send(ctx, &packet));
    assert!(held(&mut s, id).is_empty());
    assert_eq!(events(&out, id), [47]);
    assert_eq!(broken(&mut s, id, "minecraft:flint_and_steel"), 1);
}

#[test]
fn shears_break_on_a_sheep_in_either_hand() {
    let (mut s, id) = server("wear-sheep");
    s.game.run_console_capture("gamerule spawn_mobs false");
    let at = beside(&mut s, id).map(f64::from);
    for (hand, event) in [(0, 47), (1, 48)] {
        let sheep = s.game.summon("minecraft:sheep", at).expect("sheep");
        let e = s.game.entities.get_mut(id).expect("player");
        let bag = &mut e.player_mut().expect("player").inventory;
        let slot = if hand == 1 { 40 } else { bag.selected };
        bag.slots[slot] = worn_out("shears");
        let (_, out) = run(&mut s, id, &|| {}, &|ctx| {
            crate::vehicles::with_hand(ctx.player, hand, |p| {
                crate::vehicles::click_entity(ctx.lease, ctx.shared, p, sheep, ctx.out);
            });
        });
        assert_eq!(events(&out, id), [event]);
        let e = s.game.entities.get_mut(id).expect("player");
        let bag = &e.player().expect("player").inventory;
        assert!(bag.slots[slot].is_empty());
    }
}

#[test]
fn a_safe_wear_stops_before_the_item_breaks() {
    let (mut s, id) = server("wear-safe");
    let (fired, _) = run(&mut s, id, &|| {}, &|ctx| {
        let mut item = make("trident", 1);
        crate::wear::hurt_safely(ctx.player, &mut item, 1);
        assert_eq!(damage(&item), 1);
        let mut last = worn_out("trident");
        crate::wear::hurt_safely(ctx.player, &mut last, 1);
        assert_eq!(damage(&last), max_damage(&last) - 1);
    });
    let asked = fired.iter().filter(|f| f.0 == ids::ITEM_DAMAGE);
    assert_eq!(asked.count(), 1);
}
