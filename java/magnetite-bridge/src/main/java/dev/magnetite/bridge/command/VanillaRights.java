package dev.magnetite.bridge.command;

import org.bukkit.permissions.Permissible;

/** What the minecraft permissions of a player allow in the game. */
public final class VanillaRights {
    // In the order of the bits Rust reads.
    private static final String[] PERMISSIONS = {
        "minecraft.command.selector",
        "minecraft.commandblock",
        "minecraft.debugstick",
        "minecraft.debugstick.always",
        "minecraft.nbt.place",
        "minecraft.nbt.copy",
        "minecraft.admin.command_feedback",
        "minecraft.command.gamerule",
        "minecraft.command.gamemode",
    };

    private VanillaRights() {
    }

    /** One bit for each permission after the bit that tells they are known. */
    public static int of(Permissible player) {
        int rights = 1;
        for (int i = 0; i < PERMISSIONS.length; i++) {
            if (player.hasPermission(PERMISSIONS[i])) {
                rights |= 2 << i;
            }
        }
        return rights;
    }
}
