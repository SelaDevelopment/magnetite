package dev.magnetite.bridge.world;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.persistence.MagnetitePersistentDataContainer;
import java.util.ArrayList;
import java.util.Collection;
import java.util.List;
import java.util.Map;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.generator.structure.GeneratedStructure;
import org.bukkit.generator.structure.Structure;
import org.bukkit.generator.structure.StructurePiece;
import org.bukkit.persistence.PersistentDataContainer;
import org.bukkit.util.BoundingBox;
import org.jspecify.annotations.Nullable;

/** World settings and queries over HostCall.WORLD_QUERIES, covering void damage, distances, structures and shapes. */
public final class WorldQueries {

    private static final int VOID = 0;
    private static final int SET_VOID = 1;
    private static final int DISTANCES = 2;
    private static final int SET_DISTANCE = 3;
    private static final int STRUCTURES = 4;
    private static final int STRUCTURE_AT = 5;
    private static final int LEGACY = 6;
    private static final int SHAPE = 7;

    /** Void field, the void hurts. */
    static final int VOID_ENABLED = 0;
    /** Void field, the damage per tick. */
    static final int VOID_AMOUNT = 1;
    /** Void field, the offset from the bottom of the world. */
    static final int VOID_OFFSET = 2;

    /** Distance field, the view distance. */
    static final int VIEW = 0;
    /** Distance field, the simulation distance. */
    static final int SIMULATION = 1;
    /** Distance field, the send distance. */
    static final int SEND = 2;

    /** Shape mode of the collision boxes. */
    public static final int COLLIDER = 0;
    /** Shape mode of the outline boxes. */
    public static final int OUTLINE = 1;
    /** Shape mode of the visual boxes. */
    public static final int VISUAL = 2;

    private WorldQueries() {
    }

    /** The void settings of a world. */
    record Void(boolean enabled, float amount, double offset) {
    }

    /** Reads the void settings of a world. */
    static Void voidOf(MagnetiteWorld world) {
        HostCall.Result r = HostCall.call(HostCall.WORLD_QUERIES, world.rustId(), new Wire.Writer().i32(VOID).toBytes());
        if (!r.ok()) {
            return new Void(true, 4.0f, -64.0);
        }
        Wire.Reader in = r.reader();
        return new Void(in.i32() != 0, Float.intBitsToFloat(in.i32()), Double.longBitsToDouble(in.i64()));
    }

    /** Changes one void setting. */
    static void setVoid(MagnetiteWorld world, int field, long value) {
        HostCall.call(HostCall.WORLD_QUERIES, world.rustId(),
                new Wire.Writer().i32(SET_VOID).i32(field).i64(value).toBytes());
    }

    static int @Nullable [] distances(MagnetiteWorld world) {
        HostCall.Result r = HostCall.call(HostCall.WORLD_QUERIES, world.rustId(),
                new Wire.Writer().i32(DISTANCES).toBytes());
        if (!r.ok()) {
            return null;
        }
        Wire.Reader in = r.reader();
        return new int[] {in.i32(), in.i32(), in.i32()};
    }

    /** Sets one distance of a world, the players there get it at once. */
    static void setDistance(MagnetiteWorld world, int field, int value) {
        HostCall.call(HostCall.WORLD_QUERIES, world.rustId(),
                new Wire.Writer().i32(SET_DISTANCE).i32(field).i32(value).toBytes());
    }

    /** The generated structures that reach a chunk. */
    @SuppressWarnings("deprecation")
    static Collection<GeneratedStructure> structures(MagnetiteWorld world, int chunkX, int chunkZ,
            @Nullable Structure structure) {
        String name = "";
        if (structure != null) {
            NamespacedKey key = Registry.STRUCTURE.getKey(structure);
            if (key == null) {
                return List.of();
            }
            name = key.toString();
        }
        HostCall.Result r = world.call(HostCall.WORLD_QUERIES,
                new Wire.Writer().i32(STRUCTURES).i32(chunkX).i32(chunkZ).text(name).toBytes(),
                new int[] {chunkX << 4, 0, chunkZ << 4});
        List<GeneratedStructure> out = new ArrayList<>();
        if (!r.ok()) {
            return out;
        }
        Wire.Reader in = r.reader();
        int n = in.i32();
        for (int i = 0; i < n; i++) {
            Generated g = Generated.read(in);
            if (g != null) {
                out.add(g);
            }
        }
        return out;
    }

    /** Tells whether a piece of a structure holds a block. */
    @SuppressWarnings("deprecation")
    static boolean structureAt(MagnetiteWorld world, int x, int y, int z, Structure structure) {
        NamespacedKey key = Registry.STRUCTURE.getKey(structure);
        if (key == null) {
            return false;
        }
        HostCall.Result r = world.call(HostCall.WORLD_QUERIES,
                new Wire.Writer().i32(STRUCTURE_AT).i32(x).i32(y).i32(z).text(key.toString()).toBytes(),
                new int[] {x, y, z});
        return r.ok() && r.reader().i32() != 0;
    }

    /** Reads the legacy table, block keys with their states and items with their names. */
    static Wire.@Nullable Reader legacyTable() {
        HostCall.Result r = HostCall.call(HostCall.WORLD_QUERIES, 0, new Wire.Writer().i32(LEGACY).toBytes());
        return r.ok() ? r.reader() : null;
    }

    /** Boxes of a block state. */
    record Shape(boolean moves, List<BoundingBox> boxes) {
    }

    /** Reads the boxes of a state by mode at a block. */
    static Shape shape(int state, int mode, int x, int y, int z) {
        HostCall.Result r = HostCall.call(HostCall.WORLD_QUERIES, 0,
                new Wire.Writer().i32(SHAPE).i32(state).i32(mode).i32(x).i32(y).i32(z).toBytes());
        List<BoundingBox> boxes = new ArrayList<>();
        if (!r.ok()) {
            return new Shape(false, boxes);
        }
        Wire.Reader in = r.reader();
        boolean moves = in.i32() != 0;
        int n = in.i32();
        for (int i = 0; i < n; i++) {
            double[] v = new double[6];
            for (int j = 0; j < 6; j++) {
                v[j] = Double.longBitsToDouble(in.i64());
            }
            boxes.add(new BoundingBox(v[0], v[1], v[2], v[3], v[4], v[5]));
        }
        return new Shape(moves, List.copyOf(boxes));
    }

    // A block box of vanilla, both corners inclusive, as a Bukkit box.
    private static BoundingBox box(int[] b) {
        return new BoundingBox(b[0], b[1], b[2], b[3] + 1, b[4] + 1, b[5] + 1);
    }

    /** A generated structure start, like CraftGeneratedStructure. */
    @SuppressWarnings("deprecation")
    static final class Generated implements GeneratedStructure {
        private final Structure structure;
        private final BoundingBox box;
        private final List<StructurePiece> pieces;
        private final MagnetitePersistentDataContainer pdc;

        private Generated(Structure structure, BoundingBox box, List<StructurePiece> pieces,
                MagnetitePersistentDataContainer pdc) {
            this.structure = structure;
            this.box = box;
            this.pieces = pieces;
            this.pdc = pdc;
        }

        static @Nullable Generated read(Wire.Reader in) {
            NamespacedKey key = NamespacedKey.fromString(in.text());
            int[] b = new int[6];
            for (int i = 0; i < 6; i++) {
                b[i] = in.i32();
            }
            int n = in.i32();
            List<StructurePiece> pieces = new ArrayList<>(n);
            for (int i = 0; i < n; i++) {
                int[] p = new int[6];
                for (int j = 0; j < 6; j++) {
                    p[j] = in.i32();
                }
                BoundingBox pb = box(p);
                pieces.add(pb::clone);
            }
            Map<String, Object> values = Nbt.decodeCompound(in.bytes());
            Structure structure = key == null ? null : Registry.STRUCTURE.get(key);
            if (structure == null) {
                return null;
            }
            return new Generated(structure, box(b), List.copyOf(pieces),
                    MagnetitePersistentDataContainer.fromNbt(values));
        }

        @Override
        public BoundingBox getBoundingBox() {
            return box.clone();
        }

        @Override
        public Structure getStructure() {
            return structure;
        }

        @Override
        public Collection<StructurePiece> getPieces() {
            return pieces;
        }

        @Override
        public PersistentDataContainer getPersistentDataContainer() {
            return pdc;
        }
    }
}
