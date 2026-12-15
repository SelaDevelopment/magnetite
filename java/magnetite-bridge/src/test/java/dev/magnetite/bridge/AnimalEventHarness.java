package dev.magnetite.bridge;

import static org.junit.jupiter.api.Assertions.assertEquals;

import dev.magnetite.bridge.inventory.ItemCodec;
import io.papermc.paper.event.entity.ElderGuardianAppearanceEvent;
import io.papermc.paper.event.entity.PufferFishStateChangeEvent;
import io.papermc.paper.event.entity.ShulkerDuplicateEvent;
import io.papermc.paper.event.entity.TameableDeathMessageEvent;
import io.papermc.paper.event.entity.WaterBottleSplashEvent;
import io.papermc.paper.event.player.PlayerNameEntityEvent;
import io.papermc.paper.event.player.PlayerToggleEntityAgeLockEvent;
import net.kyori.adventure.text.Component;
import org.bukkit.Bukkit;
import org.bukkit.Material;
import org.bukkit.entity.LivingEntity;
import org.bukkit.event.entity.BatToggleSleepEvent;
import org.bukkit.event.entity.HorseJumpEvent;
import org.bukkit.event.entity.StriderTemperatureChangeEvent;
import org.bukkit.inventory.ItemStack;
import org.bukkit.plugin.Plugin;

/** Payloads of the animal events as Rust builds them. */
final class AnimalEventHarness extends BlockEventHarness {

    private AnimalEventHarness(HookEventHarness.OnServer server, Plugin plugin) {
        super(server, plugin);
    }

    static void run(HookEventHarness.OnServer server) throws Exception {
        AnimalEventHarness h = new AnimalEventHarness(server, Bukkit.getPluginManager().getPlugin("AdapterBase"));
        try {
            h.names();
            h.states();
            h.parents();
            h.messages();
            h.waterBottles();
        } finally {
            h.forget();
        }
    }

    private static Wire.Writer entity(Wire.Writer w, int id, String kind) {
        w.i32(id).text("minecraft:" + kind);
        for (double v : new double[] {1.5, 2, 3.5}) {
            w.i64(Double.doubleToLongBits(v));
        }
        return w;
    }

    // The world and an entity.
    private static Wire.Writer who(int id, String kind) {
        return entity(new Wire.Writer().i32(0), id, kind);
    }

    private static Wire.Writer byPlayer(int id, String kind) {
        return entity(new Wire.Writer().i32(0).i32(STEVE), id, kind);
    }

    private void names() throws Exception {
        on(PlayerNameEntityEvent.class, e -> {
            seen.add(e.getPlayer().getEntityId() + " names " + e.getEntity().getType() + " " + e.getName());
            e.setName(Component.text("Bob"));
            e.setPersistent(false);
        });
        Wire.Reader out = rest(fire(275, byPlayer(70, "cow").text("{\"text\":\"Al\"}")));
        assertEquals(0, out.i32());
        assertEquals("\"Bob\"", out.text());
        assertEquals(0, out.i32());
        expect(STEVE + " names COW " + Component.text("Al"));
    }

    private void states() throws Exception {
        on(HorseJumpEvent.class, e -> {
            seen.add(e.getEntity().getType() + " jumps " + e.getPower());
            refuse(e);
        });
        on(PlayerToggleEntityAgeLockEvent.class, e -> {
            seen.add(e.getEntity().getType() + " " + e.getHand() + " " + e.isAgeLocked());
            e.setCancelled(true);
        });
        on(BatToggleSleepEvent.class, e -> {
            seen.add("awake " + e.isAwake());
            e.setCancelled(true);
        });
        on(PufferFishStateChangeEvent.class, e -> {
            seen.add("puff " + e.getNewPuffState());
            e.setCancelled(true);
        });
        on(StriderTemperatureChangeEvent.class, e -> {
            seen.add("shivers " + e.isShivering());
            e.setCancelled(true);
        });
        assertEquals(1, fire(276, who(71, "horse").i64(Double.doubleToLongBits(0.5)))[0]);
        assertEquals(1, fire(277, byPlayer(72, "pig").bytes(GOLD).i32(1))[0]);
        assertEquals(1, fire(278, who(73, "bat").i32(1))[0]);
        assertEquals(1, fire(279, who(74, "pufferfish").i32(2))[0]);
        assertEquals(1, fire(282, who(75, "strider").i32(1))[0]);
        expect("HORSE jumps 0.5", "PIG HAND true", "awake true", "puff 2", "shivers true");
    }

    private void parents() throws Exception {
        on(ShulkerDuplicateEvent.class, e -> {
            seen.add(e.getEntity().getEntityId() + " of " + e.getParent().getEntityId());
            e.setCancelled(true);
        });
        on(ElderGuardianAppearanceEvent.class, e -> {
            seen.add(e.getEntity().getType() + " sees " + e.getAffectedPlayer().getEntityId());
            e.setCancelled(true);
        });
        assertEquals(1, fire(280, entity(who(76, "shulker"), 77, "shulker"))[0]);
        assertEquals(1, fire(281, who(78, "elder_guardian").i32(STEVE))[0]);
        expect("77 of 76", "ELDER_GUARDIAN sees " + STEVE);
    }

    private void messages() throws Exception {
        on(TameableDeathMessageEvent.class, e -> {
            seen.add(e.getEntity().getType() + " " + e.deathMessage());
            e.deathMessage(Component.text("gone"));
        });
        assertEquals("\"gone\"", rest(fire(283, who(79, "wolf").text("{\"text\":\"died\"}"))).text());
        expect("WOLF " + Component.text("died"));
    }

    private void waterBottles() throws Exception {
        on(WaterBottleSplashEvent.class, e -> {
            seen.add(e.getToDamage().size() + " " + e.getToRehydrate().size() + " " + e.getToExtinguish().size());
            LivingEntity blaze = e.getToDamage().iterator().next();
            e.doNotDamageAsWaterSensitive(blaze);
        });
        byte[] bottle = ItemCodec.encode(new ItemStack(Material.SPLASH_POTION));
        Wire.Writer in = who(80, "splash_potion").bytes(bottle).i32(-1).i32(0);
        entity(in.i32(1), 81, "blaze");
        entity(in.i32(1), 82, "axolotl");
        entity(in.i32(1), 83, "zombie");
        Wire.Reader out = rest(fire(284, in));
        assertEquals(0, out.i32());
        assertEquals(1, out.i32());
        assertEquals(82, out.i32());
        assertEquals(1, out.i32());
        assertEquals(83, out.i32());
        expect("1 1 1");
    }
}
