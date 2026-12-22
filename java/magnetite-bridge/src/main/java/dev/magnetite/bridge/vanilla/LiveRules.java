package dev.magnetite.bridge.vanilla;

import net.minecraft.server.MinecraftServer;
import net.minecraft.world.flag.FeatureFlags;
import net.minecraft.world.level.gamerules.GameRule;
import net.minecraft.world.level.gamerules.GameRules;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.World;
import org.jspecify.annotations.Nullable;

/** The game rules of a world read from Rust. */
final class LiveRules extends GameRules {

    private final World world;

    LiveRules(World world) {
        super(FeatureFlags.DEFAULT_FLAGS);
        this.world = world;
    }

    private static org.bukkit.@Nullable GameRule<?> bukkit(GameRule<?> rule) {
        return Registry.GAME_RULE.get(new NamespacedKey(rule.getIdentifier().getNamespace(),
                rule.getIdentifier().getPath()));
    }

    @Override
    public <T> T get(GameRule<T> rule) {
        org.bukkit.GameRule<?> known = bukkit(rule);
        Object value = known == null ? null : world.getGameRuleValue(known);
        return rule.valueClass().isInstance(value) ? rule.valueClass().cast(value) : super.get(rule);
    }

    @Override
    public <T> void set(GameRule<T> rule, T value, @Nullable MinecraftServer server) {
        put(bukkit(rule), value);
    }

    private <V> void put(org.bukkit.@Nullable GameRule<V> rule, Object value) {
        if (rule != null) {
            world.setGameRule(rule, rule.getType().cast(value));
        }
    }
}
