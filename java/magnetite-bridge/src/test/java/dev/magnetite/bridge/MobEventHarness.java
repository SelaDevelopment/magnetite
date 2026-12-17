package dev.magnetite.bridge;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertInstanceOf;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

import com.destroystokyo.paper.event.entity.CreeperIgniteEvent;
import com.destroystokyo.paper.event.entity.EnderDragonFireballHitEvent;
import com.destroystokyo.paper.event.entity.EnderDragonFlameEvent;
import com.destroystokyo.paper.event.entity.EnderDragonShootFireballEvent;
import com.destroystokyo.paper.event.entity.EndermanAttackPlayerEvent;
import com.destroystokyo.paper.event.entity.EndermanEscapeEvent;
import com.destroystokyo.paper.event.entity.EntityJumpEvent;
import com.destroystokyo.paper.event.entity.EntityPathfindEvent;
import com.destroystokyo.paper.event.entity.EntityZapEvent;
import com.destroystokyo.paper.event.entity.ExperienceOrbMergeEvent;
import com.destroystokyo.paper.event.entity.PhantomPreSpawnEvent;
import com.destroystokyo.paper.event.entity.PlayerNaturallySpawnCreaturesEvent;
import com.destroystokyo.paper.event.entity.PreCreatureSpawnEvent;
import com.destroystokyo.paper.event.entity.ProjectileCollideEvent;
import com.destroystokyo.paper.event.entity.SkeletonHorseTrapEvent;
import com.destroystokyo.paper.event.entity.SlimeChangeDirectionEvent;
import com.destroystokyo.paper.event.entity.SlimePathfindEvent;
import com.destroystokyo.paper.event.entity.ThrownEggHatchEvent;
import com.destroystokyo.paper.event.entity.TurtleGoHomeEvent;
import com.destroystokyo.paper.event.entity.TurtleLayEggEvent;
import com.destroystokyo.paper.event.entity.WitchReadyPotionEvent;
import com.destroystokyo.paper.event.entity.WitchThrowPotionEvent;
import dev.magnetite.bridge.entity.MagnetiteMob;
import io.papermc.paper.event.entity.EntityIgniteEvent;
import java.util.List;
import java.util.Map;
import java.util.UUID;
import java.util.concurrent.ConcurrentHashMap;
import org.bukkit.Bukkit;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.entity.EnderDragon;
import org.bukkit.entity.EnderDragonPart;
import org.bukkit.entity.EntityType;
import org.bukkit.entity.ExperienceOrb;
import org.bukkit.entity.Villager;
import org.bukkit.event.Cancellable;
import org.bukkit.event.Event;
import org.bukkit.event.entity.CreeperPowerEvent;
import org.bukkit.event.entity.EnderDragonChangePhaseEvent;
import org.bukkit.event.entity.EntityEnterBlockEvent;
import org.bukkit.event.entity.EntityEnterLoveModeEvent;
import org.bukkit.event.entity.EntitySpellCastEvent;
import org.bukkit.event.entity.ExpBottleEvent;
import org.bukkit.event.entity.FireworkExplodeEvent;
import org.bukkit.event.entity.PigZapEvent;
import org.bukkit.event.entity.PigZombieAngerEvent;
import org.bukkit.event.entity.ProjectileHitEvent;
import org.bukkit.event.entity.SheepRegrowWoolEvent;
import org.bukkit.event.entity.VillagerCareerChangeEvent;
import org.bukkit.event.player.PlayerEggThrowEvent;
import org.bukkit.inventory.ItemStack;
import org.bukkit.plugin.Plugin;
import org.bukkit.util.BoundingBox;
import org.bukkit.util.Vector;

/** Payloads of the mob events as Rust builds them. */
@SuppressWarnings({"deprecation", "removal"})
final class MobEventHarness extends BlockEventHarness {

    private MobEventHarness(HookEventHarness.OnServer server, Plugin plugin) {
        super(server, plugin);
    }

    static void run(HookEventHarness.OnServer server) throws Exception {
        MobEventHarness h = new MobEventHarness(server, Bukkit.getPluginManager().getPlugin("AdapterBase"));
        try {
            h.movesAndPaths();
            h.turtlesAndWitches();
            h.dragons();
            HookEventHarness.withHostCalls(h::dragonParts);
            HookEventHarness.withHostCalls(h::orbFacts);
            h.creepersAndEndermen();
            h.animalsAndVillagers();
            h.thrownThings();
            h.lightningOrbsAndTraps();
            h.spawnTries();
        } finally {
            h.forget();
        }
    }

    // The world and an entity in it.
    private static Wire.Writer mob(int id, String kind) {
        return also(new Wire.Writer().i32(0), id, kind);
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

    private void movesAndPaths() throws Exception {
        refused(EntityJumpEvent.class);
        on(EntityPathfindEvent.class, e -> seen.add("path " + e.getLoc().getX() + " " + e.getTargetEntity().getName()));
        on(SlimePathfindEvent.class, e -> {
            seen.add(e.getEventName());
            if (e instanceof SlimeChangeDirectionEvent turn) {
                turn.setNewYaw(turn.getNewYaw() + 10);
            }
        });
        assertEquals(1, fire(226, mob(40, "cow"))[0]);
        assertEquals(0, fire(227, num(num(num(mob(40, "cow"), 5), 6), 7).i32(STEVE))[0]);
        expect("EntityJump", "path 5.0 Steve");
        for (int what = 0; what < 4; what++) {
            Wire.Reader yaw = rest(fire(228, num(mob(41, "slime").i32(what), 20).i32(STEVE)));
            assertEquals(what == 2 ? 30 : 20, Double.longBitsToDouble(yaw.i64()));
        }
        expect("SlimeWanderEvent", "SlimeSwimEvent", "SlimeChangeDirectionEvent", "SlimeTargetLivingEntityEvent");
    }

    private void turtlesAndWitches() throws Exception {
        refused(TurtleGoHomeEvent.class);
        on(TurtleLayEggEvent.class, e -> {
            seen.add("lay " + e.getEggCount() + " " + spot(e.getLocation().getBlock()));
            e.setEggCount(4);
        });
        on(WitchReadyPotionEvent.class, e -> e.setPotion(new ItemStack(Material.STONE, 2)));
        on(WitchThrowPotionEvent.class, e -> {
            seen.add("throw at " + e.getTarget().getName());
            e.setCancelled(true);
        });
        assertEquals(1, fire(229, mob(42, "turtle").i32(0).i32(1).i32(2).i32(3).i32(0))[0]);
        assertEquals(4, rest(fire(229, mob(42, "turtle").i32(2).i32(1).i32(2).i32(3).i32(1))).i32());
        assertEquals(2, amount(rest(fire(230, mob(43, "witch").i32(1).i32(-1).bytes(STONES)))));
        assertEquals(1, fire(230, mob(43, "witch").i32(2).i32(STEVE).bytes(STONES))[0]);
        expect("TurtleGoHome", "lay 1 1 2 3", "throw at Steve");
    }

    private void dragons() throws Exception {
        on(EnderDragonChangePhaseEvent.class, e -> {
            seen.add(e.getCurrentPhase() + " to " + e.getNewPhase());
            e.setNewPhase(EnderDragon.Phase.HOVER);
        });
        refused(EnderDragonShootFireballEvent.class);
        refused(EnderDragonFlameEvent.class);
        on(EnderDragonFireballHitEvent.class, e -> seen.add("hit " + e.getTargets().size()));
        byte[] phase = fire(231, mob(44, "ender_dragon").i32(0).i32(3));
        assertEquals(EnderDragon.Phase.HOVER.ordinal(), rest(phase).i32());
        assertEquals(1, fire(232, also(mob(44, "ender_dragon"), 45, "dragon_fireball"))[0]);
        assertEquals(1, fire(232, also(mob(44, "ender_dragon"), 46, "area_effect_cloud"))[0]);
        Wire.Writer hit = also(mob(45, "dragon_fireball"), 46, "area_effect_cloud");
        assertEquals(0, fire(233, hit.i32(2).i32(STEVE).i32(-1))[0]);
        fire(231, mob(44, "ender_dragon").i32(-1).i32(10));
        expect("CIRCLING to LAND_ON_PORTAL", "EnderDragonShootFireball", "EnderDragonFlame", "hit 1",
                "null to HOVER");
    }

    private Void dragonParts() throws Exception {
        UUID uuid = new UUID(5, 70);
        Map<String, Object> state = new ConcurrentHashMap<>(Map.of("podium", "3,70,4", "death_ticks", 12L,
                "parts", "1.5,80.0,2.5;" + "8.0,81.0,9.0;".repeat(7)));
        FakeRust.mobs = (op, in) -> {
            int id = in.i32();
            return op == HostCall.MOB_GET ? dragonRecord(id, uuid) : dragonState(state, in.text(), in);
        };
        try {
            server.run(() -> {
                EnderDragon dragon = assertInstanceOf(EnderDragon.class, MagnetiteMob.byId(70));
                List<EnderDragonPart> parts = dragon.getParts().stream().map(EnderDragonPart.class::cast).toList();
                assertEquals(8, parts.size());
                EnderDragonPart head = parts.get(0);
                assertEquals(71, head.getEntityId());
                assertEquals(new UUID(5, 71), head.getUniqueId());
                assertEquals(dragon, head.getParent());
                assertEquals(EntityType.ENDER_DRAGON, head.getType());
                assertEquals(new BoundingBox(1, 80, 2, 2, 81, 3), head.getBoundingBox());
                assertEquals(new Vector(8, 81, 9), parts.get(7).getLocation().toVector());
                assertEquals(150, head.getHealth());
                assertTrue(head.isValid());
                // An id of a part leads to the same part.
                assertEquals(head, MagnetiteMob.byId(71));
                assertInstanceOf(EnderDragonPart.class, MagnetiteMob.byId(78));
                assertEquals(12, dragon.getDeathAnimationTicks());
                assertEquals(new Vector(3, 70, 4), dragon.getPodium().toVector());
                dragon.setPodium(new Location(dragon.getWorld(), 5.5, 6, 7.5));
                assertEquals("5,6,7", state.get("podium"));
                dragon.setPodium(null);
                assertEquals("0,0,0", state.get("podium"));
                return null;
            });
        } finally {
            FakeRust.mobs = (op, in) -> null;
        }
        return null;
    }

    private Void orbFacts() throws Exception {
        UUID villager = new UUID(6, 1);
        UUID buyer = new UUID(6, 2);
        Map<String, Object> state = new ConcurrentHashMap<>(Map.of("orb_reason", "VILLAGER_TRADE",
                "orb_trigger", buyer.toString(), "orb_source", villager.toString()));
        FakeRust.mobs = (op, in) -> {
            int id = in.i32();
            return op == HostCall.MOB_GET ? record(id, "minecraft:experience_orb", new UUID(6, 80), -1)
                    : dragonState(state, in.text(), in);
        };
        try {
            server.run(() -> {
                ExperienceOrb orb = assertInstanceOf(ExperienceOrb.class, MagnetiteMob.byId(80));
                assertEquals(ExperienceOrb.SpawnReason.VILLAGER_TRADE, orb.getSpawnReason());
                assertEquals(buyer, orb.getTriggerEntityId());
                assertEquals(villager, orb.getSourceEntityId());
                assertFalse(orb.isFromBottle());
                state.clear();
                assertEquals(ExperienceOrb.SpawnReason.UNKNOWN, orb.getSpawnReason());
                assertNull(orb.getTriggerEntityId());
                return null;
            });
        } finally {
            FakeRust.mobs = (op, in) -> null;
        }
        return null;
    }

    // The dragon has the id 70 and its parts have the next eight ids.
    private static byte[] dragonRecord(int id, UUID uuid) {
        if (id < 70 || id > 78) {
            return null;
        }
        String kind = id == 70 ? "minecraft:ender_dragon" : "magnetite:dragon_part";
        return record(id, kind, uuid, id == 70 ? -1 : 70);
    }

    private static byte[] record(int id, String kind, UUID uuid, int parent) {
        Wire.Writer w = new Wire.Writer().i32(id).text(kind);
        w.i64(uuid.getMostSignificantBits()).i64(uuid.getLeastSignificantBits()).i32(0);
        for (double v : new double[] {1.5, 80, 2.5, 0, 0, 0, 0, 0, 150, 200}) {
            num(w, v);
        }
        // An orb is alive but no living entity.
        int flags = kind.equals("minecraft:experience_orb") ? 1 : 33;
        return w.i32(flags).i32(parent).i32(0).i32(0).text("").i32(0).toBytes();
    }

    // Reads or writes a value of the dragon.
    private static byte[] dragonState(Map<String, Object> state, String key, Wire.Reader in) {
        if (in.i32() != 0) {
            in.i32();
            state.put(key, in.text());
            return new byte[0];
        }
        Object value = state.get(key);
        Wire.Writer w = new Wire.Writer();
        return (value instanceof Long l ? w.i32(1).i64(l) : value == null ? w.i32(0) : w.i32(3).text((String) value))
                .toBytes();
    }

    private void creepersAndEndermen() throws Exception {
        on(CreeperPowerEvent.class, e -> seen.add("power " + e.getCause() + " " + e.getLightning().getType()));
        on(CreeperIgniteEvent.class, e -> {
            seen.add("ignite " + e.isIgnited());
            e.setIgnited(false);
        });
        on(EntityIgniteEvent.class, e -> {
            if (!(e instanceof CreeperIgniteEvent)) {
                e.setFuseTime(e.getFuseTime() + 1);
            }
        });
        on(EndermanEscapeEvent.class, e -> seen.add("escape " + e.getReason()));
        on(EndermanAttackPlayerEvent.class, e -> {
            seen.add("stare " + e.getPlayer().getName() + " " + e.isCancelled());
            e.setCancelled(false);
        });
        assertEquals(0, fire(234, also(mob(47, "creeper"), 90, "lightning_bolt"))[0]);
        assertEquals(0, rest(fire(235, mob(47, "creeper"))).i32());
        assertEquals(0, fire(236, mob(48, "enderman").text("STARE"))[0]);
        assertEquals(0, fire(237, mob(48, "enderman").i32(STEVE).i32(0))[0]);
        Wire.Reader cart = rest(fire(250, mob(64, "tnt_minecart").i32(80)));
        assertEquals(81, cart.i32());
        expect("power LIGHTNING LIGHTNING_BOLT", "ignite true", "escape STARE", "stare Steve true");
    }

    private void animalsAndVillagers() throws Exception {
        refused(EntityEnterBlockEvent.class);
        refused(EntitySpellCastEvent.class);
        refused(SheepRegrowWoolEvent.class);
        on(EntityEnterLoveModeEvent.class, e -> {
            seen.add("love " + e.getHumanEntity().getName() + " " + e.getTicksInLove());
            e.setTicksInLove(5);
        });
        on(VillagerCareerChangeEvent.class, e -> {
            seen.add(e.getReason() + " " + e.getProfession().getKey().getKey());
            e.setProfession(Villager.Profession.FARMER);
        });
        assertEquals(1, fire(238, mob(49, "bee").i32(1).i32(2).i32(3))[0]);
        assertEquals(5, rest(fire(239, mob(50, "cow").i32(STEVE).i32(600))).i32());
        assertEquals(1, fire(240, mob(51, "evoker").i32(1))[0]);
        assertEquals(1, fire(245, mob(52, "sheep"))[0]);
        assertEquals("farmer", rest(fire(246, mob(53, "villager").text("cleric").i32(1))).text());
        expect("EntityEnterBlock", "love Steve 600", "EntitySpellCast", "SheepRegrowWool", "EMPLOYED cleric");
    }

    private void thrownThings() throws Exception {
        on(ExpBottleEvent.class, e -> {
            seen.add("bottle " + e.getExperience() + " " + e.getHitBlockFace() + " " + spot(e.getHitBlock()));
            e.setExperience(40);
            e.setShowEffect(false);
        });
        refused(FireworkExplodeEvent.class);
        on(PlayerEggThrowEvent.class, e -> {
            seen.add("egg of " + e.getPlayer().getName() + " " + e.isHatching() + " " + e.getNumHatches());
            e.setHatching(true);
            e.setNumHatches((byte) 2);
            e.setHatchingType(EntityType.PIG);
        });
        on(ThrownEggHatchEvent.class, e -> seen.add("hatch " + e.getHatchingType() + " " + e.getNumHatches()));
        refused(ProjectileCollideEvent.class);
        on(ProjectileHitEvent.class, e -> seen.add("hit " + e.isCancelled()));
        Wire.Writer floor = mob(54, "experience_bottle").i32(-1).i32(1).i32(1).i32(2).i32(3).i32(1).i32(7);
        Wire.Reader bottle = rest(fire(241, floor));
        assertEquals(40, bottle.i32());
        assertEquals(0, bottle.i32());
        assertEquals(1, fire(242, mob(55, "firework_rocket"))[0]);
        Wire.Reader egg = rest(fire(247, mob(56, "egg").i32(STEVE).i32(0).i32(0).text("minecraft:chicken")));
        assertEquals(1, egg.i32());
        assertEquals(2, egg.i32());
        assertEquals("minecraft:pig", egg.text());
        assertEquals(1, fire(118, mob(57, "snowball").i32(STEVE).i32(0).i32(-1))[0]);
        expect("bottle 7 UP 1 2 3", "FireworkExplode", "egg of Steve false 0", "hatch PIG 2", "ProjectileCollide",
                "hit true");
    }

    private void spawnTries() throws Exception {
        on(PreCreatureSpawnEvent.class, e -> {
            seen.add(e.getType() + " " + e.getReason() + " " + spot(e.getSpawnLocation().getBlock()));
            e.setCancelled(true);
            e.setShouldAbortSpawn(e instanceof PhantomPreSpawnEvent);
        });
        on(PlayerNaturallySpawnCreaturesEvent.class, e -> {
            seen.add(e.getPlayer().getName() + " " + e.getSpawnRadius());
            e.setSpawnRadius((byte) 3);
        });
        Wire.Writer cow = new Wire.Writer().i32(0).text("minecraft:cow").i32(1).i32(2).i32(3).text("NATURAL").i32(-1);
        assertEquals(1, fire(251, cow)[0]);
        Wire.Writer phantom = new Wire.Writer().i32(0).text("minecraft:phantom").i32(1).i32(2).i32(3);
        assertEquals(3, fire(251, phantom.text("NATURAL").i32(STEVE))[0]);
        assertEquals(3, rest(fire(252, new Wire.Writer().i32(0).i32(STEVE).i32(8))).i32());
        expect("COW NATURAL 1 2 3", "PHANTOM NATURAL 1 2 3", "Steve 8");
    }

    private void lightningOrbsAndTraps() throws Exception {
        on(PigZapEvent.class, e -> seen.add("pig zap"));
        on(EntityZapEvent.class, e -> seen.add("zap " + e.getEntityType()));
        on(PigZombieAngerEvent.class, e -> {
            seen.add("anger " + e.getTarget().getName() + " " + e.getNewAnger());
            e.setNewAnger(9);
        });
        refused(ExperienceOrbMergeEvent.class);
        on(SkeletonHorseTrapEvent.class, e -> seen.add("trap " + e.getEligibleHumans().size()));
        assertEquals(9, rest(fire(244, mob(58, "zombified_piglin").i32(STEVE).i32(500))).i32());
        assertEquals(1, fire(248, also(mob(59, "experience_orb"), 60, "experience_orb"))[0]);
        assertEquals(0, fire(249, mob(61, "skeleton_horse").i32(2).i32(STEVE).i32(-1))[0]);
        assertEquals(0, fire(243, also(also(mob(62, "pig"), 91, "lightning_bolt"), 63, "zombified_piglin"))[0]);
        expect("anger Steve 500", "ExperienceOrbMerge", "trap 1", "pig zap", "zap PIG");
    }
}
