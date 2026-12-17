// Healing and hunger of players on peaceful.

use crate::menu_asks::tests::{run, server};
use crate::survival::{rules, state};
use magnetite_entity::plugin_hooks::ids;

#[test]
fn players_recover_on_peaceful() {
    for (difficulty, recovers) in [(0, true), (2, false)] {
        let (mut s, id) = server("peaceful");
        let (fired, _) = run(&mut s, id, &|| (), &|ctx| {
            rules::set_difficulty(difficulty);
            let st = state(ctx.player).expect("a state");
            (st.health, st.food, st.saturation) = (5.0, 10, 0.0);
            for age in 1..=40 {
                ctx.player.age = age;
                super::tick(ctx.player, u64::from(age), &mut ctx.out.effects);
            }
            rules::set_difficulty(2);
        });
        let heals = fired
            .into_iter()
            .filter(|(id, p)| {
                *id == ids::REGAIN_HEALTH && String::from_utf8_lossy(p).contains("REGEN")
            })
            .count();
        let st = state(s.game.entities.get_mut(id).expect("a player")).expect("a state");
        let (now, want) = if recovers {
            (heals, (7.0, 14, 2.0))
        } else {
            (heals + 2, (5.0, 10, 0.0))
        };
        assert_eq!((st.health, st.food, st.saturation), want);
        assert_eq!(now, 2);
    }
}
