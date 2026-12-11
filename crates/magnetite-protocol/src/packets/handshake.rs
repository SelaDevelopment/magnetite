use crate::{Decode, Encode, packet};
use magnetite_data::packets::handshake::serverbound as sb;

/// Client intention, the first packet.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct Intention {
    /// Client protocol version.
    #[mc(varint)]
    pub protocol: i32,
    /// Host the client typed.
    #[mc(max = 255)]
    pub host: String,
    /// Port the client typed.
    pub port: u16,
    /// 1 status, 2 login, 3 transfer.
    #[mc(varint)]
    pub intent: i32,
}
packet!(Intention, Handshake, Serverbound, sb::INTENTION);

pub(crate) fn samples(out: &mut Vec<crate::samples::Sample>) {
    crate::samples::add(
        out,
        "handshake/intention",
        Intention {
            protocol: 777,
            host: "localhost".into(),
            port: 25565,
            intent: 2,
        },
    );
}
