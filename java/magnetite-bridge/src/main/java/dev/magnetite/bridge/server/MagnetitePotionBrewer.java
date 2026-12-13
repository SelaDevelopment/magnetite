package dev.magnetite.bridge.server;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import java.util.Collection;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.potion.PotionBrewer;
import org.bukkit.potion.PotionEffect;
import org.bukkit.potion.PotionType;

/** The potion brewer like CraftPotionBrewer, where potion mixes are brewing recipes. */
@SuppressWarnings({"deprecation", "removal"})
public final class MagnetitePotionBrewer implements PotionBrewer {

    private static final int RESET = 0;

    /** Creates the brewer. */
    public MagnetitePotionBrewer() {
    }

    @Override
    public void resetPotionMixes() {
        HostCall.call(HostCall.BREWING, 0, new Wire.Writer().i32(RESET).toBytes());
    }

    @Override
    public Collection<PotionEffect> getEffects(PotionType type, boolean upgraded, boolean extended) {
        NamespacedKey key = type.getKey();
        if (key.getKey().startsWith("strong_")) {
            throw new IllegalArgumentException("Strong potion type cannot be used directly, got " + key);
        }
        if (key.getKey().startsWith("long_")) {
            throw new IllegalArgumentException("Extended potion type cannot be used directly, got " + key);
        }
        if (upgraded) {
            key = new NamespacedKey(key.getNamespace(), "strong_" + key.getKey());
        } else if (extended) {
            key = new NamespacedKey(key.getNamespace(), "long_" + key.getKey());
        }
        PotionType found = Registry.POTION.get(key);
        if (found == null) {
            throw new IllegalArgumentException("No potion type found for " + key);
        }
        return found.getPotionEffects();
    }
}
