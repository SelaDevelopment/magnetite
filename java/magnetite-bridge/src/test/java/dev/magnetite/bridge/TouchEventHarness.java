package dev.magnetite.bridge;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotEquals;

import io.papermc.paper.event.entity.EntityInsideBlockEvent;
import io.papermc.paper.event.entity.EntityPortalReadyEvent;
import org.bukkit.Bukkit;
import org.bukkit.event.Event;
import org.bukkit.event.block.BlockRedstoneEvent;
import org.bukkit.event.entity.EntityInteractEvent;
import org.bukkit.event.entity.EntityPortalEnterEvent;
import org.bukkit.event.entity.EntityPortalEvent;
import org.bukkit.event.entity.EntityPortalExitEvent;
import org.bukkit.event.player.PlayerInteractEvent;
import org.bukkit.event.player.PlayerPortalEvent;
import org.bukkit.plugin.Plugin;
import org.bukkit.util.Vector;

/** Payloads of the touch and portal events as Rust builds them. */
final class TouchEventHarness extends BlockEventHarness {

    private TouchEventHarness(HookEventHarness.OnServer server, Plugin plugin) {
        super(server, plugin);
    }

    static void run(HookEventHarness.OnServer server) throws Exception {
        TouchEventHarness h = new TouchEventHarness(server, Bukkit.getPluginManager().getPlugin("AdapterBase"));
        try {
            h.touchedBlocks();
            h.enteringPortals();
            h.portalTargets();
            h.leavingPortals();
        } finally {
            h.forget();
        }
    }

    private static Wire.Writer num(Wire.Writer w, double... values) {
        for (double v : values) {
            w.i64(Double.doubleToLongBits(v));
        }
        return w;
    }

    // The world and an entity.
    private static Wire.Writer who(int id, String kind) {
        return num(new Wire.Writer().i32(0).i32(id).text("minecraft:" + kind), 1.5, 2, 3.5);
    }

    private static Wire.Writer block(Wire.Writer w) {
        return w.i32(4).i32(5).i32(6);
    }

    private static double num(Wire.Reader in) {
        return Double.longBitsToDouble(in.i64());
    }

    private void touchedBlocks() throws Exception {
        on(PlayerInteractEvent.class, e -> {
            seen.add(e.getAction() + " " + e.getHand() + " " + spot(e.getClickedBlock()));
            e.setUseInteractedBlock(Event.Result.DENY);
        });
        on(EntityInteractEvent.class, e -> {
            seen.add(e.getEntityType() + " " + spot(e.getBlock()));
            e.setCancelled(true);
        });
        on(BlockRedstoneEvent.class, e -> {
            seen.add(e.getOldCurrent() + " to " + e.getNewCurrent());
            e.setNewCurrent(7);
        });
        on(EntityInsideBlockEvent.class, e -> {
            seen.add("inside " + spot(e.getBlock()));
            e.setCancelled(true);
        });
        assertEquals(1, fire(267, block(who(STEVE, "player")))[0]);
        assertEquals(1, fire(267, block(who(70, "cow")))[0]);
        assertEquals(7, rest(fire(268, at(4, 5, 6).i32(0).i32(15))).i32());
        assertEquals(1, fire(269, block(who(70, "cow")))[0]);
        expect("PHYSICAL null 4 5 6", "COW 4 5 6", "0 to 15", "inside 4 5 6");
    }

    private void enteringPortals() throws Exception {
        on(EntityPortalEnterEvent.class, e -> {
            seen.add(e.getPortalType() + " at " + e.getLocation().getBlockY());
            e.setCancelled(true);
        });
        on(EntityPortalReadyEvent.class, e -> {
            seen.add("ready " + e.getPortalType());
            e.setTargetWorld(null);
        });
        assertEquals(1, fire(270, block(who(70, "cow").i32(2)))[0]);
        assertEquals(1, fire(271, who(70, "cow").i32(1).i32(0))[0]);
        expect("END_GATEWAY at 5", "ready ENDER");
    }

    private void portalTargets() throws Exception {
        on(PlayerPortalEvent.class, e -> {
            seen.add(e.getCause() + " " + e.getSearchRadius() + " " + e.getCanCreatePortal());
            e.setTo(e.getTo().add(1, 2, 3));
            e.setSearchRadius(9);
            e.setCanCreatePortal(false);
            e.setCreationRadius(4);
        });
        on(EntityPortalEvent.class, e -> {
            seen.add(e.getPortalType() + " " + e.getCreationRadius());
            e.setTo(null);
        });
        Wire.Writer steve = num(who(STEVE, "player").i32(0).i32(0), 10, 20, 30, 45, 5);
        Wire.Reader in = rest(fire(272, steve.i32(128).i32(1).i32(16)));
        assertEquals(0, in.i32());
        for (double v : new double[] {11, 22, 33, 45, 5}) {
            assertEquals(v, num(in));
        }
        assertEquals(9, in.i32());
        assertEquals(0, in.i32());
        assertEquals(4, in.i32());
        Wire.Writer cow = num(who(70, "cow").i32(1).i32(0), 10, 20, 30, 0, 0);
        assertEquals(1, fire(272, cow.i32(0).i32(1).i32(0))[0]);
        expect("NETHER_PORTAL 128 true", "ENDER 0");
    }

    private void leavingPortals() throws Exception {
        on(EntityPortalExitEvent.class, e -> {
            seen.add("leaves with " + e.getBefore().getY() + " then " + e.getAfter().getY());
            e.setAfter(new Vector(1, 2, 3));
            e.setCancelled(seen.size() > 1);
        });
        double[][] wanted = {{10, 20, 30, 0, 0, 1, 2, 3}, {0.5, 0.5}};
        for (double[] want : wanted) {
            Wire.Reader in = rest(fire(274, num(who(70, "cow").i32(0), 10, 20, 30, 0, 0, 0, 0.5, 0, 0, 0.25, 0)));
            assertEquals(0, in.i32());
            double[] got = new double[8];
            for (int i = 0; i < got.length; i++) {
                got[i] = num(in);
            }
            if (want.length == got.length) {
                assertArrayEquals(want, got);
            } else {
                assertNotEquals(20, got[1]);
                assertEquals(0.5, got[6]);
            }
        }
        expect("leaves with 0.5 then 0.25", "leaves with 0.5 then 0.25");
    }
}
