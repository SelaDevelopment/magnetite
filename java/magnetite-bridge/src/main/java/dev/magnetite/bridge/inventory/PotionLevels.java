package dev.magnetite.bridge.inventory;

import org.bukkit.potion.PotionData;
import org.bukkit.potion.PotionType;

/** Converts between potion types and the older potion data. */
@SuppressWarnings({"deprecation", "removal"})
public final class PotionLevels {

    private static final String LONG = "LONG_";
    private static final String STRONG = "STRONG_";

    private PotionLevels() {
    }

    /** Returns the older data of a potion type. */
    public static PotionData data(PotionType type) {
        String name = type.name();
        if (name.startsWith(LONG)) {
            return new PotionData(PotionType.valueOf(name.substring(LONG.length())), true, false);
        }
        return name.startsWith(STRONG)
                ? new PotionData(PotionType.valueOf(name.substring(STRONG.length())), false, true)
                : new PotionData(type, false, false);
    }

    /** Returns the potion type of older data. */
    public static PotionType type(PotionData data) {
        String prefix = data.isExtended() ? LONG : data.isUpgraded() ? STRONG : "";
        return PotionType.valueOf(prefix + data.getType().name());
    }
}
