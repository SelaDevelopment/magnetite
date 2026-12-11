package dev.magnetite.bridge.scoreboard;

import dev.magnetite.bridge.Abi;
import dev.magnetite.bridge.base.AbstractScore;
import io.papermc.paper.scoreboard.numbers.NumberFormat;
import java.util.Objects;
import net.kyori.adventure.text.Component;
import org.bukkit.Bukkit;
import org.bukkit.OfflinePlayer;
import org.bukkit.scoreboard.Objective;
import org.bukkit.scoreboard.Scoreboard;
import org.jspecify.annotations.Nullable;

/** A view of one entry in one objective. It holds no state of its own. */
@SuppressWarnings({"deprecation", "removal"})
public final class MagnetiteScore extends AbstractScore {

    private final MagnetiteObjective objective;
    private final String entry;

    MagnetiteScore(MagnetiteObjective objective, String entry) {
        this.objective = objective;
        this.entry = entry;
    }

    @Override
    public String getEntry() {
        return entry;
    }

    @Override
    public OfflinePlayer getPlayer() {
        return Bukkit.getOfflinePlayer(entry);
    }

    @Override
    public Objective getObjective() {
        return objective;
    }

    @Override
    public @Nullable Scoreboard getScoreboard() {
        return objective.getScoreboard();
    }

    @Override
    public int getScore() {
        synchronized (objective.board().lock) {
            objective.check();
            return objective.scores.getOrDefault(entry, 0);
        }
    }

    @Override
    public void setScore(int score) {
        synchronized (objective.board().lock) {
            objective.check();
            objective.scores.put(entry, score);
            objective.board().send(ops -> ops.i32(Abi.SB_SCORE_SET).text(entry).text(objective.name()).i32(score));
        }
    }

    @Override
    public boolean isScoreSet() {
        synchronized (objective.board().lock) {
            objective.check();
            return objective.scores.containsKey(entry);
        }
    }

    @Override
    public void resetScore() {
        synchronized (objective.board().lock) {
            objective.check();
            objective.customNames.remove(entry);
            if (objective.scores.remove(entry) != null) {
                objective.board().send(ops -> ops.i32(Abi.SB_SCORE_RESET).text(entry).text(objective.name()));
            }
        }
    }

    @Override
    public boolean isTriggerable() {
        return false;
    }

    @Override
    public void setTriggerable(boolean triggerable) {
        throw new IllegalStateException("Trigger scores need trigger criteria, which Magnetite does not track yet");
    }

    @Override
    public @Nullable Component customName() {
        synchronized (objective.board().lock) {
            return objective.customNames.get(entry);
        }
    }

    @Override
    public void customName(@Nullable Component customName) {
        synchronized (objective.board().lock) {
            if (customName == null) {
                objective.customNames.remove(entry);
            } else {
                objective.customNames.put(entry, customName);
            }
        }
    }

    @Override
    public @Nullable NumberFormat numberFormat() {
        return null;
    }

    @Override
    public void numberFormat(@Nullable NumberFormat format) {
        // Per score number formats have no scoreboard operation yet.
    }

    @Override
    public boolean equals(Object obj) {
        return obj instanceof MagnetiteScore other && other.objective == objective && other.entry.equals(entry);
    }

    @Override
    public int hashCode() {
        return Objects.hash(objective, entry);
    }
}
