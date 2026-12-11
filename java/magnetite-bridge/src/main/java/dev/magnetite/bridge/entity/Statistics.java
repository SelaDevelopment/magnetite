package dev.magnetite.bridge.entity;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import java.util.Locale;
import java.util.Map;
import java.util.UUID;
import org.bukkit.Material;
import org.bukkit.Statistic;
import org.bukkit.entity.EntityType;
import org.jspecify.annotations.Nullable;

/** Bukkit statistics through the statistic host call, offline players use their stats file. */
public final class Statistics {

    private static final int GET = 0;
    private static final int SET = 1;

    // Custom statistics whose Bukkit name differs from the vanilla stat id.
    private static final Map<Statistic, String> RENAMED = Map.ofEntries(
            Map.entry(Statistic.ARMOR_CLEANED, "clean_armor"),
            Map.entry(Statistic.BANNER_CLEANED, "clean_banner"),
            Map.entry(Statistic.DROP_COUNT, "drop"),
            Map.entry(Statistic.CAKE_SLICES_EATEN, "eat_cake_slice"),
            Map.entry(Statistic.ITEM_ENCHANTED, "enchant_item"),
            Map.entry(Statistic.CAULDRON_FILLED, "fill_cauldron"),
            Map.entry(Statistic.DISPENSER_INSPECTED, "inspect_dispenser"),
            Map.entry(Statistic.DROPPER_INSPECTED, "inspect_dropper"),
            Map.entry(Statistic.HOPPER_INSPECTED, "inspect_hopper"),
            Map.entry(Statistic.BEACON_INTERACTION, "interact_with_beacon"),
            Map.entry(Statistic.BREWINGSTAND_INTERACTION, "interact_with_brewingstand"),
            Map.entry(Statistic.CRAFTING_TABLE_INTERACTION, "interact_with_crafting_table"),
            Map.entry(Statistic.FURNACE_INTERACTION, "interact_with_furnace"),
            Map.entry(Statistic.CHEST_OPENED, "open_chest"),
            Map.entry(Statistic.ENDERCHEST_OPENED, "open_enderchest"),
            Map.entry(Statistic.SHULKER_BOX_OPENED, "open_shulker_box"),
            Map.entry(Statistic.NOTEBLOCK_PLAYED, "play_noteblock"),
            Map.entry(Statistic.RECORD_PLAYED, "play_record"),
            Map.entry(Statistic.PLAY_ONE_MINUTE, "play_time"),
            Map.entry(Statistic.FLOWER_POTTED, "pot_flower"),
            Map.entry(Statistic.TRAPPED_CHEST_TRIGGERED, "trigger_trapped_chest"),
            Map.entry(Statistic.NOTEBLOCK_TUNED, "tune_noteblock"),
            Map.entry(Statistic.CAULDRON_USED, "use_cauldron"));

    // Typed statistics and the vanilla stat type they count in.
    private static final Map<Statistic, String> TYPES = Map.of(
            Statistic.MINE_BLOCK, "minecraft:mined",
            Statistic.BREAK_ITEM, "minecraft:broken",
            Statistic.CRAFT_ITEM, "minecraft:crafted",
            Statistic.USE_ITEM, "minecraft:used",
            Statistic.PICKUP, "minecraft:picked_up",
            Statistic.DROP, "minecraft:dropped",
            Statistic.KILL_ENTITY, "minecraft:killed",
            Statistic.ENTITY_KILLED_BY, "minecraft:killed_by");

    private Statistics() {
    }

    /** The vanilla custom stat id of an untyped statistic, such as minecraft jump. */
    public static String customId(Statistic stat) {
        String name = RENAMED.get(stat);
        return "minecraft:" + (name != null ? name : stat.name().toLowerCase(Locale.ROOT));
    }

    /** Who the call is about, an online entity id or an offline uuid. */
    public record Target(int id, @Nullable UUID uuid) {

        void write(Wire.Writer w) {
            if (id >= 0 || uuid == null) {
                w.i32(0).i32(id);
            } else {
                w.i32(1).i64(uuid.getMostSignificantBits()).i64(uuid.getLeastSignificantBits());
            }
        }
    }

    private static String[] key(Statistic stat, @Nullable Material material, @Nullable EntityType entity) {
        switch (stat.getType()) {
            case UNTYPED -> {
                if (material != null || entity != null) {
                    throw new IllegalArgumentException("Must not supply a qualifier for " + stat);
                }
                return new String[] {"minecraft:custom", customId(stat)};
            }
            case ENTITY -> {
                if (entity == null) {
                    throw new IllegalArgumentException("EntityType cannot be null");
                }
                if (!entity.isAlive() && entity != EntityType.PLAYER) {
                    throw new IllegalArgumentException("The supplied EntityType " + entity + " is not alive");
                }
                return new String[] {TYPES.get(stat), entity.getKey().toString()};
            }
            case BLOCK -> {
                if (material == null) {
                    throw new IllegalArgumentException("Material cannot be null");
                }
                if (!material.isBlock()) {
                    throw new IllegalArgumentException("Material " + material + " must be a block");
                }
                return new String[] {TYPES.get(stat), material.getKey().toString()};
            }
            default -> {
                if (material == null) {
                    throw new IllegalArgumentException("Material cannot be null");
                }
                if (!material.isItem()) {
                    throw new IllegalArgumentException("Material " + material + " must be an item");
                }
                return new String[] {TYPES.get(stat), material.getKey().toString()};
            }
        }
    }

    private static Wire.Writer request(int op, Target who, String[] key) {
        Wire.Writer w = new Wire.Writer().i32(op);
        who.write(w);
        return w.text(key[0]).text(key[1]);
    }

    /** Reads a statistic, zero when it cannot be read now. */
    public static int get(Target who, Statistic stat, @Nullable Material material, @Nullable EntityType entity) {
        String[] key = key(stat, material, entity);
        HostCall.Result r = HostCall.call(HostCall.STATISTIC, 0, request(GET, who, key).toBytes());
        return r.ok() ? r.reader().i32() : 0;
    }

    /** Sets a statistic. */
    public static void set(Target who, Statistic stat, @Nullable Material material, @Nullable EntityType entity,
            int value) {
        if (value < 0) {
            throw new IllegalArgumentException("Value must be greater than or equal to 0");
        }
        String[] key = key(stat, material, entity);
        HostCall.call(HostCall.STATISTIC, 0, request(SET, who, key).i32(value).toBytes());
    }

    /** Adds to a statistic. */
    public static void add(Target who, Statistic stat, @Nullable Material material, @Nullable EntityType entity,
            int amount) {
        if (amount <= 0) {
            throw new IllegalArgumentException("Amount must be greater than 0");
        }
        set(who, stat, material, entity, get(who, stat, material, entity) + amount);
    }

    /** Takes from a statistic. */
    public static void take(Target who, Statistic stat, @Nullable Material material, @Nullable EntityType entity,
            int amount) {
        if (amount <= 0) {
            throw new IllegalArgumentException("Amount must be greater than 0");
        }
        set(who, stat, material, entity, get(who, stat, material, entity) - amount);
    }
}
