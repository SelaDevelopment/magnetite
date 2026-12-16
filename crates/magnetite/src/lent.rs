// Entities plugin calls may change while an event about them runs.

use crate::game::GameEntity;
use magnetite_entity::Loan;
use std::cell::RefCell;
use std::ptr::NonNull;

/// The entities lent on one thread.
#[derive(Default)]
pub(crate) struct Lent(Vec<(i32, NonNull<GameEntity>)>);

// Safe because the thread that lent the entities waits while another one uses them.
unsafe impl Send for Lent {}

thread_local! {
    static LENT: RefCell<Lent> = const { RefCell::new(Lent(Vec::new())) };
}

/// Lets the entity crate lend to plugin calls.
pub(crate) fn init() {
    magnetite_entity::set_lender(|id, loan: Loan, ask| match loan.entity() {
        Some(e) => hold(id, e, ask),
        None => ask(),
    });
}

// The pointer comes from a borrow that lasts until the closure ends.
fn hold<R>(id: i32, e: NonNull<GameEntity>, ask: impl FnOnce() -> R) -> R {
    struct Back;
    impl Drop for Back {
        fn drop(&mut self) {
            LENT.with_borrow_mut(|l| l.0.pop());
        }
    }
    LENT.with_borrow_mut(|l| l.0.push((id, e)));
    let _back = Back;
    ask()
}

/// Runs a closure on a lent entity. None when nobody lent it.
pub(crate) fn with<R>(id: i32, f: impl FnOnce(&mut GameEntity) -> R) -> Option<R> {
    // Out of the list so the closure is the only user.
    struct Back(Option<(usize, NonNull<GameEntity>)>, i32);
    impl Drop for Back {
        fn drop(&mut self) {
            if let Some((at, e)) = self.0 {
                LENT.with_borrow_mut(|l| l.0.insert(at, (self.1, e)));
            }
        }
    }
    let found = LENT.with_borrow_mut(|l| {
        let at = l.0.iter().rposition(|(of, _)| *of == id)?;
        Some((at, l.0.remove(at).1))
    });
    let back = Back(found, id);
    let (_, mut e) = back.0?;
    // Safe because the lender waits and nothing else finds the entity now.
    Some(f(unsafe { e.as_mut() }))
}

/// Takes what this thread lent so another one may use it.
pub(crate) fn take() -> Lent {
    LENT.take()
}

/// Runs a closure with the entities another thread lent. Gives them back after it.
pub(crate) fn carry<R>(lent: &mut Lent, f: impl FnOnce() -> R) -> R {
    struct Swap<'a>(&'a mut Lent);
    impl Drop for Swap<'_> {
        fn drop(&mut self) {
            LENT.with_borrow_mut(|l| std::mem::swap(l, self.0));
        }
    }
    LENT.with_borrow_mut(|l| std::mem::swap(l, lent));
    let _swap = Swap(lent);
    f()
}

/// Puts back what take returned.
pub(crate) fn restore(lent: Lent) {
    LENT.set(lent);
}

#[cfg(test)]
mod tests {
    use super::*;
    use magnetite_entity::lend;

    fn cow(id: i32) -> GameEntity {
        init();
        let kind = magnetite_data::entities::by_name("minecraft:cow").expect("cow");
        let at = magnetite_entity::Vec3::new(0.5, 64.0, 0.5);
        let mob = magnetite_entity::new_mob(id, kind, at, magnetite_entity::Rng::new(3));
        magnetite_entity::spawned(mob.expect("mob"))
    }

    #[test]
    fn a_lent_entity_is_found_until_the_event_ends() {
        let mut e = cow(7);
        assert!(with(7, |_| ()).is_none());
        let seen = lend(&mut e, || {
            with(7, |e| e.yaw = 45.0);
            // Nobody finds it twice at the same time.
            with(7, |_| with(7, |_| ()).is_none())
        });
        assert_eq!((seen, e.yaw), (Some(true), 45.0));
        assert!(with(7, |_| ()).is_none());
    }

    #[test]
    fn another_thread_uses_what_this_one_lent() {
        let mut e = cow(7);
        lend(&mut e, || {
            let mut lent = take();
            std::thread::scope(|s| {
                s.spawn(|| carry(&mut lent, || with(7, |e| e.pitch = 10.0)));
            });
            restore(lent);
            assert!(with(7, |_| ()).is_some());
        });
        assert_eq!(e.pitch, 10.0);
    }
}
