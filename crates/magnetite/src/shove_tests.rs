// Entities that stand in the way of a shulker.

use crate::game::test_server::TestServer;
use magnetite_data::entity_data::shulker::DATA_PEEK_ID;
use magnetite_protocol::types::MetaValue;

#[test]
fn an_opening_shulker_lifts_who_stands_on_it() {
    let mut s = TestServer::new("shulker-shove");
    s.join(0, 1, false);
    s.tick();
    let player = *s.game.views.keys().next().expect("a player");
    let at = s.game.ent(player).expect("a player").pos;
    let floor = at.y.floor();
    let mob = s
        .game
        .summon("minecraft:shulker", [at.x, floor, at.z])
        .expect("a shulker");
    s.tick();
    let here = s.game.ent(mob).expect("a shulker").pos;
    let p = s.game.entities.get_mut(player).expect("a player");
    p.pos = here + magnetite_entity::Vec3::new(0.0, 1.0, 0.0);
    let e = s.game.entities.get_mut(mob).expect("a shulker");
    e.mob_mut().expect("a mob").x.no_ai = true;
    e.meta.set(DATA_PEEK_ID.index, MetaValue::Byte(100));
    for _ in 0..25 {
        s.tick();
    }
    let up = s.game.ent(player).expect("a player").pos.y - here.y;
    assert!((1.9..2.1).contains(&up), "{up}");
}
