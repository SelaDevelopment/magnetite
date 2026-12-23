package dev.magnetite.bridge.entity;

import dev.magnetite.bridge.Abi;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.world.StructureTemplates;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import org.bukkit.Location;
import org.bukkit.World;
import org.bukkit.entity.Entity;
import org.bukkit.entity.EntityType;
import org.bukkit.event.entity.CreatureSpawnEvent.SpawnReason;
import org.jspecify.annotations.Nullable;

/** Entities that plugins make before they add them to a world. */
public final class Unspawned {

    private static final int KEPT = 31;
    private static final int JOIN = 0;
    private static final int FORGET = 1;
    private static final int WAITS = 2;
    private static final int RELEASE = 3;

    // Whether the entity came from saved data.
    private static final Map<Integer, Boolean> IDS = new ConcurrentHashMap<>();
    // Riders live as long as what they ride.
    private static final Map<Integer, List<Entity>> RIDERS = new ConcurrentHashMap<>();

    private Unspawned() {
    }

    /** Makes an entity that no world has yet. */
    public static @Nullable Entity make(Location at, EntityType type) {
        return made(MagnetiteMob.make(at, type.getKey().toString(), null), false);
    }

    /** Makes an entity that no world has yet from saved data with its id. */
    public static @Nullable Entity make(World world, Map<String, Object> saved) {
        if (!(saved.get("id") instanceof String type)) {
            return null;
        }
        double[] pos = numbers(saved.get("Pos"), 3);
        double[] turn = numbers(saved.get("Rotation"), 2);
        Location at = new Location(world, pos[0], pos[1], pos[2], (float) turn[0], (float) turn[1]);
        Map<String, Object> data = new LinkedHashMap<>(saved);
        data.remove("id");
        Object riders = data.remove("Passengers");
        Entity entity = made(MagnetiteMob.make(at, type, Nbt.encode(data)), true);
        if (entity != null && riders instanceof List<?> list) {
            for (Object rider : list) {
                if (rider instanceof Map<?, ?> m) {
                    seat(entity, m, saved);
                }
            }
        }
        return entity;
    }

    // Makes a saved rider and puts it on its vehicle.
    private static void seat(Entity vehicle, Map<?, ?> saved, Map<String, Object> below) {
        Map<String, Object> data = new LinkedHashMap<>();
        saved.forEach((k, v) -> data.put(k.toString(), v));
        if (!data.containsKey("Pos") && below.get("Pos") instanceof List<?> pos) {
            data.put("Pos", pos);
        }
        Entity rider = make(vehicle.getWorld(), data);
        if (rider != null) {
            vehicle.addPassenger(rider);
        }
    }

    private static @Nullable Entity made(@Nullable Entity entity, boolean saved) {
        if (entity != null) {
            IDS.put(entity.getEntityId(), saved);
        }
        return entity;
    }

    private static double[] numbers(@Nullable Object list, int n) {
        double[] out = new double[n];
        if (list instanceof List<?> l) {
            for (int i = 0; i < n && i < l.size(); i++) {
                out[i] = l.get(i) instanceof Number v ? v.doubleValue() : 0;
            }
        }
        return out;
    }

    /** Tells whether no world has an entity yet. */
    public static boolean waits(Entity entity) {
        return waits(entity.getEntityId());
    }

    /** Tells whether an entity never had a reason to spawn. */
    static boolean blank(int id) {
        return Boolean.FALSE.equals(IDS.get(id)) && waits(id);
    }

    private static boolean waits(int id) {
        if (!IDS.containsKey(id)) {
            return false;
        }
        if (call(WAITS, id, new Wire.Writer())) {
            return true;
        }
        // It joined with what it rides or a plugin removed it.
        forgotten(id);
        return false;
    }

    /** Adds an entity and its riders to its world. */
    public static void join(Entity entity, SpawnReason reason) {
        join(entity.getEntityId(), entity.getWorld(), reason, new Wire.Writer().i32(0));
    }

    /** Adds an entity and its riders at a place. */
    static void join(Entity entity, Location at, SpawnReason reason) {
        Wire.Writer place = new Wire.Writer().i32(1);
        for (double v : new double[] {at.getX(), at.getY(), at.getZ(), at.getYaw(), at.getPitch()}) {
            place.i64(Double.doubleToLongBits(v));
        }
        join(entity.getEntityId(), at.getWorld(), reason, place);
    }

    private static void join(int id, World world, SpawnReason reason, Wire.Writer place) {
        Wire.Writer how = new Wire.Writer().i32(MagnetiteMob.dimOf(world)).text(reason.name()).raw(place.toBytes());
        // It keeps waiting when the world has its uuid already.
        if (call(JOIN, id, how)) {
            forgotten(id);
        }
    }

    /** Keeps a rider while what it rides waits. */
    static void rides(int vehicle, Entity rider) {
        if (IDS.containsKey(vehicle)) {
            RIDERS.computeIfAbsent(vehicle, k -> new ArrayList<>()).add(rider);
        }
    }

    /** Throws an entity away that nobody can add any more. */
    static void dropped(int id) {
        if (forgotten(id)) {
            call(FORGET, id, new Wire.Writer());
        }
    }

    /** Tells Rust of entities no plugin has any more. */
    static void released(List<Integer> ids) {
        Wire.Writer rest = new Wire.Writer();
        ids.forEach(rest::i32);
        call(RELEASE, ids.size(), rest);
    }

    /** Throws an entity away before anyone adds it. */
    public static void drop(Entity entity) {
        dropped(entity.getEntityId());
    }

    /** Returns the saved data of an entity with its id. */
    public static @Nullable Map<String, Object> save(Entity entity) {
        HostCall.Result r = HostCall.call(HostCall.MOB_DATA, 0,
                new Wire.Writer().i32(entity.getEntityId()).i32(1).toBytes());
        if (!r.ok()) {
            return null;
        }
        Wire.Reader in = r.reader();
        Map<String, Object> out = Nbt.compound();
        out.put("id", in.text());
        out.putAll(Nbt.decodeCompound(in.bytes()));
        return out;
    }

    private static boolean forgotten(int id) {
        RIDERS.remove(id);
        return IDS.remove(id) != null;
    }

    private static boolean call(int what, int id, Wire.Writer rest) {
        Wire.Writer w = new Wire.Writer().i32(KEPT).i32(what).i32(id).raw(rest.toBytes());
        HostCall.Result r = HostCall.call(HostCall.SERVER, 0, w.toBytes());
        return r.ok() && r.reader().i32() == 1;
    }

    /** Makes a host call about the entity its input starts with. Other threads wait for the answer about a new one. */
    static HostCall.Result ask(int op, byte[] input) {
        return ask(op, input, HostCall.call(op, 0, input));
    }

    /** Makes a host call that only reads about the entity its input starts with. */
    static HostCall.Result read(int op, byte[] input) {
        return ask(op, input, HostCall.ask(op, 0, input));
    }

    private static HostCall.Result ask(int op, byte[] input, HostCall.Result r) {
        if (r.code() != Abi.NOT_NOW || IDS.isEmpty()
                || !IDS.containsKey(ByteBuffer.wrap(input).order(ByteOrder.LITTLE_ENDIAN).getInt())) {
            return r;
        }
        return StructureTemplates.onServerThread(op, 0, input);
    }
}
