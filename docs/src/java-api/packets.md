# Packets in the Java API

The packet API lets plugins read, cancel, replace and send packets without NMS or Netty. Packets are named by their vanilla key, and ids come from the server's extracted protocol 779 data.

## Model

| Type | Role |
|---|---|
| ProtocolState | HANDSHAKE, STATUS, LOGIN, CONFIGURATION, PLAY |
| PacketDirection | SERVERBOUND, CLIENTBOUND |
| PacketType | state, direction, key such as minecraft:chat, numeric id |
| PacketListener | one method, onPacket(PacketEvent) |
| PacketEvent | type, player, address, payload, cancel, replace |
| PacketRegistration | handle returned by register; unregister() |
| PacketBuffers | VarInt, string and UUID helpers |

Never hard-code ids. Look types up:

```java
PacketService packets = Magnetite.server().packets();

PacketType chat = packets.type(ProtocolState.PLAY, PacketDirection.SERVERBOUND,
        Key.key("minecraft:chat")).orElseThrow();
```

## Routing and cost

- Rust decodes every frame header natively. A frame crosses into Java only if some listener registered for its type.
- A filtered listener costs nothing for other packet types.
- register(plugin, listener) without a type set hears every packet of every connection, also of server list pings. Every frame then goes through Java. Avoid it on large servers.
- The compatibility tier C Netty facade does the same. Once a plugin hooks a player's channel, that connection's frames route through Java.
- When the handlers of a player need more than 100 ms for its packets, the player gets no new movement, sounds or chunks until they catch up. Then every entity that moved gets its whole position once. Nothing else is left out.
- When ticks take more than 45 ms, players whose packets plugins read get movement only every 3 to 5 ticks, and every 6 to 20 ticks from more than two chunks away. It becomes frequent again once ticks stay below 35 ms.
- The log tells when movement becomes rarer, and warns when slow handlers hold back a tenth of it within a minute.
- Movement, sounds and other packets that go to everyone near reach the handlers on a network thread. Players near each other may get the same packet object for them.

## Threading

- Listeners run on network threads, never on the Server thread. That holds for the packets of every state. ThreadingService.context() is NETWORK there.
- Many connections dispatch at once. Listeners must be thread-safe, fast and non-blocking.
- Reading player state is fine. It returns published state.
- To change the world, schedule it, for example with player.getScheduler().

## Listening

```java
packets.register(plugin, Set.of(chat), event -> {
    String message = PacketBuffers.readString(event.payload(), 256);
    if (message.contains("forbidden")) {
        event.cancel();
        Player player = event.player();
        if (player != null) {
            player.getScheduler().run(plugin,
                    task -> player.sendMessage("Message blocked"), null);
        }
    }
});
```

## PacketEvent rules

- The event and its buffers are valid only during onPacket. Copy anything you keep.
- payload() is the body after the packet id, decrypted and decompressed. Each call returns a fresh read-only view at the body start.
- cancel() drops the packet. Later listeners still see it with isCancelled() true.
- replace(payload) swaps the body. replace(type, payload) also swaps the type within the same state and direction. Bytes are copied at the call.
- player() is null when the player is not known yet. That is so for every packet outside the play state, also when a player goes back to configuration.
- connectionId() stays the same from the handshake until the player leaves or goes back to configuration.

## Before the game

Listeners hear the handshake, status, login and configuration packets too:

```java
PacketType hello = packets.type(ProtocolState.LOGIN, PacketDirection.SERVERBOUND,
        Key.key("minecraft:hello")).orElseThrow();

packets.register(plugin, Set.of(hello), event -> {
    String name = PacketBuffers.readString(event.payload(), 16);
    getLogger().info(name + " logs in from " + event.address());
});
```

- The server still expects the packets it waits for. A login whose answer a listener drops ends after 30 seconds.
- A dropped handshake closes the connection.
- Packets that a plugin changes here are not checked against each other. To change who joins, use the login events.
- send reaches players in the game only.

## Priorities

```java
PacketRegistration reg = packets.register(plugin, Set.of(chat), EventPriority.HIGH, listener);
// later
reg.unregister();
```

- Lower priorities run first, as with Bukkit events.
- MONITOR listeners must not cancel or replace.
- Registrations are removed when the plugin disables.

## Sending

```java
PacketType heldSlot = packets.type(ProtocolState.PLAY, PacketDirection.CLIENTBOUND,
        Key.key("minecraft:set_held_slot")).orElseThrow();

ByteBuffer body = ByteBuffer.allocate(PacketBuffers.varIntSize(4));
PacketBuffers.writeVarInt(body, 4);
body.flip();

packets.send(player, heldSlot, body);
```

- send works from any thread and skips packet listeners.
- The type must be clientbound and match the player's current state.
- Bodies use the vanilla wire format of protocol 779.
- The server keeps control of a player's protocol state, so packets such as minecraft:start_configuration are refused with IllegalArgumentException.

## Registry numbers

Packets carry registry entries as numbers. registryKey names them:

```java
packets.register(plugin, Set.of(sound), event -> {
    // Zero means the sound is written out in the packet.
    int id = PacketBuffers.readVarInt(event.payload()) - 1;
    Optional<Key> name = packets.registryKey(Key.key("minecraft:sound_event"), id);
});
```
