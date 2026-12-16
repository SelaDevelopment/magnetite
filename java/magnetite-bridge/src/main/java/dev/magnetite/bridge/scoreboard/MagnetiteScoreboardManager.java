package dev.magnetite.bridge.scoreboard;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.base.AbstractScoreboardManager;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.Set;
import java.util.TreeSet;
import java.util.WeakHashMap;
import org.bukkit.scoreboard.Scoreboard;

/** Hands out the main scoreboard and new private ones. */
public final class MagnetiteScoreboardManager extends AbstractScoreboardManager {

    // Sub op of the scoreboard and its modes.
    private static final int BOARD = 23;
    private static final int SYNC = 0;
    private static final int WRITE = 1;
    private static final int FOLLOW = 2;
    private static final int VIEW = 3;

    // Plugin boards with objectives that follow the game.
    private static final Set<MagnetiteScoreboard> FOLLOWING = Collections.newSetFromMap(new WeakHashMap<>());
    private static final Set<String> FOLLOWED = new TreeSet<>();

    // Number of the last changes this side took over.
    private static int seen;

    private final MagnetiteScoreboard main = new MagnetiteScoreboard(true);

    /** Creates the manager with the scoreboard of the server. */
    public MagnetiteScoreboardManager() {
    }

    @Override
    public Scoreboard getMainScoreboard() {
        return main;
    }

    @Override
    public Scoreboard getNewScoreboard() {
        return new MagnetiteScoreboard(false);
    }

    /** Brings every board up to date with the game. Server thread only. */
    public void tick() {
        main.sync();
    }

    private static Wire.Writer request(int mode) {
        return new Wire.Writer().i32(BOARD).i32(mode);
    }

    /** Asks for what changed on the scoreboard of the server. Server thread only. */
    static Wire.Reader news() {
        HostCall.Result r = HostCall.ask(HostCall.SERVER, 0, request(SYNC).i32(seen).toBytes());
        Wire.Reader news = r.reader();
        if (news.hasMore()) {
            seen = news.i32();
        }
        return news;
    }

    /** Changes the scoreboard of the server. */
    static void write(byte[] records) {
        HostCall.call(HostCall.SERVER, 0, request(WRITE).raw(records).toBytes());
    }

    /** Shows the scoreboard of the server to a player or takes it away. */
    static void view(int player, boolean shown) {
        HostCall.call(HostCall.SERVER, 0, request(VIEW).i32(player).i32(shown ? 1 : 0).toBytes());
    }

    /** Lets the objectives of a plugin board follow a criteria. */
    static void follow(MagnetiteScoreboard board, String criteria) {
        synchronized (FOLLOWING) {
            FOLLOWING.add(board);
            if (!FOLLOWED.add(criteria)) {
                return;
            }
            Wire.Writer out = request(FOLLOW).i32(FOLLOWED.size());
            FOLLOWED.forEach(out::text);
            HostCall.call(HostCall.SERVER, 0, out.toBytes());
        }
    }

    /** Boards whose objectives follow the game. */
    static List<MagnetiteScoreboard> following() {
        synchronized (FOLLOWING) {
            return new ArrayList<>(FOLLOWING);
        }
    }
}
