package dev.magnetite.bridge.vanilla;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.map.MagnetiteMapView;
import dev.magnetite.bridge.map.MapPatch;
import java.lang.reflect.Constructor;
import java.lang.reflect.Field;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.saveddata.maps.MapItemSavedData;
import org.bukkit.Bukkit;
import org.bukkit.craftbukkit.entity.CraftPlayer;
import org.jspecify.annotations.Nullable;

/** Minecraft map data of the maps plugins opened. */
public final class SharedMaps {

    private static final int MAP_LINK = 14;
    private static final int MAP_SYNC = 15;
    private static final int MAP_PUT = 32;
    private static final int MAP_LAST = 33;
    private static final int UNSENT = 1;
    private static final int SAVE = 2;
    private static final int IDLE = 20;
    private static final int PIXELS = MapPatch.SIZE * MapPatch.SIZE;

    private static final Map<Integer, Shared> OPEN = new ConcurrentHashMap<>();

    private SharedMaps() {
    }

    /** Returns the data of a saved map. */
    public static @Nullable MapItemSavedData get(int id) {
        Shared known = OPEN.get(id);
        if (known == null) {
            synchronized (SharedMaps.class) {
                known = OPEN.get(id);
                if (known == null) {
                    known = open(id);
                    if (known == null) {
                        return null;
                    }
                    sync(List.of(known));
                    OPEN.put(id, known);
                }
            }
        }
        return known.data;
    }

    /** Stores the data of a plugin as the map of an id. */
    static void put(int id, MapItemSavedData data) {
        HostCall.Result r = HostCall.call(HostCall.SERVER, 0, new Wire.Writer().i32(MAP_PUT).i32(id)
                .text(data.dimension.identifier().toString()).i32(data.centerX).i32(data.centerZ).i32(data.scale)
                .i32(Fields.flag(data, "trackingPosition") ? 1 : 0).i32(Fields.flag(data, "unlimitedTracking") ? 1 : 0).i32(data.locked ? 1 : 0)
                .toBytes());
        if (!r.ok() || r.reader().i32() == 0) {
            throw new IllegalArgumentException("Map " + id + " cannot be stored");
        }
        Shared made = new Shared(id, data);
        data.setDirty();
        synchronized (SharedMaps.class) {
            sync(List.of(made));
            OPEN.put(id, made);
        }
        MagnetiteMapView.replaced(id);
    }

    /** Raises the number of the newest map and returns it. */
    static int last(int atLeast) {
        HostCall.Result r = HostCall.call(HostCall.SERVER, 0,
                new Wire.Writer().i32(MAP_LAST).i32(atLeast).toBytes());
        return r.ok() ? r.reader().i32() : atLeast;
    }

    private static @Nullable Shared open(int id) {
        HostCall.Result r = HostCall.call(HostCall.SERVER, 0, new Wire.Writer().i32(MAP_LINK).i32(id).toBytes());
        if (!r.ok()) {
            return null;
        }
        Wire.Reader in = r.reader();
        if (in.i32() == 0) {
            return null;
        }
        ResourceKey<Level> world = ResourceKey.create(Registries.DIMENSION, Identifier.parse(in.text()));
        int x = in.i32();
        int z = in.i32();
        byte scale = (byte) in.i32();
        boolean tracking = in.i32() != 0;
        boolean unlimited = in.i32() != 0;
        boolean locked = in.i32() != 0;
        return new Shared(id, Fields.create(x, z, scale, tracking, unlimited, locked, world));
    }

    /** Exchanges drawings and viewers with Rust. Server thread. */
    public static void tick(long tick) {
        if (OPEN.isEmpty()) {
            return;
        }
        // Maps that nobody holds take turns.
        List<Shared> due = OPEN.values().stream()
                .filter(map -> map.busy() || Math.floorMod(tick - map.id, IDLE) == 0).toList();
        if (!due.isEmpty()) {
            sync(due);
        }
    }

    private static void sync(List<Shared> maps) {
        Wire.Writer out = new Wire.Writer().i32(MAP_SYNC).i32(maps.size());
        for (Shared map : maps) {
            map.write(out);
        }
        HostCall.Result r = HostCall.call(HostCall.SERVER, 0, out.toBytes());
        if (!r.ok()) {
            return;
        }
        Wire.Reader in = r.reader();
        for (Shared map : maps) {
            if (in.i32() != 0) {
                map.read(in);
            }
        }
    }

    /** One open map. */
    private static final class Shared {

        private final int id;
        private final MapItemSavedData data;
        // The colors Rust has.
        private final byte[] known = new byte[PIXELS];
        private Set<Integer> viewers = Set.of();
        // Some viewers have no player object yet.
        private boolean waiting;

        Shared(int id, MapItemSavedData data) {
            this.id = id;
            this.data = data;
        }

        boolean busy() {
            return waiting || !viewers.isEmpty() || data.isDirty();
        }

        void write(Wire.Writer out) {
            int flags = 0;
            if (data.isDirty()) {
                data.setDirty(false);
                flags |= SAVE;
            }
            byte[] now = data.colors;
            MapPatch patch = now.length == PIXELS ? MapPatch.between(known, now) : null;
            if (patch == null) {
                out.i32(id).i32(flags).i32(0);
                return;
            }
            patch.draw(known);
            // Minecraft's own setters mark the viewers.
            if (Fields.takeMarks(data) || waiting) {
                flags |= UNSENT;
            }
            out.i32(id).i32(flags).i32(patch.width()).i32(patch.x()).i32(patch.y()).bytes(patch.colors());
        }

        void read(Wire.Reader in) {
            Fields.update(data, (byte) in.i32(), in.i32() != 0);
            if (in.i32() != 0) {
                byte[] colors = in.bytes();
                System.arraycopy(colors, 0, known, 0, PIXELS);
                if (data.colors.length == PIXELS) {
                    System.arraycopy(colors, 0, data.colors, 0, PIXELS);
                } else {
                    data.colors = colors;
                }
            }
            if (in.i32() != 0) {
                Set<Integer> ids = new HashSet<>();
                for (int n = in.i32(); n > 0; n--) {
                    ids.add(in.i32());
                }
                viewers = ids;
                waiting = true;
            }
            if (waiting) {
                showViewers();
            }
        }

        private void showViewers() {
            Map<Player, MapItemSavedData.HoldingPlayer> byPlayer = Fields.byPlayer(data);
            Fields.viewers(data).removeIf(viewer -> {
                boolean gone = !viewers.contains(viewer.player.getId());
                if (gone) {
                    byPlayer.remove(viewer.player);
                }
                return gone;
            });
            int found = 0;
            for (var player : Bukkit.getOnlinePlayers()) {
                if (viewers.contains(player.getEntityId())) {
                    data.getHoldingPlayer(((CraftPlayer) player).getHandle());
                    found++;
                }
            }
            waiting = found < viewers.size();
            // The server sends new viewers their first picture.
            Fields.takeMarks(data);
        }
    }

    /** The members of map data that Minecraft keeps to itself. */
    private static final class Fields {

        private static final Constructor<MapItemSavedData> CREATE;
        private static final Field SCALE = open(MapItemSavedData.class, "scale");
        private static final Field LOCKED = open(MapItemSavedData.class, "locked");
        private static final Field VIEWERS = open(MapItemSavedData.class, "carriedBy");
        private static final Field BY_PLAYER = open(MapItemSavedData.class, "carriedByPlayers");
        private static final Field MARKED = open(MapItemSavedData.HoldingPlayer.class, "dirtyData");

        static {
            try {
                CREATE = MapItemSavedData.class.getDeclaredConstructor(int.class, int.class, byte.class,
                        boolean.class, boolean.class, boolean.class, ResourceKey.class);
                CREATE.setAccessible(true);
            } catch (NoSuchMethodException e) {
                throw new ExceptionInInitializerError(e);
            }
        }

        private static Field open(Class<?> owner, String name) {
            try {
                Field field = owner.getDeclaredField(name);
                field.setAccessible(true);
                return field;
            } catch (NoSuchFieldException e) {
                throw new ExceptionInInitializerError(e);
            }
        }

        static MapItemSavedData create(int x, int z, byte scale, boolean tracking, boolean unlimited,
                boolean locked, ResourceKey<Level> world) {
            try {
                return CREATE.newInstance(x, z, scale, tracking, unlimited, locked, world);
            } catch (ReflectiveOperationException e) {
                throw new IllegalStateException("Cannot make map data", e);
            }
        }

        static void update(MapItemSavedData data, byte scale, boolean locked) {
            try {
                if (data.scale != scale) {
                    SCALE.setByte(data, scale);
                }
                if (data.locked != locked) {
                    LOCKED.setBoolean(data, locked);
                }
            } catch (IllegalAccessException e) {
                throw new IllegalStateException(e);
            }
        }

        @SuppressWarnings("unchecked")
        static List<MapItemSavedData.HoldingPlayer> viewers(MapItemSavedData data) {
            try {
                return (List<MapItemSavedData.HoldingPlayer>) VIEWERS.get(data);
            } catch (IllegalAccessException e) {
                throw new IllegalStateException(e);
            }
        }

        @SuppressWarnings("unchecked")
        static Map<Player, MapItemSavedData.HoldingPlayer> byPlayer(MapItemSavedData data) {
            try {
                return (Map<Player, MapItemSavedData.HoldingPlayer>) BY_PLAYER.get(data);
            } catch (IllegalAccessException e) {
                throw new IllegalStateException(e);
            }
        }

        static boolean flag(MapItemSavedData data, String name) {
            return (boolean) WorldLevel.get(MapItemSavedData.class, name, data);
        }

        /** Clears the marks for viewers that still need colors and tells whether there were any. */
        static boolean takeMarks(MapItemSavedData data) {
            boolean any = false;
            try {
                for (MapItemSavedData.HoldingPlayer viewer : viewers(data)) {
                    if (MARKED.getBoolean(viewer)) {
                        MARKED.setBoolean(viewer, false);
                        any = true;
                    }
                }
            } catch (IllegalAccessException e) {
                throw new IllegalStateException(e);
            }
            return any;
        }
    }
}
