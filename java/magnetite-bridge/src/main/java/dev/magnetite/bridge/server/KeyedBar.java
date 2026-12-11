package dev.magnetite.bridge.server;

import org.bukkit.NamespacedKey;
import org.bukkit.boss.BarColor;
import org.bukkit.boss.BarFlag;
import org.bukkit.boss.BarStyle;
import org.bukkit.boss.KeyedBossBar;
import org.jspecify.annotations.Nullable;

/** A boss bar the server keeps by key, like the ones the bossbar command makes. */
final class KeyedBar extends MagnetiteBossBar implements KeyedBossBar {

    private final NamespacedKey key;

    KeyedBar(NamespacedKey key, @Nullable String title, BarColor color, BarStyle style, BarFlag... flags) {
        super(title, color, style, flags);
        this.key = key;
    }

    @Override
    public NamespacedKey getKey() {
        return key;
    }
}
