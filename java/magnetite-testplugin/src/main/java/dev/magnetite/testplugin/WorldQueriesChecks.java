package dev.magnetite.testplugin;

import io.papermc.paper.entity.EntitySerializationFlag;
import io.papermc.paper.entity.PlayerPostEffects;
import io.papermc.paper.math.Position;
import io.papermc.paper.raytracing.BlockCollisionMode;
import io.papermc.paper.raytracing.RayTraceTarget;
import io.papermc.paper.world.damagesource.CombatEntry;
import io.papermc.paper.world.damagesource.CombatTracker;
import io.papermc.paper.world.damagesource.FallLocationType;
import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.util.ArrayList;
import java.util.Collection;
import java.util.List;
import java.util.Random;
import java.util.concurrent.Callable;
import net.kyori.adventure.key.Key;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.TranslatableComponent;
import org.bukkit.Bukkit;
import org.bukkit.Chunk;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.World;
import org.bukkit.block.BlockState;
import org.bukkit.block.structure.Mirror;
import org.bukkit.block.structure.StructureRotation;
import org.bukkit.command.CommandSender;
import org.bukkit.damage.DamageSource;
import org.bukkit.damage.DamageType;
import org.bukkit.entity.Chicken;
import org.bukkit.entity.Entity;
import org.bukkit.entity.EntitySnapshot;
import org.bukkit.entity.Pig;
import org.bukkit.entity.Player;
import org.bukkit.entity.Zombie;
import org.bukkit.generator.structure.GeneratedStructure;
import org.bukkit.generator.structure.Structure;
import org.bukkit.persistence.PersistentDataType;
import org.bukkit.plugin.java.JavaPlugin;
import org.bukkit.structure.StructureManager;
import org.bukkit.util.BlockTransformer;
import org.bukkit.util.BlockVector;
import org.bukkit.util.RayTraceResult;
import org.bukkit.util.Vector;

/** The rest of the World, Chunk and Block API, structures, entity factory and post effects. */
@SuppressWarnings({"deprecation", "removal"})
final class WorldQueriesChecks {

    private WorldQueriesChecks() {
    }

    private static void check(List<String> out, String name, Callable<String> body) {
        try {
            out.add("wm " + body.call());
        } catch (Throwable t) {
            out.add("wm failed " + name + " " + t);
        }
    }

    /** Runs the checks. */
    static void run(JavaPlugin plugin, CommandSender sender) {
        if (!(sender instanceof Player p)) {
            sender.sendMessage("wm needs a player");
            return;
        }
        World w = p.getWorld();
        List<String> out = new ArrayList<>();
        check(out, "void", () -> {
            String before = "void " + w.isVoidDamageEnabled() + " " + w.getVoidDamageAmount() + " "
                    + w.getVoidDamageMinBuildHeightOffset();
            w.setVoidDamageEnabled(false);
            w.setVoidDamageAmount(2.5f);
            w.setVoidDamageMinBuildHeightOffset(-32.0);
            String after = w.isVoidDamageEnabled() + " " + w.getVoidDamageAmount() + " "
                    + w.getVoidDamageMinBuildHeightOffset();
            w.setVoidDamageEnabled(true);
            w.setVoidDamageAmount(4.0f);
            w.setVoidDamageMinBuildHeightOffset(-64.0);
            return before + " " + after;
        });
        check(out, "distance", () -> {
            w.setViewDistance(6);
            w.setSimulationDistance(5);
            w.setSendViewDistance(4);
            return "distance " + w.getViewDistance() + " " + w.getSimulationDistance() + " "
                    + w.getSendViewDistance();
        });
        check(out, "structures", () -> {
            Collection<GeneratedStructure> found = w.getStructures(5, 5);
            GeneratedStructure igloo = found.isEmpty() ? null : found.iterator().next();
            Chunk chunk = w.getChunkAt(5, 5);
            return "structures " + found.size() + " " + (igloo != null && igloo.getStructure() == Structure.IGLOO) + " "
                    + (igloo == null ? "none" : (int) igloo.getBoundingBox().getMinX() + " "
                            + (int) igloo.getBoundingBox().getMaxY())
                    + " " + w.hasStructureAt(Position.block(82, -58, 82), Structure.IGLOO) + " "
                    + w.hasStructureAt(Position.block(95, -58, 82), Structure.IGLOO) + " "
                    + chunk.getStructures(Structure.IGLOO).size() + " " + w.getStructures(5, 5, Structure.VILLAGE_PLAINS).size();
        });
        check(out, "create", () -> {
            Pig pig = w.createEntity(new Location(w, 60.5, -60, 70.5), Pig.class);
            boolean before = pig.isInWorld();
            pig.customName(Component.text("Made"));
            w.addEntity(pig);
            return "create " + before + " " + pig.getType() + " " + (pig.getEntityId() >= 0);
        });
        check(out, "dragon", () -> "dragon " + (w.getEnderDragonBattle() == null));
        check(out, "legacy", () -> "legacy " + w.getBlockAt(90, -60, 90).getData() + " "
                + w.getBlockAt(100, -60, 100).getData());
        check(out, "collision", () -> {
            Location from = new Location(w, 12.5, -59.7, 9.5);
            RayTraceResult collider = w.rayTrace(b -> b.start(from).direction(new Vector(0, 0, 1)).maxDistance(5)
                    .blockCollisionMode(BlockCollisionMode.COLLIDER).targets(RayTraceTarget.BLOCK));
            RayTraceResult outline = w.rayTrace(b -> b.start(from).direction(new Vector(0, 0, 1)).maxDistance(5)
                    .blockCollisionMode(BlockCollisionMode.OUTLINE).targets(RayTraceTarget.BLOCK));
            return "collision " + (collider == null || collider.getHitBlock() == null ? "none"
                    : collider.getHitBlock().getType()) + " "
                    + (outline == null || outline.getHitBlock() == null ? "none" : outline.getHitBlock().getType());
        });
        structures(plugin, w, out);
        check(out, "factory", () -> {
            EntitySnapshot snap = Bukkit.getEntityFactory()
                    .createEntitySnapshot("{id:\"minecraft:cow\",CustomName:\"Bess\",NoAI:1b}");
            Entity cow = snap.createEntity(new Location(w, 64.5, -60, 70.5));
            boolean bad = false;
            try {
                Bukkit.getEntityFactory().createEntitySnapshot("{id:\"minecraft:nothing\"}");
            } catch (IllegalArgumentException e) {
                bad = true;
            }
            return "factory " + snap.getEntityType() + " " + cow.getType() + " " + bad;
        });
        Zombie zombie = w.spawn(new Location(w, 66.5, -60, 70.5), Zombie.class, z -> z.setAI(false));
        Chicken chicken = w.spawn(new Location(w, 66.5, -60, 70.5), Chicken.class);
        zombie.addPassenger(chicken);
        check(out, "queued", () -> "queued " + (Bukkit.getUnsafe().serializeEntity(zombie).length > 0));
        check(out, "combat", () -> {
            CombatTracker t = p.getCombatTracker();
            String start = t.isTakingDamage() + " " + t.getCombatEntries().size();
            DamageSource fall = DamageSource.builder(DamageType.FALL).build();
            // Like vanilla, only a fall of more than five blocks is significant.
            t.addCombatEntry(CombatEntry.combatEntry(fall, 3.0f, FallLocationType.LADDER, 5.0f));
            boolean shortFall = t.computeMostSignificantFall() == null;
            t.addCombatEntry(CombatEntry.combatEntry(fall, 3.0f, FallLocationType.LADDER, 10.0f));
            CombatEntry first = t.getCombatEntries().get(0);
            CombatEntry significant = t.computeMostSignificantFall();
            Component death = t.getDeathMessage();
            String key = death instanceof TranslatableComponent tc ? tc.key() : "plain";
            String mid = shortFall + " " + t.isTakingDamage() + " " + t.getCombatEntries().size() + " " + first.getDamage() + " "
                    + (first.getFallLocationType() == FallLocationType.LADDER) + " " + (significant != null) + " " + key;
            t.setCombatEntries(List.of(CombatEntry.combatEntry(p, fall, 1.0f),
                    CombatEntry.combatEntry(fall, 2.0f, null, 0.0f)));
            int set = t.getCombatEntries().size();
            t.resetCombatState();
            return "combat " + start + " " + mid + " " + set + " " + t.isTakingDamage() + " "
                    + t.getCombatEntries().size();
        });
        check(out, "post", () -> {
            PlayerPostEffects fx = p.postEffects();
            boolean empty = fx.values().isEmpty();
            boolean added = fx.add(Key.key("minecraft:creeper"));
            boolean again = fx.add(Key.key("minecraft:creeper"));
            String now = fx.values().stream().map(Key::asString).toList().toString();
            boolean set = fx.set(List.of(Key.key("minecraft:invert"), Key.key("minecraft:spider")));
            boolean removed = fx.remove(Key.key("minecraft:invert"));
            fx.update();
            return "post " + empty + " " + added + " " + again + " " + now + " " + set + " " + removed + " "
                    + fx.values().size();
        });
        // Riding lands with the next commit, so the bytes checks wait for it.
        Bukkit.getScheduler().runTaskLater(plugin, () -> {
            check(out, "bytes", () -> bytes(w, p, zombie, chicken));
            for (String line : out) {
                sender.sendMessage(line);
            }
            sender.sendMessage("wm done");
        }, 3L);
    }

    private static String bytes(World w, Player p, Zombie zombie, Chicken chicken) {
        int riders = zombie.getPassengers().size();
        byte[] alone = Bukkit.getUnsafe().serializeEntity(zombie);
        byte[] both = Bukkit.getUnsafe().serializeEntity(zombie, EntitySerializationFlag.PASSENGERS);
        boolean gzip = (alone[0] & 0xff) == 0x1f && (alone[1] & 0xff) == 0x8b;
        Entity copy = Bukkit.getUnsafe().deserializeEntity(alone, w);
        boolean fresh = !copy.getUniqueId().equals(zombie.getUniqueId()) && !copy.isInWorld();
        boolean spawned = copy.spawnAt(new Location(w, 68.5, -60, 70.5));
        Entity rider = Bukkit.getUnsafe().deserializeEntity(both, w, true, true);
        boolean same = rider.getUniqueId().equals(zombie.getUniqueId());
        zombie.remove();
        chicken.remove();
        boolean riderSpawned = rider.spawnAt(new Location(w, 70.5, -60, 70.5));
        boolean refused = false;
        try {
            Bukkit.getUnsafe().serializeEntity(p);
        } catch (IllegalArgumentException e) {
            refused = true;
        }
        byte[] player = Bukkit.getUnsafe().serializeEntity(p, EntitySerializationFlag.PLAYER);
        return "bytes " + gzip + " " + copy.getType() + " " + fresh + " " + spawned + " " + same + " "
                + riderSpawned + " " + refused + " " + (player.length > 0) + " " + (both.length > alone.length) + " "
                + riders;
    }

    // The structure manager over the blocks the caller placed.
    private static void structures(JavaPlugin plugin, World w, List<String> out) {
        StructureManager sm = Bukkit.getStructureManager();
        NamespacedKey key = new NamespacedKey(plugin, "hut");
        NamespacedKey mark = new NamespacedKey(plugin, "mark");
        org.bukkit.structure.Structure[] made = new org.bukkit.structure.Structure[1];
        check(out, "structure create", () -> {
            org.bukkit.structure.Structure s = sm.createStructure();
            String empty = s.getSize().getBlockX() + " " + s.getPaletteCount();
            s.fill(new Location(w, 100, -60, 100), new BlockVector(3, 2, 3), true);
            s.getPersistentDataContainer().set(mark, PersistentDataType.STRING, "hello");
            made[0] = s;
            long chests = s.getPalettes().get(0).getBlocks().stream()
                    .filter(b -> b.getType() == Material.CHEST && b.getX() == 1 && b.getY() == 0 && b.getZ() == 0).count();
            return "structure create " + empty + " " + s.getSize().getBlockX() + " " + s.getSize().getBlockY() + " "
                    + s.getPaletteCount() + " " + s.getPalettes().get(0).getBlockCount() + " " + s.getEntityCount() + " "
                    + chests + " " + s.getEntities().get(0).getType();
        });
        check(out, "structure register", () -> {
            org.bukkit.structure.Structure s = made[0];
            org.bukkit.structure.Structure previous = sm.registerStructure(key, s);
            return "structure register " + (previous == null) + " " + (sm.getStructure(key) == s) + " "
                    + sm.getStructures().containsKey(key);
        });
        check(out, "structure files", () -> {
            org.bukkit.structure.Structure s = made[0];
            sm.saveStructure(key);
            File file = sm.getStructureFile(key);
            boolean saved = file.isFile();
            org.bukkit.structure.Structure back = sm.loadStructure(file);
            String mark2 = back.getPersistentDataContainer().get(mark, PersistentDataType.STRING);
            ByteArrayOutputStream bytes = new ByteArrayOutputStream();
            sm.saveStructure(bytes, s);
            org.bukkit.structure.Structure streamed = sm.loadStructure(new ByteArrayInputStream(bytes.toByteArray()));
            org.bukkit.structure.Structure copy = sm.copy(s);
            return "structure files " + saved + " " + back.getSize().getBlockZ() + " " + mark2 + " "
                    + streamed.getPalettes().get(0).getBlockCount() + " " + (copy != s) + " "
                    + copy.getEntityCount();
        });
        check(out, "structure place", () -> {
            org.bukkit.structure.Structure s = made[0];
            s.place(new Location(w, 120, -60, 120), true, StructureRotation.NONE, Mirror.NONE, 0, 1.0f, new Random(1));
            s.place(new Location(w, 130, -60, 130), true, StructureRotation.NONE, Mirror.NONE, 0, 0.0f, new Random(1));
            s.place(new Location(w, 140, -60, 140), false, StructureRotation.CLOCKWISE_90, Mirror.NONE, -1, 1.0f,
                    new Random(2));
            List<BlockTransformer> gold = List.of((region, x, y, z, current, state) -> {
                if (current.getType() == Material.STONE) {
                    BlockState g = state.getWorld();
                    g.setType(Material.GOLD_BLOCK);
                    return g;
                }
                return current;
            });
            s.place(new Location(w, 150, -60, 150), false, StructureRotation.NONE, Mirror.NONE, 0, 1.0f, new Random(3),
                    gold, List.of());
            return "structure place " + w.getBlockAt(121, -60, 120).getType() + " " + w.getBlockAt(131, -60, 130).getType()
                    + " " + w.getBlockAt(140, -60, 141).getType() + " " + w.getBlockAt(150, -60, 150).getType() + " "
                    + w.getBlockAt(151, -60, 150).getType();
        });
        check(out, "structure unregister", () -> {
            org.bukkit.structure.Structure s = made[0];
            org.bukkit.structure.Structure gone = sm.unregisterStructure(key);
            boolean missing = sm.getStructure(key) == null;
            File file = sm.getStructureFile(key);
            sm.deleteStructure(key);
            org.bukkit.structure.Structure vanilla = sm.loadStructure(NamespacedKey.minecraft("igloo/top"), false);
            return "structure unregister " + (gone == s) + " " + missing + " " + !file.exists() + " "
                    + (vanilla != null && vanilla.getPaletteCount() > 0) + " "
                    + (sm.getStructure(NamespacedKey.minecraft("igloo/top")) == null);
        });
    }
}
