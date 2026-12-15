// Name tags and eggs on mobs and water bottles and other things animals do to players.

use crate::game::test_server::TestServer;
use crate::menu_asks::tests::{Fired, got, hold, of, put, run, server};
use crate::survival::effects::effect_of;
use magnetite_block::Level;
use magnetite_data::entity_data::entity;
use magnetite_entity::plugin_hooks::{Answer, CANCELLED, fake, ids};
use magnetite_entity::{SplashHit, Vec3};
use magnetite_inventory::stack::item_id;
use magnetite_protocol::packets::play::{GameEvent, SystemChat};
use magnetite_protocol::types::{
    ComponentValue, ItemStack, MetaValue, PotionContents, TypedComponent, VarInt,
};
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
fn a_spawn_egg_on_its_own_kind_brings_a_baby() {
    let (mut s, id) = server("mob-egg-baby");
    let cow = near(&mut s, id, "minecraft:cow");
    let zombie = near(&mut s, id, "minecraft:zombie");
    let bat = near(&mut s, id, "minecraft:bat");
    let mut born = |egg: &str, mob: i32| {
        hold(&mut s, id, ItemStack::new(item_id(egg), 4));
        let (_, babies) = click(&mut s, id, mob, &|| {});
        (babies, held(&mut s, id))
    };
    assert_eq!(born("minecraft:cow_spawn_egg", cow), (1, 3));
    assert_eq!(born("minecraft:zombie_spawn_egg", zombie), (1, 3));
    assert_eq!(born("minecraft:pig_spawn_egg", cow), (0, 4));
    assert_eq!(born("minecraft:bat_spawn_egg", bat), (0, 4));
}

#[test]
fn golden_dandelions_lock_the_age_of_babies() {
    let (mut s, id) = server("mob-dandelion");
    let pig = near(&mut s, id, "minecraft:pig");
    s.game.entities.get_mut(pig).unwrap().apply_age(-500);
    hold(
        &mut s,
        id,
        ItemStack::new(item_id("minecraft:golden_dandelion"), 4),
    );
    let refuse = || fake::answer(ids::AGE_LOCK, vec![CANCELLED]);
    let (fired, _) = click(&mut s, id, pig, &refuse);
    let mut r = of(&fired, ids::AGE_LOCK).expect("an event");
    assert_eq!((r.int(), skip(&mut r)), (Some(id), Some(pig)));
    r.item();
    assert_eq!(r.int(), Some(1));
    let locked = |s: &mut TestServer| s.game.entities.get(pig).unwrap().age_locked();
    assert_eq!((locked(&mut s), held(&mut s, id)), (false, 4));
    click(&mut s, id, pig, &|| {});
    assert_eq!((locked(&mut s), held(&mut s, id)), (true, 3));
}

#[test]
fn a_puffer_fish_poisons_the_player_it_stings() {
    let (mut s, id) = server("mob-sting");
    let fish = near(&mut s, id, "minecraft:pufferfish");
    let e = s.game.entities.get_mut(id).unwrap();
    let st = crate::survival::state(e).unwrap();
    st.invul = 0;
    s.drain();
    s.game.tick += 200;
    s.game.sting(fish, id, 2);
    let e = s.game.entities.get(id).unwrap();
    let poison = effect_of(e, "poison").expect("poison");
    assert_eq!((poison.amplifier, poison.duration), (0, 120));
    let sent: Vec<GameEvent> = got(&mut s);
    assert!(
        sent.iter().any(|g| g.event == 9),
        "the client plays the sting"
    );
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

#[test]
fn owners_read_how_their_pets_died() {
    let (mut s, id) = server("mob-pet-death");
    let owner = s.game.entities.get(id).unwrap().uuid;
    let mut die = |name: &str, answer: &dyn Fn()| {
        let pet = near(&mut s, id, "minecraft:wolf");
        let e = s.game.entities.get_mut(pet).unwrap();
        e.set_owner_uuid(owner);
        e.meta.set(
            entity::DATA_CUSTOM_NAME.index,
            MetaValue::OptionalComponent(Some(Component::text(name))),
        );
        s.drain();
        fake::listen();
        fake::fired();
        answer();
        assert!(s.game.kill(pet));
        fake::clear_answers();
        let sent: Vec<SystemChat> = got(&mut s);
        sent.iter()
            .map(|c| c.message.to_json().to_string())
            .collect::<Vec<_>>()
    };
    let told = die("Rex", &|| {});
    assert!(
        told.iter()
            .any(|t| t.contains("death.") && t.contains("Rex")),
        "{told:?}"
    );
    let changed = die("Rex", &|| {
        fake::answer_with(ids::PET_DEATH, 0, |p| {
            p.str("{\"text\":\"bye\"}");
        });
    });
    assert!(changed.iter().any(|t| t.contains("bye")), "{changed:?}");
    let silent = die("Rex", &|| fake::answer(ids::PET_DEATH, vec![CANCELLED]));
    assert!(!silent.iter().any(|t| t.contains("Rex")), "{silent:?}");
}

// Breaks a water bottle on the top of a block.
fn splash(s: &mut TestServer, block: [i32; 3], owner: i32) {
    let water = magnetite_data::registries::POTION
        .id("water")
        .expect("water");
    let item = with(
        "minecraft:splash_potion",
        "potion_contents",
        ComponentValue::PotionContents(PotionContents {
            potion: Some(VarInt(water as i32)),
            custom_color: None,
            custom_effects: Vec::new(),
            custom_name: None,
        }),
    );
    let [x, y, z] = block.map(f64::from);
    let hit = SplashHit {
        pos: Vec3::new(x + 0.5, y + 1.0, z + 0.5),
        item,
        owner: Some(owner),
        by_player: true,
        lingering: false,
        hit: None,
        potion: -1,
        block: Some((block, 1)),
    };
    crate::vehicles::potions::splash(&mut s.game, hit);
}

#[test]
fn water_bottles_put_out_fire_and_hurt_blazes() {
    let (mut s, id) = server("mob-water");
    let p = s.game.entities.get(id).unwrap().pos;
    let floor = [
        p.x.floor() as i32,
        p.y.floor() as i32 - 1,
        p.z.floor() as i32,
    ];
    let fire = [floor[0], floor[1] + 1, floor[2]];
    let camp = [fire[0], fire[1], fire[2] + 1];
    put(&mut s, fire, "fire", &[]);
    put(&mut s, camp, "campfire", &[]);
    let blaze = near(&mut s, id, "minecraft:blaze");
    let pig = near(&mut s, id, "minecraft:pig");
    let burn = |s: &mut TestServer| {
        let e = s.game.entities.get_mut(pig).unwrap();
        e.mob_mut().unwrap().x.fire_ticks = 100;
    };
    burn(&mut s);
    let health = |s: &mut TestServer| s.game.entities.get(blaze).unwrap().mob().unwrap().health;
    let burns = |s: &mut TestServer| {
        s.game
            .entities
            .get(pig)
            .unwrap()
            .mob()
            .unwrap()
            .x
            .fire_ticks
    };
    let full = health(&mut s);
    fake::listen();
    fake::fired();
    fake::answer(ids::WATER_SPLASH, vec![CANCELLED]);
    splash(&mut s, floor, id);
    assert_eq!((health(&mut s), burns(&mut s)), (full, 100));
    assert!(of(&fake::fired(), ids::WATER_SPLASH).is_some());
    fake::clear_answers();
    s.game.tick += 100;
    splash(&mut s, floor, id);
    assert_eq!((health(&mut s), burns(&mut s)), (full - 1.0, 0));
    let mut state = |at: [i32; 3]| s.game.with_level(|l| l.block(at));
    assert_eq!(state(fire), 0, "the fire is out");
    let lit = magnetite_block::state::prop(state(camp), "lit");
    assert_eq!(lit, Some("false"));
}
