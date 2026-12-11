// Minecraft-free server object under the Minecraft name, used only without Mojang's server jar. Not Mojang code.
package net.minecraft.server.dedicated;

import net.minecraft.server.MinecraftServer;
import org.bukkit.craftbukkit.CraftServer;

/** The dedicated server object CraftServer hands out. */
public class DedicatedServer extends MinecraftServer {

    /** Makes the server object. */
    public DedicatedServer(CraftServer server) {
        super(server);
    }

    /** Tells that this is a dedicated server. */
    public boolean isDedicatedServer() {
        return true;
    }
}
