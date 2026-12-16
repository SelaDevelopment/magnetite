package dev.magnetite.bridge.scoreboard;

import com.google.common.base.Preconditions;
import dev.magnetite.bridge.Abi;
import dev.magnetite.bridge.base.AbstractScore;
import io.papermc.paper.scoreboard.numbers.NumberFormat;
import java.util.Objects;
import java.util.function.Consumer;
import java.util.function.Function;
import net.kyori.adventure.text.Component;
import org.bukkit.Bukkit;
import org.bukkit.OfflinePlayer;
import org.bukkit.scoreboard.Criteria;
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

    // Answers for the score or the given value while there is none.
    private <T extends @Nullable Object> T read(Function<MagnetiteObjective.Value, T> value, T none) {
        synchronized (objective.board().lock) {
            objective.check();
            MagnetiteObjective.Value score = objective.scores.get(entry);
            return score == null ? none : value.apply(score);
        }
    }

    private void change(Consumer<MagnetiteObjective.Value> change) {
        synchronized (objective.board().lock) {
            objective.check();
            objective.change(entry, change);
        }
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
        return read(v -> v.number, 0);
    }

    @Override
    public void setScore(int score) {
        synchronized (objective.board().lock) {
            objective.check();
            Preconditions.checkState(!objective.criteria().isReadOnly(), "Cannot modify read-only score");
            MagnetiteObjective.Value old = objective.scores.get(entry);
            if (old == null || old.number != score) {
                objective.change(entry, v -> v.number = score);
            }
        }
    }

    @Override
    public boolean isScoreSet() {
        return read(v -> true, false);
    }

    @Override
    public void resetScore() {
        synchronized (objective.board().lock) {
            objective.check();
            if (objective.scores.remove(entry) != null) {
                objective.board().sendFor(objective,
                        ops -> ops.i32(Abi.SB_SCORE_RESET).text(entry).text(objective.name()));
            }
        }
    }

    @Override
    public boolean isTriggerable() {
        return objective.getTrackedCriteria() == Criteria.TRIGGER && read(v -> !v.locked, false);
    }

    @Override
    public void setTriggerable(boolean triggerable) {
        Preconditions.checkArgument(objective.getTrackedCriteria() == Criteria.TRIGGER,
                "the criteria isn't 'trigger'");
        change(v -> v.locked = !triggerable);
    }

    @Override
    public @Nullable Component customName() {
        return read(v -> v.display, null);
    }

    @Override
    public void customName(@Nullable Component customName) {
        change(v -> v.display = customName);
    }

    @Override
    public @Nullable NumberFormat numberFormat() {
        return read(v -> v.format, null);
    }

    @Override
    public void numberFormat(@Nullable NumberFormat format) {
        change(v -> v.format = format);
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
