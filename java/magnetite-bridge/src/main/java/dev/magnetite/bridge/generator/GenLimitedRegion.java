package dev.magnetite.bridge.generator;

import dev.magnetite.bridge.base.AbstractLimitedRegion;
import dev.magnetite.bridge.entity.SpawnTypes;
import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.world.MagnetiteFluidData;
import dev.magnetite.bridge.world.RayClip;
import io.papermc.paper.block.fluid.FluidData;
import io.papermc.paper.world.MoonPhase;
import java.util.ArrayList;
import java.util.Collection;
import java.util.HashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Random;
import java.util.Set;
import java.util.function.Consumer;
import java.util.function.Predicate;
import java.util.logging.Logger;
import org.bukkit.FeatureFlag;
import org.bukkit.HeightMap;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.TreeType;
import org.bukkit.World;
import org.bukkit.block.Biome;
import org.bukkit.block.BlockState;
import org.bukkit.block.data.BlockData;
import org.bukkit.entity.Entity;
import org.bukkit.entity.EntityType;
import org.bukkit.entity.LivingEntity;
import org.bukkit.event.entity.CreatureSpawnEvent;
import org.bukkit.util.BoundingBox;
import org.bukkit.util.Vector;
import org.jspecify.annotations.Nullable;

/** The region a block populator may change. */
final class GenLimitedRegion extends AbstractLimitedRegion {

    /** Blocks around the center chunk a populator may reach. */
    static final int BUFFER = 16;

    /** Moves chunk states and biomes between the region and the chunks Rust lent. */
    interface ChunkIo {
        /** Reads the states of a chunk. */
        int[] states(int index);

        /** Reads the biome ids of a chunk. */
        int[] biomes(int index);

        /** Writes the states of a chunk back. */
        void putStates(int index, int[] states);

        /** Writes the biome ids of a chunk back. */
        void putBiomes(int index, int[] biomes);
    }

    private static final Logger LOGGER = Logger.getLogger("Magnetite");

    private final World world;
    private final int centerX;
    private final int centerZ;
    private final int minY;
    private final int maxY;
    private final int[] @Nullable [] chunks = new int[9][];
    private final int[] @Nullable [] biomes = new int[9][];
    private final RegionStore.@Nullable Extras[] extras = new RegionStore.Extras[9];
    private @Nullable ChunkIo io;
    private final BlockMapper blocks;
    private final BiomeMapper biomeMap;
    private final RegionStore store;
    private final int buffer;
    private final Set<RegionStore.Saved> added = new LinkedHashSet<>();
    private int written;
    private int biomesWritten;
    private boolean closed;

    /** Creates the region. */
    GenLimitedRegion(World world, int centerX, int centerZ, int minY, int maxY, ChunkIo io, BlockMapper blocks,
            BiomeMapper biomeMap, RegionStore store) {
        this(world, centerX, centerZ, minY, maxY, io, blocks, biomeMap, store, BUFFER);
    }

    /** Creates a region that reaches some blocks around its chunk. */
    GenLimitedRegion(World world, int centerX, int centerZ, int minY, int maxY, ChunkIo io, BlockMapper blocks,
            BiomeMapper biomeMap, RegionStore store, int buffer) {
        this.buffer = buffer;
        this.world = world;
        this.centerX = centerX;
        this.centerZ = centerZ;
        this.minY = minY;
        this.maxY = maxY;
        this.io = io;
        this.blocks = blocks;
        this.biomeMap = biomeMap;
        this.store = store;
    }

    BlockMapper blocks() {
        return blocks;
    }

    /** Returns what makes the entities that calls of region entities run on. */
    HiddenEntities hidden() {
        return store.hidden();
    }

    /** Returns the chunks populators wrote blocks or biomes to. */
    int written() {
        return written | biomesWritten;
    }

    /** Ends access once populators returned. */
    void breakLink() {
        if (closed) {
            return;
        }
        flush();
        saveExtras();
        io = null;
        closed = true;
    }

    // Writes the chunk copies that changed back.
    private void flush() {
        ChunkIo c = io;
        if (c == null) {
            return;
        }
        for (int i = 0; i < 9; i++) {
            int[] s = chunks[i];
            if (s != null && (written & (1 << i)) != 0) {
                c.putStates(i, s);
            }
            int[] b = biomes[i];
            if (b != null && (biomesWritten & (1 << i)) != 0) {
                c.putBiomes(i, b);
            }
        }
    }

    // Entities move to the chunk they stand in.
    private void saveExtras() {
        boolean any = !added.isEmpty();
        for (RegionStore.Extras e : extras) {
            any |= e != null;
        }
        if (!any) {
            return;
        }
        for (int i = 0; i < 9; i++) {
            extras(i);
        }
        Set<RegionStore.Saved> all = roots();
        for (RegionStore.Extras e : extras) {
            e.entities.clear();
        }
        for (RegionStore.Saved s : all) {
            double[] p = position(s);
            int bx = (int) Math.floor(p[0]);
            int by = (int) Math.floor(p[1]);
            int bz = (int) Math.floor(p[2]);
            if (!isInRegion(bx, Math.clamp(by, minY, maxY - 1), bz)) {
                LOGGER.warning("Entity " + s.data.get("id") + " left the limited region and was not saved");
                continue;
            }
            extras[chunkIndex(bx, bz)].entities.add(s);
        }
        for (int i = 0; i < 9; i++) {
            store.write(centerX + i % 3 - 1, centerZ + i / 3 - 1, extras[i]);
        }
    }

    // Every entity of the region that rides no other.
    private Set<RegionStore.Saved> roots() {
        Set<RegionStore.Saved> out = new LinkedHashSet<>();
        for (RegionStore.Extras e : extras) {
            if (e != null) {
                e.entities.forEach(s -> out.add(s.root()));
            }
        }
        added.forEach(s -> out.add(s.root()));
        out.removeIf(s -> s.removed);
        return out;
    }

    /** Takes an entity off the one it rides and keeps it in the region. */
    void dismount(RegionStore.Saved rider) {
        boolean here = roots().contains(rider.root());
        rider.leave();
        if (here) {
            added.add(rider);
        }
    }

    private static double[] position(RegionStore.Saved s) {
        double[] out = new double[3];
        if (s.data.get("Pos") instanceof List<?> l) {
            for (int i = 0; i < 3 && i < l.size(); i++) {
                out[i] = l.get(i) instanceof Number n ? n.doubleValue() : 0;
            }
        }
        return out;
    }

    private void open() {
        if (closed) {
            throw new IllegalStateException("Limited region is no longer valid, the populator already returned");
        }
    }

    private int chunkIndex(int x, int z) {
        return ((z >> 4) - centerZ + 1) * 3 + ((x >> 4) - centerX + 1);
    }

    private ChunkIo io() {
        open();
        ChunkIo c = io;
        if (c == null) {
            throw new IllegalStateException("Limited region is no longer valid, the populator already returned");
        }
        return c;
    }

    private int[] chunk(int index) {
        int[] c = chunks[index];
        if (c == null) {
            c = io().states(index);
            chunks[index] = c;
        }
        open();
        return c;
    }

    private int[] biomeIds(int index) {
        int[] b = biomes[index];
        if (b == null) {
            b = io().biomes(index);
            biomes[index] = b;
        }
        open();
        return b;
    }

    private RegionStore.Extras extras(int index) {
        RegionStore.Extras e = extras[index];
        if (e == null) {
            e = store.read(centerX + index % 3 - 1, centerZ + index / 3 - 1);
            extras[index] = e;
        }
        return e;
    }

    private void check(int x, int y, int z) {
        if (!isInRegion(x, y, z)) {
            throw new IllegalArgumentException("Coordinates " + x + ", " + y + ", " + z + " are not in the region");
        }
    }

    private static int local(int minY, int x, int y, int z) {
        return ((y - minY) * 16 + (z & 15)) * 16 + (x & 15);
    }

    private int state(int x, int y, int z) {
        check(x, y, z);
        return chunk(chunkIndex(x, z))[local(minY, x, y, z)];
    }

    // A block of another type drops the block entity data of the old one.
    private void write(int x, int y, int z, int state) {
        check(x, y, z);
        int index = chunkIndex(x, z);
        int[] c = chunk(index);
        int at = local(minY, x, y, z);
        int old = c[at];
        c[at] = state;
        written |= 1 << index;
        if (old != state && blocks.material(old) != blocks.material(state)) {
            RegionStore.Extras e = extras[index];
            if (e != null || blocks.tileKind(old) != null) {
                extras(index).tiles.remove(RegionStore.key(x, y, z));
            }
        }
    }

    @Override
    public int getBuffer() {
        return buffer;
    }

    @Override
    public boolean isInRegion(Location location) {
        return isInRegion(location.getBlockX(), location.getBlockY(), location.getBlockZ());
    }

    @Override
    public boolean isInRegion(int x, int y, int z) {
        int x0 = (centerX << 4) - buffer;
        int z0 = (centerZ << 4) - buffer;
        return x >= x0 && x < x0 + 16 + 2 * buffer && z >= z0 && z < z0 + 16 + 2 * buffer && y >= minY
                && y < maxY;
    }

    @Override
    public BlockState getBlockState(int x, int y, int z) {
        int state = state(x, y, z);
        RegionStore.Tile tile = null;
        if (blocks.tileKind(state) != null) {
            RegionStore.Tile t = extras(chunkIndex(x, z)).tiles.get(RegionStore.key(x, y, z));
            if (t != null) {
                tile = new RegionStore.Tile(t.kind,
                        Nbt.decodeCompound(Nbt.encode(t.data)),
                        t.items == null ? null : t.items.clone());
            }
        }
        return GenBlockState.of(this, x, y, z, state, tile);
    }

    @Override
    public void setBlockState(int x, int y, int z, BlockState state) {
        GenBlockState own = GenBlockState.handlerOf(state);
        if (own == null) {
            setBlockData(x, y, z, state.getBlockData());
            return;
        }
        int s = own.state();
        write(x, y, z, s);
        RegionStore.Tile tile = own.tile();
        if (tile != null) {
            extras(chunkIndex(x, z)).tiles.put(RegionStore.key(x, y, z), new RegionStore.Tile(tile.kind,
                    Nbt.decodeCompound(Nbt.encode(tile.data)),
                    tile.items == null ? null : tile.items.clone()));
        }
    }

    // Every block in the region chunks that has a block entity.
    @Override
    public List<BlockState> getTileEntities() {
        open();
        List<BlockState> out = new ArrayList<>();
        Map<Integer, Boolean> tiles = new HashMap<>();
        int x0 = (centerX - 1) << 4;
        int z0 = (centerZ - 1) << 4;
        for (int i = 0; i < 9; i++) {
            int[] c = chunk(i);
            int cx = x0 + (i % 3) * 16;
            int cz = z0 + (i / 3) * 16;
            for (int at = 0; at < c.length; at++) {
                if (c[at] != 0 && tiles.computeIfAbsent(c[at], s -> blocks.tileKind(s) != null)) {
                    int x = cx + (at & 15);
                    int z = cz + ((at >> 4) & 15);
                    int y = minY + (at >> 8);
                    out.add(getBlockState(x, y, z));
                }
            }
        }
        return out;
    }

    @Override
    public void scheduleBlockUpdate(int x, int y, int z) {
        store.schedule(false, x, y, z, state(x, y, z));
    }

    @Override
    public void scheduleFluidUpdate(int x, int y, int z) {
        store.schedule(true, x, y, z, state(x, y, z));
    }

    @Override
    public World getWorld() {
        return world;
    }

    @Override
    public int getCenterChunkX() {
        return centerX;
    }

    @Override
    public int getCenterChunkZ() {
        return centerZ;
    }

    @Override
    public NamespacedKey getKey() {
        return world.getKey();
    }

    private int biomeIndex(int x, int y, int z) {
        return local(minY, x, Math.clamp(y, minY, maxY - 1), z);
    }

    @Override
    public Biome getBiome(int x, int y, int z) {
        check(x, y, z);
        int[] b = biomeIds(chunkIndex(x, z));
        int i = biomeIndex(x, y, z);
        Biome biome = i < b.length ? biomeMap.biome(b[i]) : null;
        if (biome == null) {
            throw new IllegalStateException("Biome at " + x + " " + y + " " + z + " is unknown");
        }
        return biome;
    }

    @Override
    public Biome getComputedBiome(int x, int y, int z) {
        return getBiome(x, y, z);
    }

    // Sets the stored biome of the block.
    @Override
    public void setBiome(int x, int y, int z, Biome biome) {
        check(x, y, z);
        int id = biomeMap.id(biome);
        if (id < 0) {
            throw new IllegalArgumentException("Cannot set the biome to " + biome);
        }
        int index = chunkIndex(x, z);
        int[] b = biomeIds(index);
        int i = biomeIndex(x, y, z);
        if (i < b.length && b[i] != id) {
            b[i] = id;
            biomesWritten |= 1 << index;
        }
    }

    @Override
    public BlockData getBlockData(int x, int y, int z) {
        return blocks.data(state(x, y, z));
    }

    @Override
    public Material getType(int x, int y, int z) {
        return blocks.material(state(x, y, z));
    }

    @Override
    public void setBlockData(int x, int y, int z, BlockData blockData) {
        write(x, y, z, blocks.state(blockData));
    }

    @Override
    public void setType(int x, int y, int z, Material material) {
        int state = blocks.state(material);
        if (state < 0) {
            throw new IllegalArgumentException(material + " is not a block");
        }
        write(x, y, z, state);
    }

    @Override
    public int getHighestBlockYAt(int x, int z) {
        return getHighestBlockYAt(x, z, HeightMap.MOTION_BLOCKING);
    }

    @Override
    public int getHighestBlockYAt(Location location) {
        return getHighestBlockYAt(location.getBlockX(), location.getBlockZ());
    }

    @Override
    public int getHighestBlockYAt(int x, int z, HeightMap heightMap) {
        check(x, minY, z);
        int[] c = chunk(chunkIndex(x, z));
        for (int y = maxY - 1; y >= minY; y--) {
            if (blocks.counts(heightMap, c[local(minY, x, y, z)])) {
                return y;
            }
        }
        return minY - 1;
    }

    @Override
    public int getHighestBlockYAt(Location location, HeightMap heightMap) {
        return getHighestBlockYAt(location.getBlockX(), location.getBlockZ(), heightMap);
    }

    /** The vanilla configured feature a tree type grows. */
    static String treeFeature(TreeType type) {
        return switch (type) {
            case BIG_TREE -> "fancy_oak";
            case BIRCH -> "birch";
            case REDWOOD -> "spruce";
            case TALL_REDWOOD -> "pine";
            case JUNGLE -> "mega_jungle_tree";
            case SMALL_JUNGLE -> "jungle_tree_no_vine";
            case COCOA_TREE -> "jungle_tree";
            case JUNGLE_BUSH -> "jungle_bush";
            case RED_MUSHROOM -> "huge_red_mushroom";
            case BROWN_MUSHROOM -> "huge_brown_mushroom";
            case SWAMP -> "swamp_oak";
            case ACACIA -> "acacia";
            case DARK_OAK -> "dark_oak";
            case MEGA_REDWOOD -> "mega_spruce";
            case MEGA_PINE -> "mega_pine";
            case TALL_BIRCH -> "super_birch_bees_0002";
            case CHORUS_PLANT -> "chorus_plant";
            case CRIMSON_FUNGUS -> "crimson_fungus_planted";
            case WARPED_FUNGUS -> "warped_fungus_planted";
            case AZALEA -> "azalea_tree";
            case MANGROVE -> "mangrove";
            case TALL_MANGROVE -> "tall_mangrove";
            case CHERRY -> "cherry";
            case PALE_OAK -> "pale_oak";
            case PALE_OAK_CREAKING -> "pale_oak_creaking";
            case RED_POPLAR -> "red_poplar";
            case ORANGE_POPLAR -> "orange_poplar";
            case YELLOW_POPLAR -> "yellow_poplar";
            default -> "oak";
        };
    }

    // Rust grows the tree on the lent chunks.
    @Override
    public boolean generateTree(Location location, Random random, TreeType type) {
        int x = location.getBlockX();
        int y = location.getBlockY();
        int z = location.getBlockZ();
        check(x, y, z);
        open();
        flush();
        RegionStore.Growth grown = store.tree(x, y, z, treeFeature(type), random.nextLong());
        int mask = grown == null ? 0 : grown.mask();
        for (int i = 0; i < 9; i++) {
            if (((written | mask) & (1 << i)) != 0) {
                chunks[i] = null;
            }
        }
        if (grown == null || mask == 0) {
            return false;
        }
        written |= mask;
        for (RegionStore.Held h : grown.held()) {
            RegionStore.Extras here = extras(chunkIndex(h.chunkX() << 4, h.chunkZ() << 4));
            here.tiles.putAll(h.extras().tiles);
            here.entities.addAll(h.extras().entities);
        }
        return true;
    }

    // The tree grows into a captured list offered as states.
    @Override
    public boolean generateTree(Location location, Random random, TreeType type,
            @Nullable Predicate<? super BlockState> predicate) {
        int x = location.getBlockX();
        int y = location.getBlockY();
        int z = location.getBlockZ();
        check(x, y, z);
        open();
        flush();
        RegionStore.Growth grown = store.treeChanges(x, y, z, treeFeature(type), random.nextLong());
        if (grown == null || grown.blocks().isEmpty()) {
            return false;
        }
        Map<Long, RegionStore.Tile> tiles = new HashMap<>();
        for (RegionStore.Held h : grown.held()) {
            tiles.putAll(h.extras().tiles);
        }
        for (int[] c : grown.blocks()) {
            if (!isInRegion(c[0], c[1], c[2])) {
                continue;
            }
            BlockState state = GenBlockState.of(this, c[0], c[1], c[2], c[3],
                    tiles.get(RegionStore.key(c[0], c[1], c[2])));
            if (predicate == null || predicate.test(state)) {
                state.update(true, true);
            }
        }
        return true;
    }

    @Override
    public boolean generateTree(Location location, Random random, TreeType type,
            @Nullable Consumer<? super BlockState> consumer) {
        return generateTree(location, random, type, (Predicate<? super BlockState>) state -> {
            if (consumer != null) {
                consumer.accept(state);
            }
            return true;
        });
    }

    // Entities

    private List<Entity> entities() {
        open();
        List<Entity> out = new ArrayList<>();
        for (int i = 0; i < 9; i++) {
            extras(i);
        }
        roots().forEach(s -> collect(s, out));
        return out;
    }

    // An entity and all that ride on it.
    private void collect(RegionStore.Saved s, List<Entity> out) {
        Entity e = GenEntity.of(this, s);
        if (e != null) {
            out.add(e);
        }
        s.riders.forEach(rider -> collect(rider, out));
    }

    @Override
    public List<Entity> getEntities() {
        return entities();
    }

    @Override
    public List<LivingEntity> getLivingEntities() {
        List<LivingEntity> out = new ArrayList<>();
        for (Entity e : entities()) {
            if (e instanceof LivingEntity l) {
                out.add(l);
            }
        }
        return out;
    }

    @Override
    public <T extends Entity> Collection<T> getEntitiesByClass(Class<T> cls) {
        List<T> out = new ArrayList<>();
        for (Entity e : entities()) {
            if (cls.isInstance(e)) {
                out.add(cls.cast(e));
            }
        }
        return out;
    }

    @Override
    public Collection<Entity> getEntitiesByClasses(Class<?>... classes) {
        List<Entity> out = new ArrayList<>();
        for (Entity e : entities()) {
            for (Class<?> c : classes) {
                if (c.isInstance(e)) {
                    out.add(e);
                    break;
                }
            }
        }
        return out;
    }

    @Override
    public <T extends Entity> T createEntity(Location location, Class<T> cls) {
        check(location.getBlockX(), location.getBlockY(), location.getBlockZ());
        open();
        Entity e = GenEntity.of(this, GenEntity.fresh(SpawnTypes.of(cls), location));
        if (e == null) {
            throw new IllegalArgumentException("Cannot spawn an entity for " + cls.getName());
        }
        return cls.cast(e);
    }

    @Override
    public <T extends Entity> T addEntity(T entity) {
        RegionStore.Saved s = GenEntity.savedOf(entity);
        if (s == null) {
            throw new IllegalArgumentException("Only entities made by this region can be added");
        }
        added.add(s);
        return entity;
    }

    @Override
    public <T extends Entity> T spawn(Location location, Class<T> cls, @Nullable Consumer<? super T> function,
            CreatureSpawnEvent.SpawnReason reason) {
        T entity = createEntity(location, cls);
        if (function != null) {
            function.accept(entity);
        }
        return addEntity(entity);
    }

    @Override
    public <T extends Entity> T spawn(Location location, Class<T> cls, boolean randomizeData,
            @Nullable Consumer<? super T> function) {
        return spawn(location, cls, function, CreatureSpawnEvent.SpawnReason.CUSTOM);
    }

    @Override
    public Entity spawnEntity(Location location, EntityType type, boolean randomizeData) {
        Class<? extends Entity> cls = type.getEntityClass();
        if (cls == null) {
            throw new IllegalArgumentException("Cannot spawn " + type);
        }
        return spawn(location, cls, null, CreatureSpawnEvent.SpawnReason.CUSTOM);
    }

    @Override
    public Set<FeatureFlag> getFeatureFlags() {
        return world.getFeatureFlags();
    }

    @Override
    public MoonPhase getMoonPhase() {
        return world.getMoonPhase();
    }

    @Override
    public FluidData getFluidData(int x, int y, int z) {
        return MagnetiteFluidData.of(getBlockData(x, y, z));
    }

    // The collision boxes of the region blocks a box overlaps.
    @Override
    public boolean hasCollisionsIn(BoundingBox box) {
        for (int x = (int) Math.floor(box.getMinX()); x < Math.ceil(box.getMaxX()); x++) {
            for (int y = (int) Math.floor(box.getMinY()); y < Math.ceil(box.getMaxY()); y++) {
                for (int z = (int) Math.floor(box.getMinZ()); z < Math.ceil(box.getMaxZ()); z++) {
                    if (!isInRegion(x, y, z)) {
                        continue;
                    }
                    Location at = new Location(world, x, y, z);
                    for (BoundingBox shape : getBlockData(x, y, z).getCollisionShape(at)
                            .getBoundingBoxes()) {
                        if (shape.clone().shift(x, y, z).overlaps(box)) {
                            return true;
                        }
                    }
                }
            }
        }
        return false;
    }

    // Walks the blocks the segment passes and tests their boxes.
    @Override
    public boolean lineOfSightExists(Location from, Location to) {
        Vector start = from.toVector();
        Vector dir = to.toVector().subtract(start);
        double length = dir.length();
        if (length == 0) {
            return true;
        }
        Vector ray = dir.clone();
        dir.multiply(1 / length);
        int x = from.getBlockX();
        int y = from.getBlockY();
        int z = from.getBlockZ();
        int[] step = {(int) Math.signum(dir.getX()), (int) Math.signum(dir.getY()), (int) Math.signum(dir.getZ())};
        double[] d = {dir.getX(), dir.getY(), dir.getZ()};
        double[] p = {start.getX(), start.getY(), start.getZ()};
        int[] cell = {x, y, z};
        double[] next = new double[3];
        double[] delta = new double[3];
        for (int i = 0; i < 3; i++) {
            delta[i] = d[i] == 0 ? Double.POSITIVE_INFINITY : Math.abs(1 / d[i]);
            double edge = step[i] > 0 ? cell[i] + 1 - p[i] : p[i] - cell[i];
            next[i] = d[i] == 0 ? Double.POSITIVE_INFINITY : edge * delta[i];
        }
        double travelled = 0;
        while (travelled <= length) {
            if (isInRegion(cell[0], cell[1], cell[2])) {
                Location at = new Location(world, cell[0], cell[1], cell[2]);
                List<BoundingBox> shape = List.copyOf(getBlockData(cell[0], cell[1], cell[2])
                        .getCollisionShape(at).getBoundingBoxes());
                if (RayClip.clip(shape, cell[0], cell[1], cell[2], start, ray) != null) {
                    return false;
                }
            }
            int axis = next[0] < next[1] ? (next[0] < next[2] ? 0 : 2) : (next[1] < next[2] ? 1 : 2);
            travelled = next[axis];
            next[axis] += delta[axis];
            cell[axis] += step[axis];
        }
        return true;
    }

    /** Returns the block entity data stored for a block. */
    @Nullable Map<String, Object> tileData(int x, int y, int z) {
        RegionStore.Tile t = extras(chunkIndex(x, z)).tiles.get(RegionStore.key(x, y, z));
        return t == null ? null : t.data;
    }
}
