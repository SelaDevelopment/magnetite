// Lets plugin code change an entity while it is asked about it.

use crate::entity::Entity;
use std::any::type_name;
use std::cell::Cell;
use std::ptr::NonNull;
use std::sync::OnceLock;

/// An entity lent to the host without the type of its player data.
pub struct Loan {
    at: NonNull<()>,
    player: &'static str,
}

impl Loan {
    /// The entity when its player data has this type. Only valid until the loan ends.
    pub fn entity<P>(&self) -> Option<NonNull<Entity<P>>> {
        (self.player == type_name::<P>()).then(|| self.at.cast())
    }
}

/// Keeps an entity where plugin calls find it while the closure runs.
pub type Lender = fn(i32, Loan, &mut dyn FnMut());

static LENDER: OnceLock<Lender> = OnceLock::new();

thread_local! {
    // The entity of no world that is changing.
    static APART: Cell<Option<i32>> = const { Cell::new(None) };
}

/// Runs a change of an entity that is in no world yet.
pub fn apart<R>(id: i32, change: impl FnOnce() -> R) -> R {
    struct Back(Option<i32>);
    impl Drop for Back {
        fn drop(&mut self) {
            APART.set(self.0);
        }
    }
    let _back = Back(APART.replace(Some(id)));
    change()
}

/// True while an entity changes before any world has it.
pub(crate) fn is_apart(id: i32) -> bool {
    APART.get() == Some(id)
}

/// Installs the host side. The first call wins.
pub fn set_lender(lender: Lender) {
    let _ = LENDER.set(lender);
}

/// Lets plugin calls change an entity while the closure asks plugins about it.
pub fn lend<P, R>(e: &mut Entity<P>, ask: impl FnOnce() -> R) -> R {
    let Some(lender) = LENDER.get() else {
        return ask();
    };
    let loan = Loan {
        at: NonNull::from(&mut *e).cast(),
        player: type_name::<P>(),
    };
    let mut ask = Some(ask);
    let mut out = None;
    lender(e.id, loan, &mut || out = ask.take().map(|f| f()));
    match (out, ask) {
        (Some(r), _) => r,
        (None, Some(ask)) => ask(),
        (None, None) => unreachable!("the closure ran without a result"),
    }
}
