package dev.magnetite.bridge.tile;

import com.google.common.base.Preconditions;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.entity.MagnetiteEntitySnapshot;
import dev.magnetite.bridge.entity.MagnetiteMob;
import dev.magnetite.bridge.nbt.Nbt;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import org.bukkit.Location;
import org.bukkit.entity.Bee;
import org.jspecify.annotations.Nullable;

/** The Beehive methods over its saved bees. */
final class HiveCode implements TileCode {

    private static final String BEES = "bees";
    private static final String FLOWER = "flower_pos";
    private static final String MAX = "Bukkit.MaxEntities";
    private static final int VANILLA_MAX = 3;
    private static final int STAY = 600;
    private static final int STAY_WITH_NECTAR = 2400;

    // What vanilla leaves out of a bee that goes into a hive.
    private static final List<String> FORGOTTEN = List.of("Air", "drop_chances", "equipment", "Brain",
            "CanPickUpLoot", "DeathTime", "fall_distance", "FallFlying", "Fire", "HurtTime", "LeftHanded", "Motion",
            "NoGravity", "OnGround", "PortalCooldown", "Pos", "Rotation", "sleeping_pos", "CannotEnterHiveTicks",
            "TicksSincePollination", "CropsGrownSincePollination", "hive_pos", "Passengers", "leash", "UUID");

    @Override
    public @Nullable Object call(TileAccess t, String name, Object[] a) {
        switch (name) {
            case "getFlower" -> {
                return t.data().get(FLOWER) instanceof int[] p && p.length == 3 ? t.location(p[0], p[1], p[2]) : null;
            }
            case "setFlower" -> {
                Location at = (Location) a[0];
                Preconditions.checkArgument(at == null || Objects.equals(t.world(), at.getWorld()),
                        "Flower must be in same world");
                t.put(FLOWER, at == null ? null : new int[] {at.getBlockX(), at.getBlockY(), at.getBlockZ()});
                return null;
            }
            case "isSedated" -> {
                return t.act(TileAction.HIVE_SEDATED, 0, 0) != 0;
            }
            case "isFull" -> {
                return t.list(BEES).size() >= most(t);
            }
            case "getEntityCount" -> {
                return t.list(BEES).size();
            }
            case "getMaxEntities" -> {
                return most(t);
            }
            case "setMaxEntities" -> {
                Preconditions.checkArgument((Integer) a[0] > 0, "Max bees must be more than 0");
                t.put(MAX, a[0]);
                return null;
            }
            case "releaseEntities" -> {
                return release(t);
            }
            case "addEntity" -> {
                Preconditions.checkArgument(a[0] != null, "Entity must not be null");
                store(t, (Bee) a[0]);
                return null;
            }
            case "clearEntities" -> {
                t.put(BEES, new ArrayList<>());
                return null;
            }
            default -> {
                return TileTypes.UNHANDLED;
            }
        }
    }

    private static int most(TileAccess t) {
        return t.number(MAX, VANILLA_MAX);
    }

    private static List<Bee> release(TileAccess t) {
        List<Bee> out = new ArrayList<>();
        Wire.Reader in = t.act(t.action(TileAction.HIVE_EMPTY, 0));
        int count = in == null ? 0 : in.i32();
        for (int i = 0; i < count; i++) {
            if (MagnetiteMob.byId(in.i32()) instanceof Bee bee) {
                out.add(bee);
            }
        }
        return out;
    }

    // Puts a bee into the hive of the state and takes it out of the world.
    private static void store(TileAccess t, Bee bee) {
        List<Object> bees = t.list(BEES);
        if (bees.size() >= most(t) || !(bee.createSnapshot() instanceof MagnetiteEntitySnapshot saved)) {
            return;
        }
        Map<String, Object> data = saved.toTag();
        data.keySet().removeAll(FORGOTTEN);
        Map<String, Object> entry = Nbt.compound();
        entry.put("entity_data", data);
        entry.put("ticks_in_hive", 0);
        entry.put("min_ticks_in_hive", bee.hasNectar() ? STAY_WITH_NECTAR : STAY);
        bees.add(entry);
        t.put(BEES, bees);
        bee.remove();
    }
}
