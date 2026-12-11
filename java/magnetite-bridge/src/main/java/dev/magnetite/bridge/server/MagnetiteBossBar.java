package dev.magnetite.bridge.server;

import java.util.ArrayList;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Objects;
import java.util.Set;
import net.kyori.adventure.bossbar.BossBar;
import org.bukkit.boss.BarColor;
import org.bukkit.boss.BarFlag;
import org.bukkit.boss.BarStyle;
import org.bukkit.entity.Player;
import org.jspecify.annotations.Nullable;

/** A Bukkit boss bar over an Adventure boss bar, with colors, styles and flags in order. */
@SuppressWarnings({"deprecation", "removal"})
class MagnetiteBossBar implements org.bukkit.boss.BossBar {

    private final BossBar bar;
    private final Set<Player> players = new LinkedHashSet<>();
    private volatile String title;
    private volatile BarColor color;
    private volatile BarStyle style;
    private boolean visible = true;

    MagnetiteBossBar(@Nullable String title, BarColor color, BarStyle style, BarFlag... flags) {
        this.title = title == null ? "" : title;
        this.color = Objects.requireNonNull(color, "color");
        this.style = Objects.requireNonNull(style, "style");
        this.bar = BossBar.bossBar(Text.fromLegacy(this.title), 1, colorOf(color), overlayOf(style));
        for (BarFlag flag : flags) {
            bar.addFlag(flagOf(flag));
        }
    }

    private static BossBar.Color colorOf(BarColor color) {
        return BossBar.Color.values()[color.ordinal()];
    }

    private static BossBar.Overlay overlayOf(BarStyle style) {
        return BossBar.Overlay.values()[style.ordinal()];
    }

    private static BossBar.Flag flagOf(BarFlag flag) {
        return BossBar.Flag.values()[flag.ordinal()];
    }

    @Override
    public String getTitle() {
        return title;
    }

    @Override
    public void setTitle(@Nullable String title) {
        this.title = title == null ? "" : title;
        bar.name(Text.fromLegacy(this.title));
    }

    @Override
    public BarColor getColor() {
        return color;
    }

    @Override
    public void setColor(BarColor color) {
        this.color = Objects.requireNonNull(color, "color");
        bar.color(colorOf(color));
    }

    @Override
    public BarStyle getStyle() {
        return style;
    }

    @Override
    public void setStyle(BarStyle style) {
        this.style = Objects.requireNonNull(style, "style");
        bar.overlay(overlayOf(style));
    }

    @Override
    public void removeFlag(BarFlag flag) {
        bar.removeFlag(flagOf(flag));
    }

    @Override
    public void addFlag(BarFlag flag) {
        bar.addFlag(flagOf(flag));
    }

    @Override
    public boolean hasFlag(BarFlag flag) {
        return bar.hasFlag(flagOf(flag));
    }

    @Override
    public void setProgress(double progress) {
        if (progress < 0 || progress > 1) {
            throw new IllegalArgumentException("Progress must be between 0.0 and 1.0, got " + progress);
        }
        bar.progress((float) progress);
    }

    @Override
    public double getProgress() {
        return bar.progress();
    }

    @Override
    public synchronized void addPlayer(Player player) {
        if (players.add(Objects.requireNonNull(player, "player")) && visible) {
            player.showBossBar(bar);
        }
    }

    @Override
    public synchronized void removePlayer(Player player) {
        if (players.remove(player)) {
            player.hideBossBar(bar);
        }
    }

    @Override
    public synchronized void removeAll() {
        for (Player player : new ArrayList<>(players)) {
            removePlayer(player);
        }
    }

    @Override
    public synchronized List<Player> getPlayers() {
        return List.copyOf(players);
    }

    @Override
    public synchronized void setVisible(boolean visible) {
        if (this.visible == visible) {
            return;
        }
        this.visible = visible;
        for (Player player : players) {
            if (visible) {
                player.showBossBar(bar);
            } else {
                player.hideBossBar(bar);
            }
        }
    }

    @Override
    public synchronized boolean isVisible() {
        return visible;
    }

    @Override
    public void show() {
        setVisible(true);
    }

    @Override
    public void hide() {
        setVisible(false);
    }
}
