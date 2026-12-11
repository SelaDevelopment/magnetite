// Magnetite's own server object under the Minecraft name, ahead of Mojang's jar. Not Mojang code.
package net.minecraft.server.dedicated;

import net.minecraft.server.MinecraftServer;
import org.bukkit.craftbukkit.CraftServer;

/** The concrete server object, held by the console field of the Bukkit server. */
public class DedicatedServer extends MinecraftServer {

    /** Creates the server object. */
    public DedicatedServer(CraftServer server) {
        super(server);
    }

    /** Tells whether this is a dedicated server. */
    public boolean isDedicatedServer() {
        return true;
    }
}
