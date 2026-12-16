package dev.magnetite.bridge;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import io.papermc.paper.scoreboard.numbers.FixedFormat;
import io.papermc.paper.scoreboard.numbers.NumberFormat;
import java.lang.reflect.Field;
import java.util.ArrayList;
import java.util.List;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.format.NamedTextColor;
import org.bukkit.Bukkit;
import org.bukkit.entity.Player;
import org.bukkit.scoreboard.Criteria;
import org.bukkit.scoreboard.DisplaySlot;
import org.bukkit.scoreboard.Objective;
import org.bukkit.scoreboard.Scoreboard;
import org.bukkit.scoreboard.Team;

/** Checks the scoreboards of plugins and the one of the server. */
@SuppressWarnings({"deprecation", "removal"})
final class ScoreboardHarness {

    private static final int STEVE = 7;

    private ScoreboardHarness() {
    }

    static void run(HookEventHarness.OnServer server) throws Exception {
        Field current = NativeTable.class.getDeclaredField("current");
        current.setAccessible(true);
        Object previous = current.get(null);
        current.set(null, MenuViewHarness.withHostCall((NativeTable) previous));
        try {
            scoreboardsReachTheirViewers(server);
            theMainScoreboardIsTheOneOfTheServer(server);
        } finally {
            current.set(null, previous);
        }
    }

    private static void scoreboardsReachTheirViewers(HookEventHarness.OnServer server) throws Exception {
        Player steve = Bukkit.getPlayerExact("Steve");
        assertNotNull(steve);
        Scoreboard own = Bukkit.getScoreboardManager().getNewScoreboard();
        int start = FakeRust.SCOREBOARD_SENT.size();
        int work = FakeRust.BOARD_WORK.size();
        Objective kills = (Objective) server.run(() -> {
            steve.setScoreboard(own);
            return own.registerNewObjective("kills", Criteria.DUMMY, Component.text("Kills"));
        });
        FakeRust.Ops view = FakeRust.BOARD_WORK.get(work);
        assertEquals(3, view.id(), "the server scoreboard goes away first");
        assertEquals(List.of(STEVE, 0), ints(view.data()));
        assertEquals(start, FakeRust.SCOREBOARD_SENT.size(), "clients learn an objective once a slot shows it");
        Team blue = (Team) server.run(() -> {
            kills.getScore("Steve").setScore(5);
            kills.setDisplaySlot(DisplaySlot.SIDEBAR);
            kills.getScore("Steve").setScore(5);
            kills.getScore("Alex").customName(Component.text("A"));
            kills.getScore("Alex").numberFormat(NumberFormat.styled(NamedTextColor.RED));
            Team team = own.registerNewTeam("blue");
            team.addEntry("Steve");
            team.prefix(Component.text("[B] "));
            return team;
        });
        List<FakeRust.Ops> sent = sentSince(start);
        assertEquals(List.of(
                List.of(Abi.SB_OBJECTIVE_ADD, Abi.SB_DISPLAY, Abi.SB_SCORE_SET), List.of(Abi.SB_SCORE_SET),
                List.of(Abi.SB_SCORE_SET), List.of(Abi.SB_TEAM_ADD), List.of(Abi.SB_TEAM_JOIN),
                List.of(Abi.SB_TEAM_UPDATE)), sent.stream().map(o -> opsOf(o.data())).toList());
        assertTrue(sent.stream().allMatch(o -> o.id() == STEVE));
        Wire.Reader score = new Wire.Reader(sent.get(2).data());
        score.i32();
        assertEquals(List.of("Alex", "kills"), List.of(score.text(), score.text()));
        assertEquals(0, score.i32());
        assertEquals("A", BridgeHarnessTest.plain(score.text()));
        assertEquals(3, score.i32());
        assertEquals("{\"color\":\"red\"}", score.text());

        start = FakeRust.SCOREBOARD_SENT.size();
        server.run(() -> {
            steve.setScoreboard(Bukkit.getScoreboardManager().getMainScoreboard());
            blue.unregister();
            kills.unregister();
            return null;
        });
        assertEquals(List.of(List.of(Abi.SB_OBJECTIVE_REMOVE, Abi.SB_TEAM_REMOVE)),
                sentSince(start).stream().map(o -> opsOf(o.data())).toList());
        assertEquals(List.of(STEVE, 1), ints(FakeRust.BOARD_WORK.getLast().data()));
        assertThrows(IllegalStateException.class, kills::getName);
    }

    private static void theMainScoreboardIsTheOneOfTheServer(HookEventHarness.OnServer server) throws Exception {
        Scoreboard main = Bukkit.getScoreboardManager().getMainScoreboard();
        int work = FakeRust.BOARD_WORK.size();
        server.run(() -> {
            Objective wins = main.registerNewObjective("wins", Criteria.TRIGGER, Component.text("Wins"));
            wins.getScore("Steve").setTriggerable(true);
            main.registerNewTeam("gold").setAllowFriendlyFire(false);
            assertThrows(IllegalArgumentException.class,
                    () -> main.registerNewObjective("wins", Criteria.DUMMY, Component.text("Again")));
            return null;
        });
        assertEquals(List.of(List.of(Abi.SB_OBJECTIVE_ADD), List.of(Abi.SB_SCORE_SET), List.of(Abi.SB_TEAM_ADD),
                        List.of(Abi.SB_TEAM_UPDATE)),
                FakeRust.BOARD_WORK.subList(work, FakeRust.BOARD_WORK.size()).stream()
                        .map(o -> opsOf(o.data())).toList());

        // Changes of commands and of the game arrive with the next look.
        Scoreboard own = Bukkit.getScoreboardManager().getNewScoreboard();
        Objective hearts = own.registerNewObjective("hearts", Criteria.HEALTH, Component.text("Health"));
        assertThrows(IllegalStateException.class, () -> hearts.getScore("Steve").setScore(3));
        assertEquals(2, FakeRust.BOARD_WORK.getLast().id(), "the server learns which criteria to follow");
        FakeRust.BOARD_NEWS.add(new Wire.Writer()
                .i32(Abi.SB_OBJECTIVE_ADD).text("deaths").text("\"Deaths\"").i32(0).i32(2).text("\"many\"")
                .text("deathCount").i32(1)
                .i32(Abi.SB_SCORE_SET).text("Steve").text("deaths").i32(4).text("").i32(0).text("").i32(1)
                .i32(Abi.SB_DISPLAY).i32(0).text("deaths")
                .i32(Abi.SB_TEAM_ADD).text("gold").text("\"Gold\"").text("\"\"").text("\"\"").i32(0).i32(0).i32(6).i32(3)
                .i32(1).i32(1).text("Steve")
                .i32(Abi.SB_CRITERIA).text("health").text("Steve").i32(1).i32(15)
                .toBytes());
        server.run(() -> {
            Objective deaths = main.getObjective(DisplaySlot.PLAYER_LIST);
            assertNotNull(deaths);
            assertEquals("deathCount", deaths.getTrackedCriteria().getName());
            assertEquals(4, deaths.getScore("Steve").getScore());
            assertTrue(deaths.numberFormat() instanceof FixedFormat f && f.component().equals(Component.text("many")));
            Team gold = main.getEntryTeam("Steve");
            assertNotNull(gold);
            assertTrue(gold.allowFriendlyFire());
            assertEquals(NamedTextColor.GOLD, gold.color());
            assertEquals(Team.OptionStatus.NEVER, gold.getOption(Team.Option.DEATH_MESSAGE_VISIBILITY));
            assertEquals(15, hearts.getScore("Steve").getScore());
            return null;
        });
        FakeRust.BOARD_NEWS.add(new Wire.Writer().i32(Abi.SB_OBJECTIVE_REMOVE).text("deaths")
                .i32(Abi.SB_OBJECTIVE_REMOVE).text("wins").i32(Abi.SB_TEAM_REMOVE).text("gold").toBytes());
        server.run(() -> {
            assertNull(main.getObjective("deaths"));
            assertNull(main.getEntryTeam("Steve"));
            assertTrue(main.getTeams().isEmpty());
            return null;
        });
    }

    // The first two ints of a record.
    private static List<Integer> ints(byte[] data) {
        Wire.Reader r = new Wire.Reader(data);
        return List.of(r.i32(), r.i32());
    }

    private static List<FakeRust.Ops> sentSince(int start) {
        return List.copyOf(FakeRust.SCOREBOARD_SENT).subList(start, FakeRust.SCOREBOARD_SENT.size());
    }

    // Op codes of one scoreboard batch.
    private static List<Integer> opsOf(byte[] data) {
        Wire.Reader r = new Wire.Reader(data);
        List<Integer> ops = new ArrayList<>();
        while (r.hasMore()) {
            int op = r.i32();
            ops.add(op);
            switch (op) {
                case Abi.SB_OBJECTIVE_ADD, Abi.SB_OBJECTIVE_UPDATE, Abi.SB_SCORE_SET -> {
                    r.text();
                    r.text();
                    r.i32();
                    if (op == Abi.SB_SCORE_SET) {
                        r.text();
                    }
                    r.i32();
                    r.text();
                    if (op != Abi.SB_SCORE_SET) {
                        r.text();
                    }
                    r.i32();
                }
                case Abi.SB_OBJECTIVE_REMOVE, Abi.SB_TEAM_REMOVE -> r.text();
                case Abi.SB_DISPLAY -> {
                    r.i32();
                    r.text();
                }
                case Abi.SB_SCORE_RESET -> {
                    r.text();
                    r.text();
                }
                case Abi.SB_TEAM_ADD, Abi.SB_TEAM_UPDATE -> {
                    r.text();
                    for (int i = 0; i < 3; i++) {
                        r.text();
                    }
                    for (int i = 0; i < 5; i++) {
                        r.i32();
                    }
                    if (op == Abi.SB_TEAM_ADD) {
                        texts(r);
                    }
                }
                case Abi.SB_TEAM_JOIN, Abi.SB_TEAM_LEAVE -> {
                    r.text();
                    texts(r);
                }
                default -> throw new IllegalStateException("Unknown op " + op);
            }
        }
        return ops;
    }

    private static void texts(Wire.Reader r) {
        int count = r.i32();
        for (int i = 0; i < count; i++) {
            r.text();
        }
    }
}
