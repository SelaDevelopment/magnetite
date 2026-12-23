package dev.magnetite.bridge.vanilla;

import com.mojang.serialization.Lifecycle;
import java.util.Set;
import java.util.UUID;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.server.MinecraftServer;
import net.minecraft.world.Difficulty;
import net.minecraft.world.level.GameType;
import net.minecraft.world.level.LevelSettings;
import net.minecraft.world.level.WorldDataConfiguration;
import net.minecraft.world.level.storage.ServerLevelData;
import net.minecraft.world.level.storage.WorldData;
import org.bukkit.craftbukkit.CraftWorld;
import org.bukkit.Bukkit;
import org.bukkit.World;
import org.bukkit.WorldType;
import org.jspecify.annotations.Nullable;

/** The data of the save from its main world. */
public final class LiveWorldData implements WorldData {

    private static final int VERSION = 19133;

    private static World world() {
        return Bukkit.getWorlds().getFirst();
    }

    @Override
    public WorldDataConfiguration getDataConfiguration() {
        return WorldDataConfiguration.DEFAULT;
    }

    @Override
    public void setDataConfiguration(WorldDataConfiguration configuration) {
        throw new UnsupportedOperationException("Rust chooses the data packs");
    }

    @Override
    public boolean wasModded() {
        return true;
    }

    @Override
    public Set<String> getKnownServerBrands() {
        return Set.of(Bukkit.getName());
    }

    @Override
    public Set<String> getRemovedFeatureFlags() {
        return Set.of();
    }

    @Override
    public void setModdedInfo(String brand, boolean modded) {
        // Rust writes the brand.
    }

    @Override
    public ServerLevelData overworldData() {
        return new LiveLevelData(world());
    }

    @Override
    public LevelSettings getLevelSettings() {
        return new LevelSettings(getLevelName(), getGameType(),
                new LevelSettings.DifficultySettings(getDifficulty(), isHardcore(), false), true,
                getDataConfiguration());
    }

    @Override
    public CompoundTag createTag(@Nullable UUID player) {
        throw new UnsupportedOperationException("Rust writes the level data");
    }

    @Override
    public boolean isHardcore() {
        return world().isHardcore();
    }

    @Override
    public int getVersion() {
        return VERSION;
    }

    @Override
    public String getLevelName() {
        return world().getName();
    }

    @Override
    public GameType getGameType() {
        return overworldData().getGameType();
    }

    @Override
    public void setGameType(GameType type) {
        overworldData().setGameType(type);
    }

    @Override
    public boolean isAllowCommands() {
        return true;
    }

    @Override
    public void setAllowCommands(boolean allow) {
        // Commands follow the permissions.
    }

    @Override
    public Difficulty getDifficulty() {
        return overworldData().getDifficulty();
    }

    @Override
    public void setDifficulty(Difficulty difficulty) {
        MinecraftServer.getServer().getAllLevels().forEach(level -> CraftWorld.of(level)
                .setDifficulty(org.bukkit.Difficulty.valueOf(difficulty.name())));
    }

    @Override
    public boolean isDifficultyLocked() {
        return false;
    }

    @Override
    public void setDifficultyLocked(boolean locked) {
        // The server has no difficulty lock.
    }

    @Override
    public @Nullable UUID getSinglePlayerUUID() {
        return null;
    }

    @Override
    @SuppressWarnings("deprecation")
    public boolean isFlatWorld() {
        return world().getWorldType() == WorldType.FLAT;
    }

    @Override
    public boolean isDebugWorld() {
        return false;
    }

    @Override
    public Lifecycle worldGenSettingsLifecycle() {
        return Lifecycle.stable();
    }
}
