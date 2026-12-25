// Name tags and eggs on mobs and water bottles and other things animals do to players.

use crate::game::test_server::TestServer;
use crate::menu_asks::tests::{Fired, got, hold, of, run, server};
use crate::survival::effects::effect_of;
use magnetite_data::entity_data::entity;
use magnetite_entity::plugin_hooks::{Answer, CANCELLED, fake, ids};
use magnetite_inventory::stack::item_id;
use magnetite_protocol::packets::play::GameEvent;
use magnetite_protocol::types::{ComponentValue, ItemStack, MetaValue, TypedComponent};
use magnetite_text::Component;

// An item with one component.
fn with(name: &str, component: &str, value: ComponentValue) -> ItemStack {
    let mut item = ItemStack::new(item_id(name), 4);
    let kind = magnetite_data::registries::DATA_COMPONENT_TYPE.id(component);
    item.components.added.push(TypedComponent {
        kind: kind.expect("a component") as i32,
        value,
    });
    item
}

fn tag(name: &str) -> ItemStack {
    with(
        "minecraft:name_tag",
        "custom_name",
        ComponentValue::Text(Component::text(name)),
    )
}

// A mob right next to the player.
fn near(s: &mut TestServer, id: i32, kind: &str) -> i32 {
    s.game.run_console_capture("gamerule spawn_mobs false");
    let p = s.game.entities.get(id).expect("a player").pos;
    let mob = s.game.summon(kind, [p.x + 1.0, p.y, p.z]).expect("a mob");
    s.tick();
    mob
}

fn name_of(s: &mut TestServer, id: i32) -> Option<String> {
    let e = s.game.entities.get(id).expect("an entity");
    match e.meta.get(entity::DATA_CUSTOM_NAME.index) {
        Some(MetaValue::OptionalComponent(name)) => name.as_ref().map(|n| n.plain_text()),
        _ => None,
    }
}

fn held(s: &mut TestServer, id: i32) -> i32 {
    let p = s.game.entities.get_mut(id).and_then(|e| e.player_mut());
    let inv = &p.expect("a player").inventory;
    inv.slots[inv.selected].count
}

// Reads past an entity.
fn skip(r: &mut Answer) -> Option<i32> {
    let id = r.int();
    r.str();
    for _ in 0..3 {
        r.double();
    }
    id
}

// Uses the held item on a mob. Returns the events and the babies.
fn click(s: &mut TestServer, id: i32, mob: i32, answers: &(dyn Fn() + Sync)) -> (Fired, usize) {
    let (fired, out) = run(s, id, answers, &|ctx| {
        let fx = &mut ctx.out.effects;
        if !crate::mobs::name_tag(ctx.lease, ctx.shared, ctx.player, mob, fx) {
            crate::mobs::interact(ctx.lease, ctx.shared, ctx.player, mob, fx);
        }
    });
    let baby = |f: &&magnetite_entity::Effect| match f {
        magnetite_entity::Effect::Spawn(e) => e.is_young(),
        _ => false,
    };
    (fired, out.effects.iter().filter(baby).count())
}

#[test]
fn name_tags_name_mobs_and_plugins_change_the_name() {
    let (mut s, id) = server("mob-names");
    let cow = near(&mut s, id, "minecraft:cow");
    hold(&mut s, id, tag("Al"));
    let refuse = || fake::answer(ids::NAME_ENTITY, vec![CANCELLED]);
    let (fired, _) = click(&mut s, id, cow, &refuse);
    let mut r = of(&fired, ids::NAME_ENTITY).expect("an event");
    assert_eq!((r.int(), skip(&mut r)), (Some(id), Some(cow)));
    assert!(r.str().expect("a name").contains("Al"));
    assert_eq!((name_of(&mut s, cow), held(&mut s, id)), (None, 4));
    let rename = || {
        fake::answer_with(ids::NAME_ENTITY, 0, |p| {
            p.int(0).str("{\"text\":\"Bo\"}").int(0);
        });
    };
    click(&mut s, id, cow, &rename);
    assert_eq!(name_of(&mut s, cow).as_deref(), Some("Bo"));
    assert_eq!(held(&mut s, id), 3);
    let kept = |s: &mut TestServer| {
        s.game
            .entities
            .get(cow)
            .unwrap()
            .mob()
            .unwrap()
            .x
            .persistent
    };
    assert!(!kept(&mut s), "a plugin lets it despawn");
    click(&mut s, id, cow, &|| {});
    assert_eq!(name_of(&mut s, cow).as_deref(), Some("Al"));
    assert!(kept(&mut s));
    // A tag without a name does nothing.
    hold(&mut s, id, ItemStack::new(item_id("minecraft:name_tag"), 4));
    let (fired, _) = click(&mut s, id, cow, &|| {});
    assert!(of(&fired, ids::NAME_ENTITY).is_none());
}

#[test]
fn elder_guardians_tire_players_unless_a_plugin_stops_it() {
    let (mut s, id) = server("mob-elder");
    let elder = near(&mut s, id, "minecraft:elder_guardian");
    let tired = |s: &mut TestServer| {
        let e = s.game.entities.get(id).unwrap();
        effect_of(e, "mining_fatigue").map(|f| (f.amplifier, f.duration))
    };
    fake::listen();
    fake::fired();
    fake::answer(ids::ELDER_CURSE, vec![CANCELLED]);
    s.game.elder_curse(elder);
    assert_eq!(tired(&mut s), None);
    let mut r = of(&fake::fired(), ids::ELDER_CURSE).expect("an event");
    assert_eq!((skip(&mut r), r.int()), (Some(elder), Some(id)));
    fake::clear_answers();
    s.drain();
    s.game.elder_curse(elder);
    assert_eq!(tired(&mut s), Some((2, 6000)));
    let sent: Vec<GameEvent> = got(&mut s);
    assert!(sent.iter().any(|g| g.event == 10 && g.param == 1.0));
    // A fresh curse is left alone.
    fake::fired();
    s.game.elder_curse(elder);
    assert!(of(&fake::fired(), ids::ELDER_CURSE).is_none());
    s.game.run_console_capture("gamemode creative @a");
    s.game.run_console_capture("effect clear @a");
    s.game.elder_curse(elder);
    assert_eq!(tired(&mut s), None, "creative players are safe");
}
