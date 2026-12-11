// Loot tables that name a random sequence roll with it, in a test process of their own.

use magnetite_entity::{LootContext, Rng, roll_loot, roll_loot_seeded, set_sequence_hook};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

#[test]
fn tables_with_a_sequence_roll_from_it() {
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = calls.clone();
    set_sequence_hook(Some(Arc::new(
        move |id: &str, roll: &mut dyn FnMut(&mut Rng)| {
            assert_eq!(id, "minecraft:entities/cow");
            seen.fetch_add(1, Ordering::Relaxed);
            roll(&mut Rng::from_state(7, 11));
            true
        },
    )));
    let ctx = LootContext {
        killed_by_player: true,
        ..Default::default()
    };
    // The same sequence state gives the same drops whatever random the caller passes.
    let a = roll_loot("entities/cow", &ctx, &mut Rng::new(1));
    let b = roll_loot("entities/cow", &ctx, &mut Rng::new(2));
    assert_eq!(a, b);
    assert_eq!(calls.load(Ordering::Relaxed), 2);
    roll_loot_seeded("entities/cow", &ctx, &mut Rng::new(3));
    assert_eq!(calls.load(Ordering::Relaxed), 2);
    set_sequence_hook(None);
    roll_loot("entities/cow", &ctx, &mut Rng::new(4));
    assert_eq!(calls.load(Ordering::Relaxed), 2);
}
