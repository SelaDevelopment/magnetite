// Magnetite class under the CraftBukkit name plugins look up. Not Paper or Mojang code.
package org.bukkit.craftbukkit.map;

import net.minecraft.core.Holder;
import net.minecraft.core.registries.Registries;
import net.minecraft.world.level.saveddata.maps.MapDecorationType;
import org.bukkit.Registry;
import org.bukkit.craftbukkit.CraftRegistry;
import org.bukkit.craftbukkit.util.CraftNamespacedKey;
import org.bukkit.map.MapCursor;

/** Converts the marks on maps. */
public final class CraftMapCursor {

    private CraftMapCursor() {
    }

    /** Converts the kinds of marks. */
    public static final class CraftType {

        private CraftType() {
        }

        /** Returns the Bukkit kind of a Minecraft mark. */
        public static MapCursor.Type minecraftHolderToBukkit(Holder<MapDecorationType> type) {
            return Registry.MAP_DECORATION_TYPE.getOrThrow(
                    CraftNamespacedKey.fromMinecraft(type.unwrapKey().orElseThrow().identifier()));
        }

        /** Returns the Minecraft kind of a Bukkit mark. */
        public static Holder<MapDecorationType> bukkitToMinecraftHolder(MapCursor.Type type) {
            return CraftRegistry.getMinecraftRegistry().lookupOrThrow(Registries.MAP_DECORATION_TYPE)
                    .get(CraftNamespacedKey.toMinecraft(type.getKey())).orElseThrow();
        }
    }
}
