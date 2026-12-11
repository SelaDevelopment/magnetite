extern crate self as magnetite_protocol;

mod codec;
pub mod crypto;
pub mod frame;
pub mod packets;
pub mod samples;
pub mod types;

pub use codec::*;
pub use magnetite_data::version::{PROTOCOL_VERSION, VERSION_NAME};
pub use magnetite_protocol_derive::{Decode, Encode};

/// Connection state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum State {
    /// First packet only.
    Handshake,
    /// Server list ping.
    Status,
    /// Authentication.
    Login,
    /// Registry and feature sync.
    Configuration,
    /// In game.
    Play,
}

/// Packet direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Direction {
    /// Server to client.
    Clientbound,
    /// Client to server.
    Serverbound,
}

/// A packet with a fixed id in one state and direction.
pub trait Packet: Encode + Decode {
    /// Packet id.
    const ID: i32;
    /// State it belongs to.
    const STATE: State;
    const DIRECTION: Direction;

    /// Encodes id and body.
    fn to_bytes(&self) -> Vec<u8> {
        let mut v = Vec::with_capacity(64);
        write_varint(&mut v, Self::ID);
        self.encode(&mut v);
        v
    }
}

/// Implements Packet for a type.
#[macro_export]
macro_rules! packet {
    ($ty:ty, $state:ident, $dir:ident, $id:expr) => {
        impl $crate::Packet for $ty {
            const ID: i32 = $id;
            const STATE: $crate::State = $crate::State::$state;
            const DIRECTION: $crate::Direction = $crate::Direction::$dir;
        }
    };
}
