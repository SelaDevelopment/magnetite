package dev.magnetite.bridge.scoreboard;

import dev.magnetite.bridge.Abi;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.base.AbstractObjective;
import dev.magnetite.bridge.server.Text;
import io.papermc.paper.scoreboard.numbers.NumberFormat;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import net.kyori.adventure.text.Component;
import org.bukkit.OfflinePlayer;
import org.bukkit.entity.Entity;
import org.bukkit.scoreboard.Criteria;
import org.bukkit.scoreboard.DisplaySlot;
import org.bukkit.scoreboard.RenderType;
import org.bukkit.scoreboard.Score;
import org.bukkit.scoreboard.Scoreboard;
import org.jspecify.annotations.Nullable;

/** An objective of a scoreboard. Scores are stored per entry, changes reach the viewers. */
@SuppressWarnings({"deprecation", "removal"})
public final class MagnetiteObjective extends AbstractObjective {

    private final MagnetiteScoreboard board;
    private final String name;
    private final Criteria criteria;
    final Map<String, Integer> scores = new LinkedHashMap<>();
    final Map<String, Component> customNames = new LinkedHashMap<>();
    private Component displayName;
    private RenderType renderType;
    private @Nullable NumberFormat numberFormat;
    private boolean autoUpdate = true;
    private boolean registered = true;

    MagnetiteObjective(MagnetiteScoreboard board, String name, Criteria criteria, Component displayName,
            RenderType renderType) {
        this.board = board;
        this.name = name;
        this.criteria = criteria;
        this.displayName = displayName;
        this.renderType = renderType;
    }

    Criteria criteria() {
        return criteria;
    }

    String name() {
        return name;
    }

    // Caller holds the board lock.
    void writeAdd(Wire.Writer ops) {
        ops.i32(Abi.SB_OBJECTIVE_ADD).text(name).text(Text.toJson(displayName)).i32(renderType.ordinal());
    }

    // Caller holds the board lock.
    void writeScores(Wire.Writer ops) {
        for (Map.Entry<String, Integer> score : scores.entrySet()) {
            ops.i32(Abi.SB_SCORE_SET).text(score.getKey()).text(name).i32(score.getValue());
        }
    }

    private void sendUpdate() {
        board.send(ops -> ops.i32(Abi.SB_OBJECTIVE_UPDATE).text(name).text(Text.toJson(displayName))
                .i32(renderType.ordinal()));
    }

    MagnetiteScoreboard board() {
        return board;
    }

    void check() {
        if (!registered) {
            throw new IllegalStateException("Unregistered scoreboard component");
        }
    }

    @Override
    public String getName() {
        check();
        return name;
    }

    @Override
    public Component displayName() {
        synchronized (board.lock) {
            check();
            return displayName;
        }
    }

    @Override
    public void displayName(@Nullable Component displayName) {
        synchronized (board.lock) {
            check();
            this.displayName = displayName == null ? Component.empty() : displayName;
            sendUpdate();
        }
    }

    @Override
    public String getDisplayName() {
        return Text.toLegacy(displayName());
    }

    @Override
    public void setDisplayName(String displayName) {
        displayName(Text.fromLegacy(displayName));
    }

    @Override
    public String getCriteria() {
        check();
        return criteria.getName();
    }

    @Override
    public Criteria getTrackedCriteria() {
        check();
        return criteria;
    }

    @Override
    public boolean isModifiable() {
        check();
        return !criteria.isReadOnly();
    }

    @Override
    public Scoreboard getScoreboard() {
        return board;
    }

    @Override
    public void unregister() {
        synchronized (board.lock) {
            check();
            registered = false;
            board.objectives.remove(name);
            board.slots.values().removeIf(objective -> objective == this);
            board.send(ops -> ops.i32(Abi.SB_OBJECTIVE_REMOVE).text(name));
        }
    }

    @Override
    public void setDisplaySlot(@Nullable DisplaySlot slot) {
        synchronized (board.lock) {
            check();
            List<DisplaySlot> old = new ArrayList<>();
            for (Map.Entry<DisplaySlot, MagnetiteObjective> entry : board.slots.entrySet()) {
                if (entry.getValue() == this && entry.getKey() != slot) {
                    old.add(entry.getKey());
                }
            }
            board.slots.values().removeIf(objective -> objective == this);
            if (slot != null) {
                board.slots.put(slot, this);
            }
            board.send(ops -> {
                for (DisplaySlot cleared : old) {
                    MagnetiteScoreboard.writeDisplay(ops, cleared, "");
                }
                if (slot != null) {
                    MagnetiteScoreboard.writeDisplay(ops, slot, name);
                }
            });
        }
    }

    @Override
    public @Nullable DisplaySlot getDisplaySlot() {
        synchronized (board.lock) {
            check();
            for (Map.Entry<DisplaySlot, MagnetiteObjective> entry : board.slots.entrySet()) {
                if (entry.getValue() == this) {
                    return entry.getKey();
                }
            }
            return null;
        }
    }

    @Override
    public void setRenderType(RenderType renderType) {
        synchronized (board.lock) {
            check();
            this.renderType = Objects.requireNonNull(renderType, "RenderType cannot be null");
            sendUpdate();
        }
    }

    @Override
    public RenderType getRenderType() {
        synchronized (board.lock) {
            check();
            return renderType;
        }
    }

    @Override
    public void setAutoUpdateDisplay(boolean autoUpdateDisplay) {
        autoUpdate = autoUpdateDisplay;
    }

    @Override
    public boolean willAutoUpdateDisplay() {
        return autoUpdate;
    }

    @Override
    public @Nullable NumberFormat numberFormat() {
        synchronized (board.lock) {
            return numberFormat;
        }
    }

    @Override
    public void numberFormat(@Nullable NumberFormat format) {
        synchronized (board.lock) {
            numberFormat = format;
        }
    }

    @Override
    public Score getScore(String entry) {
        check();
        return new MagnetiteScore(this, Objects.requireNonNull(entry, "Entry cannot be null"));
    }

    @Override
    public Score getScore(OfflinePlayer player) {
        return getScore(Objects.requireNonNullElse(player.getName(), player.getUniqueId().toString()));
    }

    @Override
    public Score getScoreFor(Entity entity) {
        return getScore(MagnetiteScoreboard.entryOf(entity));
    }

    @Override
    public String toString() {
        return "MagnetiteObjective{name=" + name + "}";
    }
}
