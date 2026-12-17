package dev.magnetite.bridge.entity;

import dev.magnetite.bridge.server.Text;
import java.util.ArrayList;
import java.util.List;
import java.util.Objects;
import org.bukkit.Bukkit;
import org.bukkit.boss.BarColor;
import org.bukkit.boss.BarFlag;
import org.bukkit.boss.BarStyle;
import org.bukkit.boss.BossBar;
import org.bukkit.entity.Player;
import org.jspecify.annotations.Nullable;

/** A boss bar the server keeps for a mob or a raid. */
abstract class ServerBossBar implements BossBar {

    private static final int DARKEN = 1;
    private static final int MUSIC = 2;
    private static final int FOG = 4;

    /** Reads a property of the bar. */
    abstract @Nullable Object get(String key);

    /** Writes a property of the bar. */
    abstract void set(String key, @Nullable Object value);

    private long num(String key, long fallback) {
        return get(key) instanceof Number n ? n.longValue() : fallback;
    }

    private String text(String key) {
        return get(key) instanceof String s ? s : "";
    }

    @Override
    public String getTitle() {
        String json = text("bar_title");
        return json.isEmpty() ? "" : Text.toLegacy(Text.fromJson(json));
    }

    @Override
    public void setTitle(@Nullable String title) {
        set("bar_title", Text.toJson(Text.fromLegacy(title == null ? "" : title)));
    }

    @Override
    public BarColor getColor() {
        BarColor[] all = BarColor.values();
        int c = (int) num("bar_color", BarColor.PURPLE.ordinal());
        return c >= 0 && c < all.length ? all[c] : BarColor.PURPLE;
    }

    @Override
    public void setColor(BarColor color) {
        set("bar_color", Objects.requireNonNull(color, "color").ordinal());
    }

    @Override
    public BarStyle getStyle() {
        BarStyle[] all = BarStyle.values();
        int s = (int) num("bar_style", 0);
        return s >= 0 && s < all.length ? all[s] : BarStyle.SOLID;
    }

    @Override
    public void setStyle(BarStyle style) {
        set("bar_style", Objects.requireNonNull(style, "style").ordinal());
    }

    private static int bit(BarFlag flag) {
        return switch (Objects.requireNonNull(flag, "flag")) {
            case DARKEN_SKY -> DARKEN;
            case PLAY_BOSS_MUSIC -> MUSIC;
            case CREATE_FOG -> FOG;
        };
    }

    private int flags() {
        return (int) num("bar_flags", DARKEN);
    }

    @Override
    public void removeFlag(BarFlag flag) {
        set("bar_flags", flags() & ~bit(flag));
    }

    @Override
    public void addFlag(BarFlag flag) {
        set("bar_flags", flags() | bit(flag));
    }

    @Override
    public boolean hasFlag(BarFlag flag) {
        return (flags() & bit(flag)) != 0;
    }

    @Override
    public void setProgress(double progress) {
        if (progress < 0.0 || progress > 1.0) {
            throw new IllegalArgumentException("Progress must be between 0.0 and 1.0 (" + progress + ")");
        }
        set("bar_progress", progress);
    }

    @Override
    public double getProgress() {
        return get("bar_progress") instanceof Number n ? n.doubleValue() : 1.0;
    }

    @Override
    public void addPlayer(Player player) {
        set("bar_add", Objects.requireNonNull(player, "player").getEntityId());
    }

    @Override
    public void removePlayer(Player player) {
        set("bar_remove", Objects.requireNonNull(player, "player").getEntityId());
    }

    @Override
    public void removeAll() {
        set("bar_clear", null);
    }

    @Override
    public List<Player> getPlayers() {
        List<Player> out = new ArrayList<>();
        for (String part : text("bar_players").split(",")) {
            if (part.isEmpty()) {
                continue;
            }
            int pid = Integer.parseInt(part);
            for (Player p : Bukkit.getOnlinePlayers()) {
                if (p.getEntityId() == pid) {
                    out.add(p);
                }
            }
        }
        return List.copyOf(out);
    }

    @Override
    public void setVisible(boolean visible) {
        set("bar_visible", visible);
    }

    @Override
    public boolean isVisible() {
        return num("bar_visible", 0) != 0;
    }

    @Override
    @SuppressWarnings("deprecation")
    public void show() {
        setVisible(true);
    }

    @Override
    @SuppressWarnings("deprecation")
    public void hide() {
        setVisible(false);
    }
}
