use crate::{Decode, Direction, Packet, State, read_varint};
use std::fmt::Debug;

/// One encoded sample packet, checked against vanilla codecs by the oracle.
#[derive(Debug, Clone)]
pub struct Sample {
    /// Unique name.
    pub name: String,
    /// Protocol state.
    pub state: State,
    pub direction: Direction,
    /// Packet id followed by the body.
    pub bytes: Vec<u8>,
}

/// Adds a typed sample after checking that decoding and encoding again gives the same bytes.
pub fn add<P: Packet + Debug>(out: &mut Vec<Sample>, name: &str, p: P) {
    let bytes = p.to_bytes();
    let mut r = bytes.as_slice();
    assert_eq!(read_varint(&mut r).unwrap(), P::ID, "{name} id");
    let back =
        crate::decode_exact::<P>(r).unwrap_or_else(|e| panic!("{name} does not decode back: {e}"));
    assert_eq!(
        back.to_bytes(),
        bytes,
        "{name} encodes differently after decoding {back:?}"
    );
    out.push(Sample {
        name: name.into(),
        state: P::STATE,
        direction: P::DIRECTION,
        bytes,
    });
}

/// Adds pre-encoded bytes for packets without a single typed form.
pub fn add_raw(
    out: &mut Vec<Sample>,
    name: &str,
    state: State,
    direction: Direction,
    bytes: Vec<u8>,
) {
    out.push(Sample {
        name: name.into(),
        state,
        direction,
        bytes,
    });
}

/// Every sample from every packet module.
pub fn all() -> Vec<Sample> {
    let mut out = Vec::new();
    crate::packets::samples(&mut out);
    let mut names: Vec<&str> = out.iter().map(|s| s.name.as_str()).collect();
    names.sort_unstable();
    for w in names.windows(2) {
        assert_ne!(w[0], w[1], "duplicate sample name");
    }
    out
}

/// Lower case name used in sample files.
pub fn state_name(s: State) -> &'static str {
    match s {
        State::Handshake => "handshake",
        State::Status => "status",
        State::Login => "login",
        State::Configuration => "configuration",
        State::Play => "play",
    }
}

/// Lower case name used in sample files.
pub fn direction_name(d: Direction) -> &'static str {
    match d {
        Direction::Clientbound => "clientbound",
        Direction::Serverbound => "serverbound",
    }
}

/// Checks that a value decodes and encodes back to the same bytes.
pub fn roundtrip<T: Decode + crate::Encode + Debug>(v: &T) {
    let mut w = Vec::new();
    v.encode(&mut w);
    let back: T = crate::decode_exact(&w).expect("decodes");
    let mut again = Vec::new();
    back.encode(&mut again);
    assert_eq!(again, w, "{back:?}");
}
