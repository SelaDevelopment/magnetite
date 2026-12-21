// Leads on mobs and boats and knots.

use super::interact::{bind_to_knot, click_entity};
use crate::entities::TileOut;
use crate::game::test_server::TestServer;
use crate::menu_asks::tests::{Fired, run};
use crate::mob_world::tests::{of_kind, world};
use magnetite_entity::Effect;
use magnetite_entity::gameevent::GameEvent;
use magnetite_protocol::packets::play::Sound;
use magnetite_protocol::types::Holder;
use magnetite_protocol::{Decode, Packet, read_varint};

fn command(s: &mut TestServer, line: &str) {
    s.game.run_console_capture(line);
}

fn hold(s: &mut TestServer, item: &str) {
    command(
        s,
        &format!("item replace entity @a weapon.mainhand with {item}"),
    );
}

// Summons something next to the player and returns its id.
fn near(s: &mut TestServer, kind: &str, y: i32) -> i32 {
    let kind = format!("minecraft:{kind}");
    s.game
        .summon(&kind, [6.5, f64::from(y), 6.5])
        .expect("an entity");
    *of_kind(s, &kind).last().expect("its id")
}

// One click on an entity.
fn click(s: &mut TestServer, id: i32, target: i32) -> (Fired, TileOut) {
    run(s, id, &|| (), &|ctx| {
        click_entity(ctx.lease, ctx.shared, ctx.player, target, ctx.out);
    })
}

fn holder(s: &TestServer, id: i32) -> Option<i32> {
    s.game.ent(id).expect("an entity").leash
}

fn count(s: &mut TestServer, id: i32) -> i32 {
    let p = s
        .game
        .entities
        .get(id)
        .and_then(|e| e.player())
        .expect("a player");
    p.inventory.slots[p.inventory.selected].count
}

// Times a sound was made.
fn heard(out: &TileOut, name: &str) -> usize {
    let id = magnetite_entity::sound_id(name).expect("a sound");
    let is = |f: &&Effect| {
        let Effect::Sound { packet, .. } = f else {
            return false;
        };
        let mut r = &packet[..];
        read_varint(&mut r).is_ok_and(|p| p == Sound::ID)
            && Sound::decode(&mut r)
                .is_ok_and(|s| matches!(s.sound, Holder::Reference(i) if i == id))
    };
    out.effects.iter().filter(is).count()
}

fn told(out: &TileOut, event: GameEvent) -> usize {
    let is = |f: &&Effect| matches!(f, Effect::GameEvent(e) if e.event == event);
    out.effects.iter().filter(is).count()
}

#[test]
fn a_lead_takes_only_who_can_be_led() {
    let (mut s, id, y) = world("lead-who");
    command(&mut s, "gamemode survival @a");
    for (kind, fits) in [
        ("cow", true),
        ("oak_boat", true),
        ("hoglin", true),
        ("squid", true),
        ("villager", false),
        ("cod", false),
        ("zombie", false),
        ("sulfur_cube", false),
        ("minecart", false),
    ] {
        hold(&mut s, "lead 3");
        let e = near(&mut s, kind, y);
        let (_, out) = click(&mut s, id, e);
        assert_eq!(holder(&s, e) == Some(id), fits, "{kind}");
        assert_eq!(
            heard(&out, "minecraft:item.lead.tied"),
            usize::from(fits),
            "{kind}"
        );
        assert_eq!(count(&mut s, id), if fits { 2 } else { 3 }, "{kind}");
        command(&mut s, &format!("kill @e[type={kind}]"));
    }
}

#[test]
fn a_llama_goes_from_its_trader_to_a_player() {
    let (mut s, id, y) = world("lead-trader");
    command(&mut s, "gamemode survival @a");
    let trader = near(&mut s, "wandering_trader", y);
    let llama = near(&mut s, "trader_llama", y);
    let stays = "data merge entity @e[type=wandering_trader,limit=1] {DespawnDelay:400}";
    command(&mut s, stays);
    let uuid = s.game.ent(trader).expect("a trader").uuid;
    let e = s.game.entities.get_mut(llama).expect("a llama");
    e.leash_to(trader, &mut Vec::new());
    e.leash_save = Some(magnetite_entity::LeashSave::Uuid(uuid));
    s.tick();
    hold(&mut s, "lead 3");
    click(&mut s, id, llama);
    assert_eq!(holder(&s, llama), Some(id));
}

#[test]
fn shears_cut_every_lead_of_a_mob_at_once() {
    let (mut s, id, y) = world("lead-shears");
    command(&mut s, "gamemode survival @a");
    let cow = near(&mut s, "cow", y);
    let [a, b] = ["pig", "oak_boat"].map(|k| near(&mut s, k, y));
    s.tick();
    for (e, by) in [(cow, id), (a, cow), (b, cow)] {
        let e = s.game.entities.get_mut(e).expect("an entity");
        e.leash_to(by, &mut Vec::new());
    }
    hold(&mut s, "shears");
    let (_, out) = click(&mut s, id, cow);
    assert_eq!([cow, a, b].map(|e| holder(&s, e)), [None; 3]);
    assert_eq!(heard(&out, "minecraft:item.shears.snip"), 1);
    assert_eq!(told(&out, GameEvent::Shear), 1);
    let p = s
        .game
        .entities
        .get(id)
        .and_then(|e| e.player())
        .expect("a player");
    let worn = &p.inventory.slots[p.inventory.selected];
    assert_eq!(magnetite_block::items::stack::damage(worn), 1);
}

#[test]
fn a_knot_sounds_only_when_something_is_tied_to_it() {
    let (mut s, id, y) = world("lead-knot");
    command(&mut s, &format!("setblock 7 {y} 7 oak_fence"));
    let cow = near(&mut s, "cow", y);
    let bat = near(&mut s, "bat", y);
    for e in [cow, bat] {
        let e = s.game.entities.get_mut(e).expect("a mob");
        e.leash_to(id, &mut Vec::new());
    }
    let tie = |s: &mut TestServer| {
        run(s, id, &|| (), &|ctx| {
            bind_to_knot(ctx, [7, y, 7]);
        })
    };
    let (_, out) = tie(&mut s);
    assert_eq!(heard(&out, "minecraft:item.lead.tied"), 1);
    assert_eq!(told(&out, GameEvent::BlockAttach), 1);
    assert_eq!(holder(&s, bat), Some(id), "a bat cannot be led there");
    let (_, out) = tie(&mut s);
    assert_eq!(heard(&out, "minecraft:item.lead.tied"), 0);
}

#[test]
fn a_saved_fence_lead_brings_its_knot() {
    let (mut s, _, y) = world("lead-saved");
    command(&mut s, &format!("setblock 7 {y} 7 oak_fence"));
    let data = format!("{{leash:[I;7,{y},7]}}");
    for kind in ["cow", "pig"] {
        command(&mut s, &format!("summon {kind} 6.5 {y} 6.5 {data}"));
    }
    (0..3).for_each(|_| s.tick());
    let knots = of_kind(&mut s, "minecraft:leash_knot");
    assert_eq!(knots.len(), 1);
    for kind in ["cow", "pig"] {
        let mob = of_kind(&mut s, &format!("minecraft:{kind}"))[0];
        assert_eq!(holder(&s, mob), Some(knots[0]), "{kind}");
    }
}
