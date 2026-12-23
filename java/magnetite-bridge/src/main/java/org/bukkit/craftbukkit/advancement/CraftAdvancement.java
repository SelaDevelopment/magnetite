// Magnetite class under the CraftBukkit name plugins look up. Not Paper or Mojang code.
package org.bukkit.craftbukkit.advancement;

import net.minecraft.advancements.AdvancementHolder;
import net.minecraft.server.MinecraftServer;
import org.bukkit.advancement.Advancement;
import org.bukkit.craftbukkit.util.CraftNamespacedKey;

/** An advancement with a Minecraft side. */
public abstract class CraftAdvancement implements Advancement {

    /** Creates the advancement. */
    protected CraftAdvancement() {
    }

    /** Returns the Minecraft advancement. Only the ones of Mojang's jar have one. */
    public AdvancementHolder getHandle() {
        AdvancementHolder found = MinecraftServer.getServer().getAdvancements()
                .get(CraftNamespacedKey.toMinecraft(getKey()));
        if (found == null) {
            throw new IllegalStateException("The advancement " + getKey() + " comes from a data pack");
        }
        return found;
    }
}
