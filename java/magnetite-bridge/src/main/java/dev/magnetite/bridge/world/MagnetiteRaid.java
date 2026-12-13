package dev.magnetite.bridge.world;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.entity.MagnetiteMob;
import dev.magnetite.bridge.persistence.MagnetitePersistentDataContainer;
import dev.magnetite.bridge.registry.Unimplemented;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.UUID;
import java.util.concurrent.ConcurrentHashMap;
import org.bukkit.Location;
import org.bukkit.Raid;
import org.bukkit.boss.BossBar;
import org.bukkit.entity.Raider;
import org.bukkit.persistence.PersistentDataContainer;
import org.jspecify.annotations.Nullable;

/** A raid of a world like the CraftBukkit raid, where every getter reads the live raid again. */
final class MagnetiteRaid implements Raid {

    private static final int LIST = 0;
    private static final int SET_OMEN = 1;
    private static final int SET_WAVES = 2;

    /** One raid record as Rust sends it. */
    record Rec(int id, int x, int y, int z, int flags, long ticks, int omen, int spawned, int waves, float health,
            int status, Set<UUID> heroes, int[] raiders) {

        static Rec read(Wire.Reader in) {
            int id = in.i32();
            int x = in.i32();
            int y = in.i32();
            int z = in.i32();
            int flags = in.i32();
            long ticks = in.i64();
            int omen = in.i32();
            int spawned = in.i32();
            int waves = in.i32();
            float health = Float.intBitsToFloat(in.i32());
            int status = in.i32();
            Set<UUID> heroes = new HashSet<>();
            int n = in.i32();
            for (int i = 0; i < n; i++) {
                heroes.add(new UUID(in.i64(), in.i64()));
            }
            int[] raiders = new int[in.i32()];
            for (int i = 0; i < raiders.length; i++) {
                raiders[i] = in.i32();
            }
            return new Rec(id, x, y, z, flags, ticks, omen, spawned, waves, health, status, heroes, raiders);
        }

        boolean active() {
            return (flags & 2) != 0;
        }
    }

    private final MagnetiteWorld world;
    private final int id;
    private Rec last;

    private MagnetiteRaid(MagnetiteWorld world, Rec rec) {
        this.world = world;
        this.id = rec.id();
        this.last = rec;
    }

    /** Lists the raid records of a world, empty when Rust cannot answer now. */
    static List<Rec> records(MagnetiteWorld world) {
        List<Rec> out = new ArrayList<>();
        HostCall.Result r = HostCall.call(HostCall.RAIDS, world.rustId(), new Wire.Writer().i32(LIST).toBytes());
        if (!r.ok()) {
            return out;
        }
        Wire.Reader in = r.reader();
        int n = in.i32();
        for (int i = 0; i < n; i++) {
            out.add(Rec.read(in));
        }
        return out;
    }

    /** Lists the raids of a world. */
    static List<Raid> all(MagnetiteWorld world) {
        List<Raid> out = new ArrayList<>();
        for (Rec rec : records(world)) {
            out.add(new MagnetiteRaid(world, rec));
        }
        return out;
    }

    /** Finds the closest active raid whose center is nearer than a radius, like vanilla. */
    static @Nullable Raid nearest(MagnetiteWorld world, Location at, int radius) {
        Rec best = null;
        double closest = (double) radius * radius;
        for (Rec rec : records(world)) {
            double dx = rec.x() - at.getBlockX();
            double dy = rec.y() - at.getBlockY();
            double dz = rec.z() - at.getBlockZ();
            double d = dx * dx + dy * dy + dz * dz;
            if (rec.active() && d < closest) {
                best = rec;
                closest = d;
            }
        }
        return best == null ? null : new MagnetiteRaid(world, best);
    }

    /** Finds a raid by id, or null. */
    static @Nullable Raid byId(MagnetiteWorld world, int id) {
        for (Rec rec : records(world)) {
            if (rec.id() == id) {
                return new MagnetiteRaid(world, rec);
            }
        }
        return null;
    }

    /** Wraps a raid record an event sent, live through its id afterwards. */
    static Raid fromRecord(MagnetiteWorld world, Wire.Reader in) {
        return new MagnetiteRaid(world, Rec.read(in));
    }

    // The live record, the last one read when the raid is gone or Rust cannot answer now.
    private Rec rec() {
        for (Rec rec : records(world)) {
            if (rec.id() == id) {
                last = rec;
                return rec;
            }
        }
        return last;
    }

    @Override
    public boolean isStarted() {
        return (rec().flags() & 1) != 0;
    }

    @Override
    public long getActiveTicks() {
        return rec().ticks();
    }

    @Override
    public int getBadOmenLevel() {
        return rec().omen();
    }

    @Override
    public void setBadOmenLevel(int badOmenLevel) {
        if (badOmenLevel < 0 || badOmenLevel > 5) {
            throw new IllegalArgumentException("Bad Omen level must be between 0 and 5");
        }
        HostCall.call(HostCall.RAIDS, world.rustId(),
                new Wire.Writer().i32(SET_OMEN).i32(id).i32(badOmenLevel).toBytes());
    }

    @Override
    public Location getLocation() {
        Rec r = rec();
        return new Location(world, r.x(), r.y(), r.z());
    }

    @Override
    public RaidStatus getStatus() {
        return switch (rec().status()) {
            case 1 -> RaidStatus.VICTORY;
            case 2 -> RaidStatus.LOSS;
            case 3 -> RaidStatus.STOPPED;
            default -> RaidStatus.ONGOING;
        };
    }

    @Override
    public int getSpawnedGroups() {
        return rec().spawned();
    }

    // Like CraftBukkit, a raid with an omen level above one has the extra wave.
    @Override
    public int getTotalGroups() {
        Rec r = rec();
        return r.waves() + (r.omen() > 1 ? 1 : 0);
    }

    @Override
    public int getTotalWaves() {
        return rec().waves();
    }

    @Override
    public void setTotalWaves(int totalWaves) {
        if (totalWaves <= 0) {
            throw new IllegalArgumentException("Total waves must be greater than 0");
        }
        if (totalWaves > 7) {
            throw new IllegalArgumentException("Total waves must be 7 or less");
        }
        if (totalWaves < getSpawnedGroups()) {
            throw new IllegalArgumentException("Total waves cannot be less than the spawned groups");
        }
        HostCall.call(HostCall.RAIDS, world.rustId(),
                new Wire.Writer().i32(SET_WAVES).i32(id).i32(totalWaves).toBytes());
    }

    @Override
    public float getTotalHealth() {
        return rec().health();
    }

    @Override
    public Set<UUID> getHeroes() {
        return Set.copyOf(rec().heroes());
    }

    @Override
    public List<Raider> getRaiders() {
        List<Raider> out = new ArrayList<>();
        for (int raider : rec().raiders()) {
            if (MagnetiteMob.byId(raider) instanceof Raider r) {
                out.add(r);
            }
        }
        return out;
    }

    @Override
    @SuppressWarnings({"deprecation", "removal"})
    public int getId() {
        return id;
    }

    // Raid data plugins keep, for as long as the server runs.
    private static final Map<Long, PersistentDataContainer> DATA =
            new ConcurrentHashMap<>();

    @Override
    public PersistentDataContainer getPersistentDataContainer() {
        return DATA.computeIfAbsent(((long) world.rustId() << 32) | (id & 0xFFFFFFFFL),
                k -> new MagnetitePersistentDataContainer());
    }

    @Override
    public BossBar getBossBar() {
        throw Unimplemented.of("Raid.getBossBar");
    }

    @Override
    public boolean equals(@Nullable Object o) {
        return o instanceof MagnetiteRaid r && r.world == world && r.id == id;
    }

    @Override
    public int hashCode() {
        return world.hashCode() * 31 + id;
    }

    @Override
    public String toString() {
        return "MagnetiteRaid{" + world.getName() + " " + id + "}";
    }
}
