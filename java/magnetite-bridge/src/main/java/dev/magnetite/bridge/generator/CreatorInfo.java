package dev.magnetite.bridge.generator;

import dev.magnetite.bridge.world.MagnetiteWorld;
import java.util.Set;
import java.util.UUID;
import org.bukkit.FeatureFlag;
import org.bukkit.NamespacedKey;
import org.bukkit.World;
import org.bukkit.WorldCreator;
import org.bukkit.generator.BiomeProvider;
import org.bukkit.generator.WorldInfo;

/** What a world will be before it exists. */
public record CreatorInfo(String name, NamespacedKey key, World.Environment environment, long seed, UUID uid)
        implements WorldInfo {

    /** Describes the world a creator makes. */
    public static CreatorInfo of(WorldCreator creator) {
        return new CreatorInfo(creator.name(), creator.key(), creator.environment(), creator.seed(),
                MagnetiteWorld.savedId(creator.key(), creator.name()));
    }

    @Override
    public String getName() {
        return name;
    }

    @Override
    public UUID getUID() {
        return uid;
    }

    @Override
    public World.Environment getEnvironment() {
        return environment;
    }

    @Override
    public long getSeed() {
        return seed;
    }

    @Override
    public int getMinHeight() {
        return environment == World.Environment.NETHER || environment == World.Environment.THE_END ? 0 : -64;
    }

    @Override
    public int getMaxHeight() {
        return environment == World.Environment.NETHER || environment == World.Environment.THE_END ? 256 : 320;
    }

    @Override
    public BiomeProvider vanillaBiomeProvider() {
        throw new UnsupportedOperationException("The world does not exist yet");
    }

    @Override
    public Set<FeatureFlag> getFeatureFlags() {
        return Set.of();
    }

    @Override
    public NamespacedKey getKey() {
        return key;
    }
}
