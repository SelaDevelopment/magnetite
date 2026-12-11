package dev.magnetite.bridge.scoreboard;

import dev.magnetite.bridge.base.AbstractScoreboardManager;
import org.bukkit.scoreboard.Scoreboard;

/** Hands out the main scoreboard and new private ones. */
public final class MagnetiteScoreboardManager extends AbstractScoreboardManager {

    private final MagnetiteScoreboard main = new MagnetiteScoreboard();

    /** Creates the manager with an empty main scoreboard. */
    public MagnetiteScoreboardManager() {
    }

    @Override
    public Scoreboard getMainScoreboard() {
        return main;
    }

    @Override
    public Scoreboard getNewScoreboard() {
        return new MagnetiteScoreboard();
    }
}
