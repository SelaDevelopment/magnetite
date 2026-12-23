package dev.magnetite.bridge.vanilla;

import dev.magnetite.bridge.entity.Statistics;
import it.unimi.dsi.fastutil.objects.Object2IntMap;
import it.unimi.dsi.fastutil.objects.Object2IntOpenHashMap;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.network.protocol.game.ClientboundAwardStatsPacket;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.stats.ServerStatsCounter;
import net.minecraft.stats.Stat;
import net.minecraft.stats.StatType;
import net.minecraft.stats.Stats;
import net.minecraft.world.entity.player.Player;
import org.bukkit.craftbukkit.entity.CraftPlayer;

/** The statistics of an online player that Rust keeps. */
final class LiveStats extends ServerStatsCounter {

    private Statistics.Target target;

    // Never runs.
    private LiveStats() {
        super(null, null);
        throw new IllegalStateException();
    }

    /** Makes the statistics of a player. */
    static LiveStats of(CraftPlayer player) {
        LiveStats made = Players.allocate(LiveStats.class);
        made.target = new Statistics.Target(player.getEntityId(), player.getUniqueId());
        return made;
    }

    private static String type(StatType<?> type) {
        return String.valueOf(BuiltInRegistries.STAT_TYPE.getKey(type));
    }

    private static <T> String value(StatType<T> type, T value) {
        return String.valueOf(type.getRegistry().getKey(value));
    }

    private static <T> String value(Stat<T> stat) {
        return value(stat.getType(), stat.getValue());
    }

    @Override
    public int getValue(Stat<?> stat) {
        return Statistics.get(target, type(stat.getType()), value(stat));
    }

    @Override
    public <T> int getValue(StatType<T> type, T value) {
        return Statistics.get(target, type(type), value(type, value));
    }

    @Override
    public void setValue(Player player, Stat<?> stat, int count) {
        Statistics.set(target, type(stat.getType()), value(stat), Math.max(count, 0));
    }

    @Override
    public void increment(Player player, Stat<?> stat, int count) {
        setValue(player, stat, (int) Math.min((long) getValue(stat) + count, Integer.MAX_VALUE));
    }

    @Override
    public void save() {
        // Rust saves the statistics.
    }

    @Override
    public void markAllDirty() {
        // Every read is fresh.
    }

    @Override
    public void sendStats(ServerPlayer player) {
        Object2IntMap<Stat<?>> all = new Object2IntOpenHashMap<>();
        for (Stat<?> stat : Stats.CUSTOM) {
            all.put(stat, getValue(stat));
        }
        player.connection.send(new ClientboundAwardStatsPacket(all));
    }
}
