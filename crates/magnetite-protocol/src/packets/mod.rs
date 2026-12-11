pub mod config;
pub mod handshake;
pub mod login;
pub mod play;
pub mod status;

mod common;
pub use common::*;
pub use login::{CookieRequestLogin, CookieResponseLogin, CustomQuery, CustomQueryAnswer};

use crate::samples::Sample;

pub(crate) fn samples(out: &mut Vec<Sample>) {
    handshake::samples(out);
    status::samples(out);
    login::samples(out);
    config::samples(out);
    play::samples(out);
    common::samples(out);
}

/// Empty body packet.
#[macro_export]
macro_rules! empty_packet {
    ($(#[$m:meta])* $name:ident) => {
        $(#[$m])*
        #[derive(Debug, Clone, Default, PartialEq)]
        pub struct $name;
        impl $crate::Encode for $name {
            fn encode(&self, _: &mut Vec<u8>) {}
        }
        impl $crate::Decode for $name {
            fn decode(_: &mut &[u8]) -> $crate::DecodeResult<Self> { Ok(Self) }
        }
    };
}

/// Defines one body under several packet types with the same fields.
#[macro_export]
macro_rules! state_copies {
    ($doc:literal $body:tt => $($name:ident $state:ident $dir:ident $id:expr;)+) => {
        $( $crate::state_copies!(@one $doc $body $name $state $dir $id); )+
    };
    (@one $doc:literal { $($(#[$fm:meta])* $f:ident : $t:ty),* $(,)? } $name:ident $state:ident $dir:ident $id:expr) => {
        #[doc = $doc]
        #[derive(Debug, Clone, PartialEq, $crate::Encode, $crate::Decode)]
        pub struct $name {
            $( $(#[$fm])* pub $f: $t, )*
        }
        $crate::packet!($name, $state, $dir, $id);
    };
}
