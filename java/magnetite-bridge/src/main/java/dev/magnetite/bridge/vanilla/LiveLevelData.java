package dev.magnetite.bridge.vanilla;

import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.world.Difficulty;
import net.minecraft.world.level.GameType;
import net.minecraft.world.level.storage.LevelData;
import net.minecraft.world.level.storage.ServerLevelData;
import org.bukkit.Bukkit;
import org.bukkit.GameMode;
import org.bukkit.Location;
import org.bukkit.NamespacedKey;
import org.bukkit.World;

/** The data of a level from its world. */
public class LiveLevelData implements ServerLevelData {

    private final World world;

    /** Creates the data of a world. */
    public LiveLevelData(World world) {
        this.world = world;
    }

    /** Returns the world. */
    public World world() {
        return world;
    }

    @Override
    public RespawnData getRespawnData() {
        Location at = world.getSpawnLocation();
        NamespacedKey key = world.getKey();
        return RespawnData.of(ResourceKey.create(Registries.DIMENSION,
                Identifier.fromNamespaceAndPath(key.getNamespace(), key.getKey())),
                new BlockPos(at.getBlockX(), at.getBlockY(), at.getBlockZ()), at.getYaw(), at.getPitch());
    }

    @Override
    public void setSpawn(LevelData.RespawnData spawn) {
        BlockPos at = spawn.pos();
        world.setSpawnLocation(new Location(world, at.getX(), at.getY(), at.getZ(), spawn.yaw(), spawn.pitch()));
    }

    @Override
    public long getGameTime() {
        return world.getGameTime();
    }

    @Override
    public void setGameTime(long time) {
        // Rust counts the time.
    }

    @Override
    public Difficulty getDifficulty() {
        return Difficulty.valueOf(world.getDifficulty().name());
    }

    @Override
    public boolean isDifficultyLocked() {
        return false;
    }

    @Override
    public boolean isHardcore() {
        return world.isHardcore();
    }

    @Override
    public String getLevelName() {
        return world.getName();
    }

    @Override
    public GameType getGameType() {
        return GameType.valueOf(Bukkit.getDefaultGameMode().name());
    }

    @Override
    public void setGameType(GameType type) {
        Bukkit.setDefaultGameMode(GameMode.valueOf(type.name()));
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
    public boolean isInitialized() {
        return true;
    }

    @Override
    public void setInitialized(boolean done) {
        // Rust prepares the world.
    }
}
