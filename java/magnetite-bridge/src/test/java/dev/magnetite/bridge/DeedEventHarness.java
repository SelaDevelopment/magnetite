package dev.magnetite.bridge;

import static org.junit.jupiter.api.Assertions.assertEquals;

import com.destroystokyo.paper.event.player.PlayerAttackEntityCooldownResetEvent;
import com.destroystokyo.paper.event.player.PlayerElytraBoostEvent;
import com.destroystokyo.paper.event.player.PlayerLaunchProjectileEvent;
import com.destroystokyo.paper.event.player.PlayerReadyArrowEvent;
import com.destroystokyo.paper.event.player.PlayerStartSpectatingEntityEvent;
import com.destroystokyo.paper.event.player.PlayerStopSpectatingEntityEvent;
import io.papermc.paper.event.entity.EntityLoadCrossbowEvent;
import io.papermc.paper.event.packet.PlayerChunkLoadEvent;
import io.papermc.paper.event.packet.PlayerChunkUnloadEvent;
import io.papermc.paper.event.player.PlayerDeepSleepEvent;
import io.papermc.paper.event.player.PlayerShieldDisableEvent;
import io.papermc.paper.event.player.PlayerSwapWithEquipmentSlotEvent;
import io.papermc.paper.event.player.PlayerTrackEntityEvent;
import io.papermc.paper.event.player.PlayerUntrackEntityEvent;
import org.bukkit.Bukkit;
import org.bukkit.event.Cancellable;
import org.bukkit.event.Event;
import org.bukkit.event.entity.EntityExhaustionEvent;
import org.bukkit.event.player.PlayerPickupArrowEvent;
import org.bukkit.plugin.Plugin;

/** Payloads of the events about players and their items as Rust builds them. */
@SuppressWarnings({"deprecation", "removal"})
final class DeedEventHarness extends BlockEventHarness {

    private DeedEventHarness(HookEventHarness.OnServer server, Plugin plugin) {
        super(server, plugin);
    }

    static void run(HookEventHarness.OnServer server) throws Exception {
        DeedEventHarness h = new DeedEventHarness(server, Bukkit.getPluginManager().getPlugin("AdapterBase"));
        try {
            h.whatPlayersSee();
            h.projectiles();
            h.fights();
            h.bodies();
        } finally {
            h.forget();
        }
    }

    // The world and the player.
    private static Wire.Writer steve() {
        return new Wire.Writer().i32(0).i32(STEVE);
    }

    private static Wire.Writer also(Wire.Writer w, int id, String kind) {
        return num(num(num(w.i32(id).text("minecraft:" + kind), 1.5), 2), 3.5);
    }

    private static Wire.Writer num(Wire.Writer w, double value) {
        return w.i64(Double.doubleToLongBits(value));
    }

    // Writes an event down and cancels it.
    private <E extends Event> void refused(Class<E> type) throws Exception {
        on(type, e -> {
            seen.add(e.getEventName().replace("Event", ""));
            ((Cancellable) e).setCancelled(true);
        });
    }

    private void whatPlayersSee() throws Exception {
        on(PlayerChunkLoadEvent.class, e -> seen.add("load " + e.getChunk().getX() + " " + e.getChunk().getZ()));
        on(PlayerChunkUnloadEvent.class, e -> seen.add("unload " + e.getPlayer().getName()));
        refused(PlayerTrackEntityEvent.class);
        on(PlayerUntrackEntityEvent.class, e -> seen.add("lost " + e.getEntity().getType()));
        assertEquals(0, fire(253, steve().i32(2).i32(-3).i32(1)).length);
        assertEquals(0, fire(253, steve().i32(2).i32(-3).i32(0)).length);
        assertEquals(1, fire(254, also(steve(), 60, "cow"))[0]);
        assertEquals(0, fire(255, also(steve(), 60, "cow")).length);
        expect("load 2 -3", "unload Steve", "PlayerTrackEntity", "lost COW");
    }

    private void projectiles() throws Exception {
        on(PlayerReadyArrowEvent.class, e -> {
            seen.add(e.getBow().getType() + " with " + e.getArrow().getType());
            e.setCancelled(true);
        });
        on(EntityLoadCrossbowEvent.class, e -> {
            seen.add("load " + e.getHand());
            e.setConsumeItem(false);
        });
        on(PlayerLaunchProjectileEvent.class, e -> {
            seen.add("launch " + e.getProjectile().getType() + " " + e.getItemStack().getAmount());
            e.setShouldConsume(false);
        });
        on(PlayerElytraBoostEvent.class, e -> {
            seen.add("boost " + e.getHand());
            e.setCancelled(true);
        });
        on(PlayerPickupArrowEvent.class, e -> {
            seen.add("pick up " + e.getArrow().getType() + " as " + e.getItem().getType());
            e.setCancelled(true);
        });
        assertEquals(1, fire(257, steve().bytes(STONES).bytes(GOLD))[0]);
        Wire.Writer crossbow = new Wire.Writer().i32(0);
        assertEquals(0, rest(fire(258, also(crossbow, 61, "pillager").bytes(STONES).i32(1))).i32());
        assertEquals(0, rest(fire(259, also(steve().bytes(STONES), 62, "snowball"))).i32());
        byte[] boost = fire(260, also(steve().bytes(STONES).i32(0), 63, "firework_rocket"));
        assertEquals(1, boost[0]);
        assertEquals(1, rest(boost).i32());
        assertEquals(1, fire(261, also(also(steve(), 64, "item"), 65, "arrow"))[0]);
        expect("STONE with GOLD_BLOCK", "load OFF_HAND", "launch SNOWBALL 3", "boost HAND", "pick up ARROW as ITEM");
    }

    private void fights() throws Exception {
        on(PlayerAttackEntityCooldownResetEvent.class, e -> {
            seen.add("reset " + e.getCooledAttackStrength());
            e.setCancelled(true);
        });
        on(PlayerShieldDisableEvent.class, e -> {
            seen.add("shield " + e.getDamager().getName());
            e.setCooldown(e.getCooldown() * 2);
        });
        on(PlayerSwapWithEquipmentSlotEvent.class, e -> {
            seen.add(e.getSlot() + " " + e.getItemInHand().getType() + " " + e.getItemToSwap().getType());
            e.setCancelled(true);
        });
        assertEquals(1, fire(263, num(also(steve(), 66, "cow"), 0.5))[0]);
        assertEquals(200, rest(fire(264, steve().i32(STEVE).i32(100))).i32());
        assertEquals(1, fire(265, steve().bytes(STONES).text("head").bytes(GOLD))[0]);
        expect("reset 0.5", "shield Steve", "HEAD STONE GOLD_BLOCK");
    }

    private void bodies() throws Exception {
        on(EntityExhaustionEvent.class, e -> {
            seen.add(e.getExhaustionReason() + " " + e.getExhaustion());
            e.setExhaustion(1);
        });
        on(PlayerStartSpectatingEntityEvent.class, e -> seen.add("from " + e.getCurrentSpectatorTarget().getName()));
        refused(PlayerStopSpectatingEntityEvent.class);
        refused(PlayerDeepSleepEvent.class);
        assertEquals(1, Double.longBitsToDouble(rest(fire(256, num(steve().text("JUMP"), 0.25))).i64()));
        assertEquals(0, fire(262, steve().i32(STEVE).i32(STEVE))[0]);
        assertEquals(1, fire(262, steve().i32(STEVE).i32(-1))[0]);
        assertEquals(1, fire(266, steve())[0]);
        expect("JUMP 0.25", "from Steve", "PlayerStopSpectatingEntity", "PlayerDeepSleep");
    }
}
