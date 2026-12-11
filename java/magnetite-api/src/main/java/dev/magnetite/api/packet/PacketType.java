package dev.magnetite.api.packet;

import net.kyori.adventure.key.Key;

/** One packet kind of the protocol the server speaks. Look types up by the packet service, never hard code ids. */
public record PacketType(ProtocolState state, PacketDirection direction, Key key, int id) {
}
