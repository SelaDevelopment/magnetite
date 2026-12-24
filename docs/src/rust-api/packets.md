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
- cancel drops the packet, also when a listener replaced it. replace sends a RawPacket in its place, which may be of another type.
- Only packets of the play state reach listeners. Registering a filter of another state fails with Error::Unsupported.
- Listeners are removed when their plugin is disabled. unregister on the registration removes one earlier.

## Threads

- Serverbound listeners run on **network threads**. Clientbound listeners run on the thread that sends the packet, which can be a tile worker or the Server thread.
- They must not block.
- Entity and player reads use published state, and block reads can fail with Error::WrongContext. Writes are deferred.

## Filters

| Constructor | Matches |
|---|---|
| PacketFilter::all | Every play packet. Costly, since shared broadcast packets must be copied per connection. |
| PacketFilter::serverbound | Serverbound packets. The state must be Play |
| PacketFilter::clientbound | Clientbound packets. The state must be Play |
| ids | Narrows to the given packet ids |

Only matching packets reach the plugin. While any clientbound listener is registered, every connection gets its packets one by one instead of in shared batches.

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
- PacketHooks::send sends a play packet to a player in the game by ConnectionId.
- read_varint and write_varint handle the protocol VarInt encoding.

## Tier C

Java plugins built on Netty, use a per-player Channel facade instead. See [Compatibility](../plugins/compatibility.md).
