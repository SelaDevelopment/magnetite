package dev.magnetite.bridge;

import static org.junit.jupiter.api.Assertions.assertEquals;

import io.papermc.paper.event.entity.EntityAttemptSmashAttackEvent;
import io.papermc.paper.event.entity.EntityAttemptSpinAttackEvent;
import io.papermc.paper.event.entity.EntityBreakByEntityEvent;
import io.papermc.paper.event.entity.EntityBreakEvent;
import io.papermc.paper.event.entity.EntityCollideWithEntityEvent;
import io.papermc.paper.event.entity.EntityDamageItemEvent;
import io.papermc.paper.event.entity.EntityEffectTickEvent;
import io.papermc.paper.event.entity.EntityLandEvent;
import io.papermc.paper.event.entity.EntityLungeEvent;
import io.papermc.paper.event.entity.EntityMoveEvent;
import io.papermc.paper.event.entity.EntityPotentSulfurLaunchEvent;
import io.papermc.paper.event.entity.EntityToggleSitEvent;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;
import org.bukkit.Bukkit;
import org.bukkit.Location;
import org.bukkit.entity.Entity;
import org.bukkit.event.Event;
import org.bukkit.event.entity.ArrowBodyCountChangeEvent;
import org.bukkit.plugin.Plugin;

/** Payloads of the events about entity bodies as Rust builds them. */
class BodyEventHarness extends BlockEventHarness {

    BodyEventHarness(HookEventHarness.OnServer server, Plugin plugin) {
        super(server, plugin);
    }

    static void run(HookEventHarness.OnServer server) throws Exception {
        BodyEventHarness h = new BodyEventHarness(server, Bukkit.getPluginManager().getPlugin("AdapterBase"));
        try {
            h.amounts();
            HookEventHarness.withHostCalls(h::places);
            h.states();
            h.attacks();
            h.meetings();
            h.moves();
        } finally {
            h.forget();
        }
    }

    static Wire.Writer doubles(Wire.Writer w, double... values) {
        for (double v : values) {
            w.i64(Double.doubleToLongBits(v));
        }
        return w;
    }

    static Wire.Writer entity(Wire.Writer w, int id, String kind) {
        return doubles(w.i32(id).text("minecraft:" + kind), 1.5, 2, 3.5);
    }

    // The world and an entity.
    static Wire.Writer who(int id, String kind) {
        return entity(new Wire.Writer().i32(0), id, kind);
    }

    static double real(Wire.Reader in) {
        return Double.longBitsToDouble(in.i64());
    }

    static String place(Location at) {
        return at.getX() + " " + at.getY() + " " + at.getZ() + " " + at.getYaw() + " " + at.getPitch();
    }

    // An entity stands where its event says until the event ends.
    private Void places() throws Exception {
        FakeRust.mobs = (op, in) -> op == HostCall.MOB_GET
                ? MobEventHarness.record(in.i32(), "minecraft:cow", new UUID(6, 94), -1) : null;
        try {
            Entity[] cow = new Entity[1];
            on(EntityLandEvent.class, e -> {
                cow[0] = e.getEntity();
                Location into = new Location(null, 0, 0, 0);
                seen.add(place(e.getEntity().getLocation()) + " " + place(e.getEntity().getLocation(into)));
            });
            Wire.Writer at = doubles(new Wire.Writer().i32(0).i32(94).text("minecraft:cow"), 7, 8, 9);
            fire(286, doubles(at.i32(4).i32(5).i32(6), 8));
            expect("COW on 4 5 6 from 8.0", "7.0 8.0 9.0 0.0 0.0 7.0 8.0 9.0 0.0 0.0");
            assertEquals("1.5 80.0 2.5 0.0 0.0", server.run(() -> place(cow[0].getLocation())));
            ticks(cow[0]);
        } finally {
            FakeRust.mobs = (op, in) -> null;
            FakeRust.loadLevel = 0;
        }
        return null;
    }

    // A chunk without a player ticks when Rust says so.
    private void ticks(Entity cow) throws Exception {
        Map<Integer, double[]> stood = new HashMap<>();
        FakeRust.PLAYERS.forEach((id, player) -> stood.put(id, player.location()));
        FakeRust.PLAYERS.values().forEach(player -> player.move(new double[] {9000, 70, 9000, 0, 0}));
        try {
            assertEquals(false, server.run(cow::isTicking));
            FakeRust.loadLevel = 3;
            assertEquals(true, server.run(cow::isTicking));
        } finally {
            stood.forEach((id, at) -> FakeRust.PLAYERS.get(id).move(at));
        }
    }

    private void amounts() throws Exception {
        on(ArrowBodyCountChangeEvent.class, e -> {
            seen.add(e.getOldAmount() + " to " + e.getNewAmount() + " " + e.isReset());
            e.setNewAmount(5);
        });
        on(EntityLandEvent.class, e -> {
            seen.add(e.getEntity().getType() + " on " + spot(e.getBlock()) + " from " + e.getFallDistance());
            e.setFallDistance(1.5);
        });
        on(EntityDamageItemEvent.class, e -> {
            seen.add(e.getItem().getType() + " " + e.getDamage());
            e.setDamage(7);
        });
        on(EntityLungeEvent.class, e -> {
            seen.add("lunge " + e.getLungePower());
            e.setLungePower(4);
        });
        assertEquals(5, rest(fire(285, who(90, "zombie").i32(1).i32(2).i32(0))).i32());
        assertEquals(1.5, real(rest(fire(286, doubles(who(91, "cow").i32(4).i32(5).i32(6), 8)))));
        assertEquals(7, rest(fire(288, who(92, "wolf").bytes(GOLD).i32(3))).i32());
        assertEquals(4, rest(fire(292, who(93, "zombie").i32(2))).i32());
        expect("1 to 2 false", "COW on 4 5 6 from 8.0", "GOLD_BLOCK 3", "lunge 2");
    }

    private void states() throws Exception {
        on(EntityEffectTickEvent.class, e -> {
            seen.add(e.getType().getKey() + " " + e.getAmplifier());
            refuse(e);
        });
        on(EntityToggleSitEvent.class, e -> {
            seen.add("sits " + e.getSittingState());
            refuse(e);
        });
        on(EntityBreakEvent.class, e -> {
            String by = e instanceof EntityBreakByEntityEvent other ? " " + other.getRemover().getType() + " "
                    + other.getDamageSource().getDamageType().getKey() : "";
            seen.add(e.getEntity().getType() + " " + e.getCause() + by + (e.isCancelled() ? " kept" : ""));
            refuse(e);
        });
        assertEquals(1, fire(287, who(94, "pig").text("minecraft:poison").i32(1))[0]);
        assertEquals(1, fire(289, who(95, "cat").i32(1))[0]);
        Wire.Writer alone = who(96, "cushion").text("PHYSICS");
        assertEquals(1, fire(296, doubles(alone.i32(-1).text(""), 0, 0, 0).text("").i32(0))[0]);
        Wire.Writer hit = entity(who(96, "cushion").text("ENTITY"), 97, "zombie");
        assertEquals(1, fire(296, hit.text("minecraft:mob_attack").i32(1))[0]);
        expect("minecraft:poison 1", "sits true", "CUSHION PHYSICS", "CUSHION ENTITY ZOMBIE minecraft:mob_attack kept");
    }

    private void attacks() throws Exception {
        on(EntityAttemptSmashAttackEvent.class, e -> {
            seen.add(e.getEntity().getEntityId() + " smashes " + e.getTarget().getEntityId() + " "
                    + e.getOriginalResult());
            e.setResult(e.getOriginalResult() ? Event.Result.DENY : Event.Result.DEFAULT);
        });
        on(EntityAttemptSpinAttackEvent.class, e -> {
            seen.add(e.getEntity().getEntityId() + " spins into " + e.getTarget().getEntityId());
            refuse(e);
        });
        assertEquals(0, rest(fire(290, entity(who(98, "zombie"), 99, "pig").bytes(GOLD).i32(1))).i32());
        assertEquals(0, rest(fire(290, entity(who(98, "zombie"), 99, "pig").bytes(GOLD).i32(0))).i32());
        assertEquals(1, fire(291, entity(who(98, "zombie"), 99, "pig"))[0]);
        expect("98 smashes 99 true", "98 smashes 99 false", "98 spins into 99");
    }

    private void meetings() throws Exception {
        on(EntityCollideWithEntityEvent.class, e -> {
            List<Integer> ids = e.getEntities().stream().map(Entity::getEntityId).toList();
            seen.add("meet " + ids);
            refuse(e);
        });
        on(EntityPotentSulfurLaunchEvent.class, e -> seen.add(spot(e.getSulfurBlock()) + " "
                + e.getSourceLocation().getY() + " " + e.getLaunchVelocity().getY()));
        assertEquals(1, fire(293, entity(who(100, "cow"), 101, "pig"))[0]);
        fire(294, doubles(who(102, "sheep").i32(1).i32(2).i32(3), 1.5, 6, 3.5, 0, 0.25, 0));
        expect("meet [100, 101]", "1 2 3 6.0 0.25");
    }

    private void moves() throws Exception {
        on(EntityMoveEvent.class, e -> {
            seen.add(place(e.getFrom()) + " to " + place(e.getTo()));
            Location to = e.getTo().clone();
            to.setX(9);
            e.setTo(to);
        });
        Wire.Reader out = rest(fire(295, doubles(who(103, "cow"), 1, 2, 3, 10, 20, 2, 2, 3, 30, 40)));
        assertEquals(1, out.i32());
        assertEquals(9.0, real(out));
        expect("1.0 2.0 3.0 10.0 20.0 to 2.0 2.0 3.0 30.0 40.0");
    }
}
