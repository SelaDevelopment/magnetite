// In process checks of what the body of an ender dragon does to a world.

use crate::game::test_server::TestServer;
use crate::mob_world::tests::world;
use magnetite_entity::mob::{PARTS, Phase};

#[test]
fn plugins_read_the_parts_and_move_the_podium() {
    use crate::host_species::{Val, apply, read};
    let (mut s, _, y) = world("dragon-species");
    let at = [8.5, f64::from(y) + 60.0, 8.5];
    let id = s.game.summon("minecraft:ender_dragon", at).expect("dragon");
    let get = |s: &mut TestServer, key: &str| {
        // Safe because the test runs alone with no stage running.
        let e = unsafe { s.game.entities.get_shared(id) }.expect("the dragon");
        assert_eq!((e.yaw, e.head_yaw), (0.0, 0.0));
        read(&s.game, e, key)
    };
    s.tick();
    assert_eq!(get(&mut s, "phase"), Some(Val::Long(Phase::Hover as i64)));
    assert_eq!(get(&mut s, "podium"), Some(Val::Text("0,0,0".into())));
    assert_eq!(get(&mut s, "death_ticks"), Some(Val::Long(0)));
    let Some(Val::Text(parts)) = get(&mut s, "parts") else {
        panic!("no parts");
    };
    let parts: Vec<_> = parts.split(';').map(|p| p.split(',').count()).collect();
    assert_eq!(parts, [3; PARTS]);
    assert!(apply(&mut s.game, id, "phase", &Val::Long(0)).is_some());
    assert_eq!(get(&mut s, "phase"), Some(Val::Long(Phase::Hold as i64)));
    let podium = Val::Text("3,70,4".into());
    assert!(apply(&mut s.game, id, "podium", &podium).is_some());
    assert_eq!(get(&mut s, "podium"), Some(podium));
    // The id of a part leads to the dragon.
    let host = &s.game.host;
    assert_eq!(host.dragon_of(id), None);
    assert_eq!(host.dragon_of(id + 1), Some(id));
    assert_eq!(host.dragon_of(id + PARTS as i32), Some(id));
    assert_eq!(host.dragon_of(id + PARTS as i32 + 1), None);
}
