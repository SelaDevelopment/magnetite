// Magnetite class under the CraftBukkit name plugins look up. Not Paper or Mojang code.
package org.bukkit.craftbukkit.util;

import net.minecraft.world.entity.MobCategory;
import org.bukkit.entity.SpawnCategory;

/** Spawn category conversions under their CraftBukkit name. */
public final class CraftSpawnCategory {

    private CraftSpawnCategory() {
    }

    /** Tells whether worlds limit the spawns of a category. */
    public static boolean isValidForLimits(SpawnCategory category) {
        return category != SpawnCategory.MISC;
    }

    /** Returns the Bukkit category of a Minecraft one. */
    public static SpawnCategory toBukkit(MobCategory minecraft) {
        return switch (minecraft) {
            case MONSTER -> SpawnCategory.MONSTER;
            case CREATURE -> SpawnCategory.ANIMAL;
            case AMBIENT -> SpawnCategory.AMBIENT;
            case AXOLOTLS -> SpawnCategory.AXOLOTL;
            case WATER_CREATURE -> SpawnCategory.WATER_ANIMAL;
            case WATER_AMBIENT -> SpawnCategory.WATER_AMBIENT;
            case UNDERGROUND_WATER_CREATURE -> SpawnCategory.WATER_UNDERGROUND_CREATURE;
            case MISC -> SpawnCategory.MISC;
        };
    }

    /** Returns the Minecraft category of a Bukkit one. */
    public static MobCategory toNMS(SpawnCategory bukkit) {
        for (MobCategory category : MobCategory.values()) {
            if (toBukkit(category) == bukkit) {
                return category;
            }
        }
        throw new IllegalArgumentException("Minecraft has no category " + bukkit);
    }
}
