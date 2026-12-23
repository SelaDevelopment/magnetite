// Magnetite class under the CraftBukkit name plugins look up. Not Paper or Mojang code.
package org.bukkit.craftbukkit.inventory;

import dev.magnetite.bridge.vanilla.Holders;
import dev.magnetite.bridge.vanilla.Keys;
import net.minecraft.core.Holder;
import net.minecraft.core.registries.BuiltInRegistries;
import org.bukkit.Registry;
import org.bukkit.inventory.MenuType;

/** Menu type conversions under their CraftBukkit name. */
public final class CraftMenuType {

    private CraftMenuType() {
    }

    /** Returns the Bukkit type of a Minecraft one. */
    public static MenuType minecraftToBukkit(net.minecraft.world.inventory.MenuType<?> minecraft) {
        return Registry.MENU.getOrThrow(Keys.of(BuiltInRegistries.MENU, minecraft));
    }

    /** Returns the Bukkit type of a registry holder. */
    public static MenuType minecraftHolderToBukkit(Holder<net.minecraft.world.inventory.MenuType<?>> minecraft) {
        return Holders.bukkit(minecraft, MenuType.class);
    }

    /** Returns the Minecraft type of a Bukkit one. */
    public static net.minecraft.world.inventory.MenuType<?> bukkitToMinecraft(MenuType bukkit) {
        return Keys.find(BuiltInRegistries.MENU, bukkit.getKey());
    }
}
