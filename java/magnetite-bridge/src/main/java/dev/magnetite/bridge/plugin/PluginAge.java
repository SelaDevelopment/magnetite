package dev.magnetite.bridge.plugin;

import dev.magnetite.bridge.server.MagnetiteUnsafe;
import java.util.HashMap;
import java.util.Map;
import org.jspecify.annotations.Nullable;

/** What the plugin API looked like for the version a plugin was made for. */
record PluginAge(boolean numbered, boolean mirrored, Map<String, String> classes) {

    private static final Map<String, String> ALWAYS = Map.of(
            "org/bukkit/util/Consumer", "java/util/function/Consumer",
            "org/bukkit/entity/TextDisplay$TextAligment", "org/bukkit/entity/TextDisplay$TextAlignment",
            "org/spigotmc/event/entity/EntityMountEvent", "org/bukkit/event/entity/EntityMountEvent",
            "org/spigotmc/event/entity/EntityDismountEvent", "org/bukkit/event/entity/EntityDismountEvent",
            "org/bukkit/block/data/type/Crafter$Orientation", "org/bukkit/block/Orientation",
            "org/bukkit/block/data/type/Jigsaw$Orientation", "org/bukkit/block/Orientation",
            "org/bukkit/block/data/type/PinkPetals", "org/bukkit/block/data/type/FlowerBed",
            "org/bukkit/block/data/type/PointedDripstone$Thickness",
            "org/bukkit/block/data/type/Speleothem$Thickness");

    /** The age of a plugin made for this version. */
    static final PluginAge CURRENT = new PluginAge(false, false, ALWAYS);

    /** Returns the age of a plugin with an api-version. */
    static PluginAge of(@Nullable String apiVersion) {
        Map<String, String> classes = new HashMap<>(ALWAYS);
        // These covered the mooshroom and the magma cube too.
        if (MagnetiteUnsafe.isOlder(apiVersion, "1.21.5")) {
            classes.put("org/bukkit/entity/Cow", "org/bukkit/entity/AbstractCow");
        }
        if (MagnetiteUnsafe.isOlder(apiVersion, "26.2")) {
            classes.put("org/bukkit/entity/Slime", "org/bukkit/entity/AbstractCubeMob");
        }
        return new PluginAge(MagnetiteUnsafe.isOlder(apiVersion, "1.13"),
                MagnetiteUnsafe.isOlder(apiVersion, "1.20.5"), Map.copyOf(classes));
    }
}
