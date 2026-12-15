// Entities plugins may change before they join a world.

use crate::entity::Entity;
use crate::projectile_hooks::Named;
use std::convert::Infallible;
use std::sync::OnceLock;

/// An entity that has not joined a world.
pub type Fresh = Entity<Infallible>;

/// Shows entities to plugins while the closure asks about them. Returns the ones that still wait.
pub type Shower = fn(Option<u8>, Vec<Fresh>, &mut dyn FnMut(&[Named<'static>])) -> Vec<Fresh>;

static SHOWER: OnceLock<Shower> = OnceLock::new();

/// Installs the host side. The first call wins.
pub fn set_shower(show: Shower) {
    let _ = SHOWER.set(show);
}

/// Lets plugins change entities while they are asked about them. Removed ones are left out.
pub fn show_all<R>(
    dim: Option<u8>,
    list: Vec<Fresh>,
    ask: impl FnOnce(&[Named<'static>]) -> R,
) -> (Vec<Fresh>, Option<R>) {
    let Some(show) = SHOWER.get() else {
        let names: Vec<_> = list.iter().map(Named::of).collect();
        let r = ask(&names);
        return (list, Some(r));
    };
    let mut ask = Some(ask);
    let mut out = None;
    let left = show(dim, list, &mut |names| {
        out = ask.take().map(|f| f(names));
    });
    (left, out)
}

/// Lets plugins change one entity while they are asked about it. None when one removed it.
pub fn show<R>(
    dim: Option<u8>,
    e: Fresh,
    ask: impl FnOnce(Named<'static>) -> R,
) -> Option<(Fresh, R)> {
    let (mut left, r) = show_all(dim, vec![e], |names| names.first().copied().map(ask));
    Some((left.pop()?, r??))
}
