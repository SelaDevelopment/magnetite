// Minecraft-free account under the Minecraft name. Not Mojang code.
package net.minecraft.server.players;

import java.util.UUID;

/** Stands in for a name with its id. */
public record NameAndId(UUID id, String name) {
}
