package org.bukkit.craftbukkit.command;

import dev.magnetite.bridge.vanilla.SenderSource;
import net.minecraft.commands.CommandSourceStack;
import org.bukkit.command.CommandSender;

/** Converts Bukkit senders to Minecraft command sources, under the CraftBukkit name. */
public final class VanillaCommandWrapper {

    private VanillaCommandWrapper() {
    }

    /** Returns the command source of a sender. */
    public static CommandSourceStack getListener(CommandSender sender) {
        return SenderSource.stack(sender);
    }
}
