package dev.magnetite.bridge.plugin;

import dev.magnetite.bridge.registry.OldNames;
import java.util.Arrays;
import org.bukkit.DyeColor;
import org.bukkit.Material;
import org.bukkit.Particle;
import org.bukkit.entity.EntityType;
import org.bukkit.inventory.ItemFlag;
import org.bukkit.loot.LootTables;
import org.bukkit.potion.PotionType;
import org.jspecify.annotations.Nullable;

/** Finds constants for plugins that may use their older names. */
@SuppressWarnings("deprecation")
public final class OldConstants {

    private static final Material[] MATERIALS =
            Arrays.stream(Material.values()).filter(material -> !material.isLegacy()).toArray(Material[]::new);

    private OldConstants() {
    }

    /** Returns every material but the numbered ones of old versions. */
    public static Material[] materials() {
        return MATERIALS.clone();
    }

    /** Returns the constant of any enum. */
    public static <E extends Enum<E>> E any(Class<E> type, String name) {
        return Enum.valueOf(type, OldNames.of(type, name));
    }

    /** Returns a material. */
    public static Material material(String name) {
        return any(Material.class, name);
    }

    /** Returns the material with a name. */
    public static @Nullable Material getMaterial(@Nullable String name) {
        return name == null ? null : Material.getMaterial(OldNames.of(Material.class, name));
    }

    /** Returns the material that fits a name. */
    public static @Nullable Material matchMaterial(String name) {
        Material found = Material.matchMaterial(name);
        return found == null ? Material.matchMaterial(OldNames.of(Material.class, name)) : found;
    }

    /** Returns an entity type. */
    public static EntityType entityType(String name) {
        return any(EntityType.class, name);
    }

    /** Returns the entity type with a key. */
    public static @Nullable EntityType entityTypeFromName(@Nullable String name) {
        return EntityType.fromName(name == null ? null : OldNames.of(EntityType.class, name));
    }

    /** Returns a particle. */
    public static Particle particle(String name) {
        return any(Particle.class, name);
    }

    /** Returns a potion type. */
    public static PotionType potionType(String name) {
        return any(PotionType.class, name);
    }

    /** Returns an item flag. */
    public static ItemFlag itemFlag(String name) {
        return any(ItemFlag.class, name);
    }

    /** Returns a dye color. */
    public static DyeColor dyeColor(String name) {
        return any(DyeColor.class, name);
    }

    /** Returns a loot table. */
    public static LootTables lootTable(String name) {
        return any(LootTables.class, name);
    }
}
