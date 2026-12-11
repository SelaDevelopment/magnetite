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

/** The boss bar of a wither like CraftBossBar, read and changed through mob state properties. */
final class WitherBossBar implements BossBar {

    private static final int DARKEN = 1;
    private static final int MUSIC = 2;
    private static final int FOG = 4;

    private final int id;

    WitherBossBar(int id) {
        this.id = id;
    }

    @Override
    public String getTitle() {
        String json = MobState.text(id, "bar_title");
        return json.isEmpty() ? "" : Text.toLegacy(Text.fromJson(json));
    }

    @Override
    public void setTitle(@Nullable String title) {
        MobState.set(id, "bar_title", Text.toJson(Text.fromLegacy(title == null ? "" : title)));
    }

    @Override
    public BarColor getColor() {
        BarColor[] all = BarColor.values();
        int c = (int) MobState.num(id, "bar_color", BarColor.PURPLE.ordinal());
        return c >= 0 && c < all.length ? all[c] : BarColor.PURPLE;
    }

    @Override
    public void setColor(BarColor color) {
        MobState.set(id, "bar_color", Objects.requireNonNull(color, "color").ordinal());
    }

    @Override
    public BarStyle getStyle() {
        BarStyle[] all = BarStyle.values();
        int s = (int) MobState.num(id, "bar_style", 0);
        return s >= 0 && s < all.length ? all[s] : BarStyle.SOLID;
    }

    @Override
    public void setStyle(BarStyle style) {
        MobState.set(id, "bar_style", Objects.requireNonNull(style, "style").ordinal());
    }

    private static int bit(BarFlag flag) {
        return switch (Objects.requireNonNull(flag, "flag")) {
            case DARKEN_SKY -> DARKEN;
            case PLAY_BOSS_MUSIC -> MUSIC;
            case CREATE_FOG -> FOG;
        };
    }

    private int flags() {
        return (int) MobState.num(id, "bar_flags", DARKEN);
    }

    @Override
    public void removeFlag(BarFlag flag) {
        MobState.set(id, "bar_flags", flags() & ~bit(flag));
    }

    @Override
    public void addFlag(BarFlag flag) {
        MobState.set(id, "bar_flags", flags() | bit(flag));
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
        MobState.set(id, "bar_progress", progress);
    }

    @Override
    public double getProgress() {
        return MobState.real(id, "bar_progress", 1.0);
    }

    @Override
    public void addPlayer(Player player) {
        MobState.set(id, "bar_add", Objects.requireNonNull(player, "player").getEntityId());
    }

    @Override
    public void removePlayer(Player player) {
        MobState.set(id, "bar_remove", Objects.requireNonNull(player, "player").getEntityId());
    }

    @Override
    public void removeAll() {
        MobState.set(id, "bar_clear", null);
    }

    @Override
    public List<Player> getPlayers() {
        List<Player> out = new ArrayList<>();
        for (String part : MobState.text(id, "bar_players").split(",")) {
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
        MobState.set(id, "bar_visible", visible);
    }

    @Override
    public boolean isVisible() {
        return MobState.flag(id, "bar_visible");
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

    @Override
    public boolean equals(@Nullable Object o) {
        return o instanceof WitherBossBar b && b.id == id;
    }

    @Override
    public int hashCode() {
        return id;
    }

    @Override
    public String toString() {
        return "WitherBossBar{" + id + "}";
    }
}
