# Packets in Rust plugins

Raw packet hooks for protocol work that the typed API does not cover.

## Listening

```rust
use magnetite_api::packet::{ConnectionState, PacketFilter, PacketEvent, read_varint};
use magnetite_api::prelude::*;

fn hook(ctx: &PluginContext, chat_id: i32) -> Result<()> {
    let filter = PacketFilter::serverbound(ConnectionState::Play).ids([chat_id]);
    ctx.listen_packets(filter, |event: &mut PacketEvent<'_>| {
        if event.payload().len() > 1024 {
            event.cancel();
        }
        let _first_field = read_varint(event.payload());
    })?;
    Ok(())
}
```

- A PacketEvent holds the connection, the player once in play, direction, state, packet id and payload.
- The payload is the encoded fields after the packet id, already decrypted and decompressed.
- cancel drops the packet. replace sends a RawPacket in its place.

## Threads

- Listeners run on **network threads**, never on a tile or the Server thread.
- They must not block.
- Reads use published state. Writes are deferred to P5.

## Filters

| Constructor | Matches |
|---|---|
| PacketFilter::all | Every packet. Costly, since shared broadcast packets must be copied per connection. |
| PacketFilter::serverbound | Serverbound packets in one state |
| PacketFilter::clientbound | Clientbound packets in one state |
| ids | Narrows to the given packet ids |

Only matching packets reach the plugin. Unhooked connections keep the shared encode-once path.

## Packet ids

Ids change between versions. Look them up by protocol name instead of hard-coding them:

```rust
use magnetite_api::packet::{ConnectionState, PacketDirection};
use magnetite_api::prelude::*;

fn chat_id(server: &dyn Server) -> Option<i32> {
    server.packets().packet_id(ConnectionState::Play, PacketDirection::Serverbound, &Key::minecraft("chat"))
}
```

## Sending

- Player::send_raw_packet sends a play packet to one player.
- PacketHooks::send sends to any connection by ConnectionId.
- read_varint and write_varint handle the protocol VarInt encoding.

## Tier C

Java plugins built on Netty, use a per-player Channel facade instead. See [Compatibility](../plugins/compatibility.md).
