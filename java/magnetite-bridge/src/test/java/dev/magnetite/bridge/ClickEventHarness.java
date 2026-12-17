package dev.magnetite.bridge;

import static org.junit.jupiter.api.Assertions.assertEquals;

import org.bukkit.Bukkit;
import org.bukkit.event.Event;
import org.bukkit.event.inventory.InventoryClickEvent;
import org.bukkit.event.inventory.InventoryCloseEvent;
import org.bukkit.event.inventory.InventoryOpenEvent;
import org.bukkit.event.inventory.PrepareItemCraftEvent;
import org.bukkit.event.player.PlayerInteractEvent;
import org.bukkit.plugin.Plugin;
import org.bukkit.util.Vector;

/** Payloads of clicks in the world and in menus as Rust builds them. */
final class ClickEventHarness extends BlockEventHarness {

    private static final int INTERACT = 18;
    private static final int MENU_CLICK = 22;
    private static final int MENU_OPEN = 24;
    private static final int MENU_CLOSE = 23;
    private static final int PREPARE_CRAFT = 52;
    private static final int ITEM_ALLOWED = 8;

    private ClickEventHarness(HookEventHarness.OnServer server, Plugin plugin) {
        super(server, plugin);
    }

    static void run(HookEventHarness.OnServer server) throws Exception {
        ClickEventHarness h = new ClickEventHarness(server, Bukkit.getPluginManager().getPlugin("AdapterBase"));
        try {
            h.clicksKnowTheirPoint();
            h.clicksStartWithWhatIsDenied();
            h.slotsHaveAKind();
            h.thePlayerOfAMenuViewsIt();
            h.aCraftingGridBelongsToItsPlayer();
        } finally {
            h.forget();
        }
    }

    // A main hand click on the top of a block.
    private static Wire.Writer click(int action, int known) {
        Wire.Writer w = new Wire.Writer().i32(STEVE).i32(action).i32(0).i32(1).i32(2).i32(3).i32(1)
                .bytes(STONES).i32(known);
        if ((known & 4) != 0) {
            for (double v : new double[] {1.25, 3, 3.5}) {
                w.i64(Double.doubleToLongBits(v));
            }
        }
        return w;
    }

    @SuppressWarnings("deprecation")
    private void clicksKnowTheirPoint() throws Exception {
        on(PlayerInteractEvent.class, e -> {
            Vector at = e.getClickedPosition();
            seen.add(at == null ? "none" : at.getX() + " " + at.getY() + " " + e.getInteractionPoint().getZ());
        });
        fire(INTERACT, click(3, 4));
        fire(INTERACT, click(1, 0));
        expect("0.25 1.0 3.5", "none");
        forget();
    }

    private void clicksStartWithWhatIsDenied() throws Exception {
        on(PlayerInteractEvent.class, e -> {
            seen.add(e.useInteractedBlock() + " " + e.useItemInHand());
            if (seen.size() == 3) {
                e.setUseItemInHand(Event.Result.ALLOW);
            }
        });
        assertEquals(2, fire(INTERACT, click(3, 5))[0]);
        assertEquals(4, fire(INTERACT, click(3, 6))[0]);
        assertEquals(ITEM_ALLOWED, fire(INTERACT, click(3, 6))[0]);
        expect("DENY DEFAULT", "ALLOW DENY", "ALLOW DENY");
        forget();
    }

    // A click in a menu with some own slots.
    private void menu(int code, int own, int slot) throws Exception {
        Wire.Writer w = new Wire.Writer().i32(STEVE).i32(0).i32(code).i32(slot).i32(0).i32(0).text("PICKUP_ALL")
                .i32(0).text("").i32(own);
        for (int i = 0; i < own + 2; i++) {
            w.bytes(new byte[0]);
        }
        assertEquals(0, fire(MENU_CLICK, w).length, "nothing stops it");
    }

    private void slotsHaveAKind() throws Exception {
        on(InventoryClickEvent.class, e -> seen.add(e.getSlotType() + " " + e.getResult()));
        // The last slot of the rows and the hotbar of a chest.
        menu(3, 27, 26);
        menu(3, 27, 55);
        menu(3, 27, 56);
        menu(120, 3, 2);
        menu(120, 3, 3);
        menu(0, 5, 36);
        menu(0, 5, -999);
        expect("CONTAINER ALLOW", "CONTAINER ALLOW", "QUICKBAR ALLOW", "RESULT ALLOW", "CONTAINER ALLOW",
                "QUICKBAR ALLOW", "OUTSIDE ALLOW");
        forget();
    }

    private void thePlayerOfAMenuViewsIt() throws Exception {
        on(InventoryOpenEvent.class, e -> {
            seen.add("open " + e.getViewers().size());
            e.setCancelled(true);
        });
        on(InventoryCloseEvent.class, e -> seen.add("close " + e.getViewers().size()));
        Wire.Writer open = new Wire.Writer().i32(STEVE).i32(3).text("").i32(27);
        Wire.Writer close = new Wire.Writer().i32(STEVE).i32(0).i32(3).i32(27);
        for (int i = 0; i < 27; i++) {
            open.bytes(new byte[0]);
            close.bytes(new byte[0]);
        }
        assertEquals(1, fire(MENU_OPEN, open)[0]);
        fire(MENU_CLOSE, close.i32(0));
        expect("open 1", "close 1");
        forget();
    }

    private void aCraftingGridBelongsToItsPlayer() throws Exception {
        on(PrepareItemCraftEvent.class, e -> {
            boolean own = e.getInventory().getHolder() == e.getView().getPlayer();
            seen.add(e.getViewers().size() + " " + own);
        });
        Wire.Writer w = new Wire.Writer().i32(STEVE).i32(0).bytes(STONES).i32(4);
        for (int i = 0; i < 4; i++) {
            w.bytes(new byte[0]);
        }
        assertEquals(0, fire(PREPARE_CRAFT, w.text("").i32(0)).length, "the result stays");
        expect("1 true");
        forget();
    }
}
