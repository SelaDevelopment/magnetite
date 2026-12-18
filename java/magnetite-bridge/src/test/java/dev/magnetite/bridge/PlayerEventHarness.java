package dev.magnetite.bridge;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

import com.destroystokyo.paper.event.brigadier.AsyncPlayerSendCommandsEvent;
import com.destroystokyo.paper.event.entity.EntityRemoveFromWorldEvent;
import dev.magnetite.bridge.server.MagnetiteServer;
import io.papermc.paper.event.packet.PlayerChunkUnloadEvent;
import java.util.List;
import java.util.UUID;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.stream.Collectors;
import org.bukkit.Bukkit;
import org.bukkit.entity.Player;
import org.bukkit.event.entity.ArrowBodyCountChangeEvent;
import org.bukkit.event.player.PlayerQuitEvent;
import org.bukkit.event.player.PlayerTeleportEvent;
import org.bukkit.plugin.Plugin;

/** What plugins hear while players join, move and leave. */
final class PlayerEventHarness extends BlockEventHarness {

    private static final int TELEPORT = 57;
    private static final int PLAYER_CHUNK = 253;
    private static final int REMOVE_FROM_WORLD = 162;
    private static final int IDA = 22;

    private PlayerEventHarness(HookEventHarness.OnServer server, Plugin plugin) {
        super(server, plugin);
    }

    static void run(HookEventHarness.OnServer server) throws Exception {
        PlayerEventHarness h = new PlayerEventHarness(server, Bukkit.getPluginManager().getPlugin("AdapterBase"));
        try {
            h.aPlayerWhoLeftStillLosesItsChunks();
            h.teleportsKeepWhatStaysRelative();
            h.arrowsInABodyAsk();
            h.commandListsAskTwice();
        } finally {
            h.forget();
        }
    }

    private void aPlayerWhoLeftStillLosesItsChunks() throws Exception {
        on(PlayerQuitEvent.class, e -> seen.add(e.getPlayer().getName() + " quits"));
        on(PlayerChunkUnloadEvent.class, e -> seen.add(e.getPlayer().getName() + " loses " + e.getChunk().getX()));
        on(EntityRemoveFromWorldEvent.class, e -> seen.add(e.getEntity().getName() + " is gone"));
        FakeRust.PLAYERS.put(IDA, new FakeRust.FakePlayer(IDA, "Ida", UUID.randomUUID(), 0, 64, 0));
        Wire.Writer lost = new Wire.Writer().i32(0).i32(IDA).i32(2).i32(-3).i32(0);
        fire(PLAYER_CHUNK, lost);
        FakeRust.PLAYERS.remove(IDA);
        server.run(() -> {
            Upcalls.playerQuit(IDA);
            return null;
        });
        fire(PLAYER_CHUNK, lost);
        fire(REMOVE_FROM_WORLD, new Wire.Writer().i32(0).i32(IDA).text("minecraft:player").i64(0).i64(0).i64(0));
        expect("Ida loses 2", "Ida quits", "Ida loses 2", "Ida is gone");
        forget();
    }

    // A teleport from the origin with a cause and the flags of what stays relative.
    private void teleport(int cause, int kept) throws Exception {
        Wire.Writer w = new Wire.Writer().i32(STEVE).i32(cause);
        for (double x : new double[] {0, 8}) {
            w.i32(0);
            for (double v : new double[] {x, 64, 0, 0, 0}) {
                w.i64(Double.doubleToLongBits(v));
            }
        }
        fire(TELEPORT, w.i32(kept));
    }

    private void teleportsKeepWhatStaysRelative() throws Exception {
        on(PlayerTeleportEvent.class, e -> seen.add(e.getCause() + " " + e.getRelativeTeleportationFlags().stream()
                .map(Enum::name).sorted().collect(Collectors.joining(" "))));
        teleport(7, 0);
        teleport(0, 1 << 5 | 1 << 7);
        expect("EXIT_BED ", "COMMAND VELOCITY_X VELOCITY_Z");
        forget();
    }

    private void arrowsInABodyAsk() throws Exception {
        on(ArrowBodyCountChangeEvent.class, e -> {
            seen.add(e.getOldAmount() + " to " + e.getNewAmount() + " " + e.isReset());
            e.setCancelled(true);
        });
        server.run(() -> {
            Player steve = Bukkit.getPlayerExact("Steve");
            assertNotNull(steve);
            steve.setArrowsInBody(3, true);
            steve.setArrowsInBody(3, false);
            return null;
        });
        expect("0 to 3 false");
        forget();
    }

    private void commandListsAskTwice() throws Exception {
        List<String> asked = new CopyOnWriteArrayList<>();
        on(AsyncPlayerSendCommandsEvent.class, e -> asked.add(e.isAsynchronous() + " " + e.hasFiredAsync()));
        MagnetiteServer magnetite = (MagnetiteServer) Bukkit.getServer();
        assertEquals("\u0004", server.run(() -> magnetite.dispatcher().commandsFor(STEVE)));
        for (int i = 0; asked.size() < 2 && i < 200; i++) {
            BridgeHarnessTest.runTicks(1);
            Thread.sleep(5);
        }
        assertEquals(List.of("true false", "false true"), asked);
        assertTrue(Bukkit.getPlayerExact("Steve").isOnline());
        forget();
    }
}
