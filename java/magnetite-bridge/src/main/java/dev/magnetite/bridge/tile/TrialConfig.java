package dev.magnetite.bridge.tile;

import com.google.common.base.Preconditions;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.nbt.Nbt;
import java.util.ArrayList;
import java.util.Collection;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import org.bukkit.block.spawner.SpawnRule;
import org.bukkit.block.spawner.SpawnerEntry;
import org.bukkit.entity.EntitySnapshot;
import org.bukkit.entity.EntityType;
import org.bukkit.loot.LootTable;
import org.bukkit.spawner.TrialSpawnerConfiguration;
import org.jspecify.annotations.Nullable;

/** One of the two configs of a trial spawner, written into the spawner itself once it changes. */
final class TrialConfig implements TrialSpawnerConfiguration {

    private static final String NEXT = "spawn_data";
    private static final String POTENTIALS = "spawn_potentials";
    private static final String REWARDS = "loot_tables_to_eject";

    private final TileAccess tile;
    private final String part;

    TrialConfig(TileAccess tile, String part) {
        this.tile = tile;
        this.part = part;
    }

    // The saved config, read from the registry when the spawner names one there.
    private Map<String, Object> config() {
        if (!(tile.data().get(part) instanceof String id)) {
            return tile.peek(part);
        }
        HostCall.Result r = HostCall.call(HostCall.TILE_ACT, 0,
                new Wire.Writer().i32(TileAction.TRIAL_CONFIG.ordinal()).text(id).toBytes());
        return r.ok() ? Nbt.decodeCompound(r.reader().bytes()) : Nbt.compound();
    }

    private void set(String key, Object value) {
        Map<String, Object> config = config();
        config.put(key, value);
        tile.put(part, config);
    }

    private int whole(String key, int fallback) {
        return config().get(key) instanceof Number n ? n.intValue() : fallback;
    }

    private float part(String key, float fallback) {
        return config().get(key) instanceof Number n ? n.floatValue() : fallback;
    }

    private List<Object> list(String key) {
        return config().get(key) instanceof List<?> l ? new ArrayList<>(l) : new ArrayList<>();
    }

    private @Nullable Object first() {
        List<Object> all = list(POTENTIALS);
        return !all.isEmpty() && all.getFirst() instanceof Map<?, ?> entry ? entry.get("data") : null;
    }

    // The only spawn left, so the next one is never replaced by another.
    private void only(@Nullable Map<String, Object> spawn) {
        tile.put(NEXT, spawn);
        set(POTENTIALS, spawn == null ? new ArrayList<>()
                : new ArrayList<>(List.of(SpawnerEntries.weighted(spawn, 1))));
    }

    @Override
    public @Nullable EntityType getSpawnedType() {
        return SpawnerEntries.type(first());
    }

    @Override
    public void setSpawnedType(@Nullable EntityType type) {
        only(type == null ? null : SpawnerEntries.bare(type));
    }

    @Override
    public float getBaseSpawnsBeforeCooldown() {
        return part("total_mobs", 6);
    }

    @Override
    public void setBaseSpawnsBeforeCooldown(float amount) {
        set("total_mobs", amount);
    }

    @Override
    public float getBaseSimultaneousEntities() {
        return part("simultaneous_mobs", 2);
    }

    @Override
    public void setBaseSimultaneousEntities(float amount) {
        set("simultaneous_mobs", amount);
    }

    @Override
    public float getAdditionalSpawnsBeforeCooldown() {
        return part("total_mobs_added_per_player", 2);
    }

    @Override
    public void setAdditionalSpawnsBeforeCooldown(float amount) {
        set("total_mobs_added_per_player", amount);
    }

    @Override
    public float getAdditionalSimultaneousEntities() {
        return part("simultaneous_mobs_added_per_player", 1);
    }

    @Override
    public void setAdditionalSimultaneousEntities(float amount) {
        set("simultaneous_mobs_added_per_player", amount);
    }

    @Override
    public int getDelay() {
        return whole("ticks_between_spawn", 40);
    }

    @Override
    public void setDelay(int delay) {
        Preconditions.checkArgument(delay >= 0, "Delay cannot be less than 0");
        set("ticks_between_spawn", delay);
    }

    @Override
    public int getSpawnRange() {
        return whole("spawn_range", 4);
    }

    @Override
    public void setSpawnRange(int range) {
        set("spawn_range", range);
    }

    @Override
    public int getRequiredPlayerRange() {
        return tile.number(TrialSpawnerCode.RANGE, TrialSpawnerCode.VANILLA_RANGE);
    }

    @Override
    public void setRequiredPlayerRange(int range) {
        tile.put(TrialSpawnerCode.RANGE, range);
    }

    @Override
    public @Nullable EntitySnapshot getSpawnedEntity() {
        return SpawnerEntries.snapshot(first());
    }

    @Override
    public void setSpawnedEntity(@Nullable EntitySnapshot snapshot) {
        only(snapshot == null ? null : SpawnerEntries.spawnData(snapshot));
    }

    @Override
    public void setSpawnedEntity(SpawnerEntry entry) {
        Preconditions.checkArgument(entry != null, "Entry cannot be null");
        only(SpawnerEntries.spawnData(entry));
    }

    @Override
    public void addPotentialSpawn(EntitySnapshot snapshot, int weight, @Nullable SpawnRule rule) {
        set(POTENTIALS, SpawnerEntries.added(list(POTENTIALS), new Object[] {snapshot, weight, rule}));
    }

    @Override
    public void addPotentialSpawn(SpawnerEntry entry) {
        set(POTENTIALS, SpawnerEntries.added(list(POTENTIALS), new Object[] {entry}));
    }

    @Override
    public void setPotentialSpawns(Collection<SpawnerEntry> entries) {
        set(POTENTIALS, SpawnerEntries.write(entries));
    }

    @Override
    public List<SpawnerEntry> getPotentialSpawns() {
        return SpawnerEntries.read(list(POTENTIALS));
    }

    // The saved rewards, the two of vanilla when the config names none.
    private List<Object> rewards() {
        if (config().containsKey(REWARDS)) {
            return list(REWARDS);
        }
        return new ArrayList<>(List.of(
                SpawnerEntries.weighted("minecraft:spawners/trial_chamber/consumables", 1),
                SpawnerEntries.weighted("minecraft:spawners/trial_chamber/key", 1)));
    }

    private static Map<String, Object> reward(@Nullable LootTable table, int weight) {
        Preconditions.checkArgument(table != null, "Table cannot be null");
        Preconditions.checkArgument(weight >= 1, "Weight must be at least 1");
        return SpawnerEntries.weighted(Objects.requireNonNull(TileAccess.key(table)), weight);
    }

    @Override
    public Map<LootTable, Integer> getPossibleRewards() {
        Map<LootTable, Integer> out = new HashMap<>();
        for (Object o : rewards()) {
            LootTable table = o instanceof Map<?, ?> entry ? TileAccess.table(entry.get("data")) : null;
            if (table != null) {
                out.put(table, ((Map<?, ?>) o).get("weight") instanceof Number n ? n.intValue() : 1);
            }
        }
        return out;
    }

    @Override
    public void addPossibleReward(LootTable table, int weight) {
        List<Object> all = rewards();
        all.add(reward(table, weight));
        set(REWARDS, all);
    }

    @Override
    public void removePossibleReward(LootTable table) {
        Preconditions.checkArgument(table != null, "Key cannot be null");
        List<Object> all = rewards();
        all.removeIf(o -> o instanceof Map<?, ?> entry && Objects.equals(entry.get("data"), TileAccess.key(table)));
        set(REWARDS, all);
    }

    @Override
    public void setPossibleRewards(@Nullable Map<LootTable, Integer> rewards) {
        List<Object> all = new ArrayList<>();
        if (rewards != null) {
            rewards.forEach((table, weight) -> all.add(reward(table, weight)));
        }
        set(REWARDS, all);
    }
}
