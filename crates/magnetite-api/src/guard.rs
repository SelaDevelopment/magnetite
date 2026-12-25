use std::panic::{AssertUnwindSafe, catch_unwind};

use crate::error::{Panicked, Ran};

/// Runs plugin code and gives a panic back as an error.
// The server cannot catch it because a library panics with its own copy of the standard library.
pub(crate) fn guard<T>(code: impl FnOnce() -> T) -> Ran<T> {
    catch_unwind(AssertUnwindSafe(code)).map_err(|payload| {
        let text = match payload.downcast::<String>() {
            Ok(text) => *text,
            Err(payload) => payload
                .downcast_ref::<&str>()
                .map_or_else(|| "no message".to_owned(), |text| (*text).to_owned()),
        };
        Panicked(text)
    })
}

/// A value of the plugin that the server drops. A panic of its destructor ends here.
pub(crate) struct Held<T>(Option<T>);

impl<T> Held<T> {
    pub(crate) fn new(value: T) -> Self {
        Self(Some(value))
    }

    pub(crate) fn get(&self) -> &T {
        self.0.as_ref().expect("the value was not taken")
    }

    pub(crate) fn get_mut(&mut self) -> &mut T {
        self.0.as_mut().expect("the value was not taken")
    }

    pub(crate) fn take(&mut self) -> Option<T> {
        self.0.take()
    }
}

impl<T> Drop for Held<T> {
    fn drop(&mut self) {
        let value = self.0.take();
        let _ = guard(|| drop(value));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panics_come_back_with_their_message() {
        assert_eq!(guard(|| 3), Ok(3));
        let formatted = guard(|| panic!("slot {}", 7));
        assert_eq!(formatted.map(|()| 0), Err(Panicked("slot 7".into())));
        let plain = guard(|| panic!("broken"));
        assert_eq!(plain.map(|()| 0), Err(Panicked("broken".into())));
        let other = guard(|| std::panic::panic_any(5_u8));
        assert_eq!(other.map(|()| 0), Err(Panicked("no message".into())));
    }

    #[test]
    fn a_panic_while_a_held_value_drops_stays_inside() {
        struct Broken;
        impl Drop for Broken {
            fn drop(&mut self) {
                panic!("dropped");
            }
        }
        drop(Held::new(Broken));
    }
}
