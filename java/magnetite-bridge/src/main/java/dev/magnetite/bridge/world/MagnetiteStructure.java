package dev.magnetite.bridge.world;

import com.google.common.base.Preconditions;
import dev.magnetite.bridge.generator.GenEntity;
import dev.magnetite.bridge.generator.RegionPlacer;
import dev.magnetite.bridge.generator.TileKinds;
import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.persistence.MagnetitePersistentDataContainer;
import java.util.ArrayList;
import java.util.Collection;
import java.util.Collections;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Random;
import org.bukkit.Bukkit;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.RegionAccessor;
import org.bukkit.World;
import org.bukkit.block.BlockState;
import org.bukkit.block.data.BlockData;
import org.bukkit.block.structure.Mirror;
import org.bukkit.block.structure.StructureRotation;
import org.bukkit.entity.Entity;
import org.bukkit.generator.LimitedRegion;
import org.bukkit.persistence.PersistentDataContainer;
import org.bukkit.structure.Palette;
import org.bukkit.structure.Structure;
import org.bukkit.util.BlockTransformer;
import org.bukkit.util.BlockVector;
import org.bukkit.util.EntityTransformer;
import org.jspecify.annotations.Nullable;

/** A structure template like CraftStructure, writing changes back to the cache when registered. */
public final class MagnetiteStructure implements Structure {

    private volatile StructureTemplates.Info info;
    private final MagnetitePersistentDataContainer pdc;
    private volatile @Nullable String bound;

    MagnetiteStructure(StructureTemplates.Info info) {
        this.info = info;
        Map<String, Object> tag = Nbt.decodeCompound(info.nbt());
        this.pdc = tag.get("BukkitValues") instanceof Map<?, ?> m ? MagnetitePersistentDataContainer.fromNbt(cast(m))
                : new MagnetitePersistentDataContainer();
        this.pdc.onChange(this::changed);
    }

    @SuppressWarnings("unchecked")
    private static Map<String, Object> cast(Map<?, ?> m) {
        return (Map<String, Object>) m;
    }

    /** Ties the structure to a key of the cache so changes reach it, or unties it with null. */
    void bind(@Nullable String key) {
        bound = key;
    }

    /** Returns the key the structure is tied to, null when not registered. */
    @Nullable String bound() {
        return bound;
    }

    /** Returns the template compound with the plugin data, as vanilla saves it. */
    byte[] encoded() {
        Map<String, Object> tag = Nbt.decodeCompound(info.nbt());
        if (pdc.isEmpty()) {
            tag.remove("BukkitValues");
        } else {
            tag.put("BukkitValues", pdc.toNbt());
        }
        return Nbt.encode(tag);
    }

    private void changed() {
        String key = bound();
        if (key != null) {
            StructureTemplates.register(key, encoded());
        }
    }

    @Override
    public BlockVector getSize() {
        int[] s = info.size();
        return new BlockVector(s[0], s[1], s[2]);
    }

    @Override
    public List<Palette> getPalettes() {
        List<Palette> out = new ArrayList<>();
        for (List<StructureTemplates.BlockInfo> blocks : info.palettes()) {
            out.add(new View(blocks));
        }
        return out;
    }

    @Override
    public int getPaletteCount() {
        return info.palettes().size();
    }

    // Like CraftStructure, each entity is made fresh in the overworld at its template position.
    @Override
    public List<Entity> getEntities() {
        List<Entity> out = new ArrayList<>();
        World world = Bukkit.getWorlds().get(0);
        for (StructureTemplates.EntityInfo e : info.entities()) {
            Map<String, Object> data = Nbt.decodeCompound(e.nbt());
            data.put("Pos", new ArrayList<>(List.of(e.pos()[0], e.pos()[1], e.pos()[2])));
            Entity entity = GenEntity.unspawned(world, data);
            if (entity != null) {
                out.add(entity);
            }
        }
        return Collections.unmodifiableList(out);
    }

    @Override
    public int getEntityCount() {
        return info.entities().size();
    }

    @Override
    public PersistentDataContainer getPersistentDataContainer() {
        return pdc;
    }

    @Override
    public void place(Location location, boolean includeEntities, StructureRotation structureRotation, Mirror mirror,
            int palette, float integrity, Random random) {
        place(location, includeEntities, structureRotation, mirror, palette, integrity, random, List.of(), List.of());
    }

    @Override
    public void place(Location location, boolean includeEntities, StructureRotation structureRotation, Mirror mirror,
            int palette, float integrity, Random random, Collection<BlockTransformer> blockTransformers,
            Collection<EntityTransformer> entityTransformers) {
        Preconditions.checkArgument(location != null, "Location cannot be null");
        location.checkFinite();
        World world = location.getWorld();
        Preconditions.checkArgument(world != null, "The World of Location cannot be null");
        BlockVector at = new BlockVector(location.getBlockX(), location.getBlockY(), location.getBlockZ());
        place(world, at, includeEntities, structureRotation, mirror, palette, integrity, random, blockTransformers,
                entityTransformers);
    }

    @Override
    public void place(RegionAccessor regionAccessor, BlockVector location, boolean includeEntities,
            StructureRotation structureRotation, Mirror mirror, int palette, float integrity, Random random) {
        place(regionAccessor, location, includeEntities, structureRotation, mirror, palette, integrity, random,
                List.of(), List.of());
    }

    @Override
    public void place(RegionAccessor regionAccessor, BlockVector location, boolean includeEntities,
            StructureRotation structureRotation, Mirror mirror, int palette, float integrity, Random random,
            Collection<BlockTransformer> blockTransformers, Collection<EntityTransformer> entityTransformers) {
        Preconditions.checkArgument(location != null, "Location cannot be null");
        Preconditions.checkArgument(regionAccessor != null, "RegionAccessor cannot be null");
        Preconditions.checkArgument(blockTransformers != null, "BlockTransformers cannot be null");
        Preconditions.checkArgument(entityTransformers != null, "EntityTransformers cannot be null");
        location.checkFinite();
        Preconditions.checkArgument(integrity >= 0F && integrity <= 1F,
                "Integrity value (%S) must be between 0 and 1 inclusive", integrity);
        boolean region = RegionPlacer.isRegion(regionAccessor);
        if (!region && !(regionAccessor instanceof MagnetiteWorld)) {
            throw new IllegalArgumentException("Cannot place a structure into " + regionAccessor);
        }
        StructureTemplates.Request request = draw(location, includeEntities, structureRotation, mirror, palette,
                integrity, random);
        if (request == null) {
            return;
        }
        if (region) {
            placeInRegion((LimitedRegion) regionAccessor, request, blockTransformers, entityTransformers);
        } else if (blockTransformers.isEmpty() && entityTransformers.isEmpty()) {
            StructureTemplates.place((MagnetiteWorld) regionAccessor, request);
        } else {
            placeTransformed((MagnetiteWorld) regionAccessor, request, location, blockTransformers,
                    entityTransformers);
        }
    }

    // Draws palette and block integrity from the plugin random like placeInWorld, then loot seed.
    private StructureTemplates.@Nullable Request draw(BlockVector at, boolean includeEntities,
            StructureRotation rotation, Mirror mirror, int palette, float integrity, Random random) {
        List<List<StructureTemplates.BlockInfo>> palettes = info.palettes();
        int count = palettes.size();
        if (count == 0) {
            return null;
        }
        int index;
        if (palette >= 0) {
            if (palette >= count) {
                throw new IllegalArgumentException("Palette index out of bounds. Got " + palette
                        + " where there are only " + count + " palettes available.");
            }
            index = palette;
        } else {
            index = random.nextInt(count);
        }
        List<StructureTemplates.BlockInfo> blocks = palettes.get(index);
        int[] size = info.size();
        if ((blocks.isEmpty() && (!includeEntities || info.entities().isEmpty())) || size[0] < 1 || size[1] < 1
                || size[2] < 1) {
            return null;
        }
        byte[] keep = new byte[blocks.size()];
        for (int i = 0; i < keep.length; i++) {
            // Like BlockRotProcessor, a block stays when the draw is at most the integrity.
            keep[i] = (byte) (random.nextFloat() <= integrity ? 1 : 0);
        }
        return new StructureTemplates.Request(at.getBlockX(), at.getBlockY(), at.getBlockZ(), encoded(), index, keep,
                rotation.ordinal(), mirror(mirror), includeEntities, random.nextLong());
    }

    private static int mirror(Mirror mirror) {
        return switch (mirror) {
            case LEFT_RIGHT -> 1;
            case FRONT_BACK -> 2;
            default -> 0;
        };
    }

    private static @Nullable String kindOf(BlockData data, byte @Nullable [] nbt) {
        if (nbt != null && Nbt.decodeCompound(nbt).get("id") instanceof String id) {
            return id;
        }
        return TileKinds.of(data.getMaterial());
    }

    private static BlockData dataOf(int state) {
        BlockData data = StateBlockData.ofState(state);
        return data != null ? data : StateBlockData.ofMaterial(Material.AIR);
    }

    // Runs the block transformers on one block, like CraftStructureTransformer.
    private static BlockState transform(LimitedRegion region, int x, int y, int z, BlockState original,
            BlockState world, Collection<BlockTransformer> transformers) {
        BlockTransformer.TransformationState state = new BlockTransformer.TransformationState() {
            @Override
            public BlockState getOriginal() {
                return original.copy();
            }

            @Override
            public BlockState getWorld() {
                return world.copy();
            }
        };
        BlockState current = original.copy();
        for (BlockTransformer t : transformers) {
            current = Preconditions.checkNotNull(t.transform(region, x, y, z, current, state),
                    "BlockTransformer return value");
        }
        return current;
    }

    // Runs the entity transformers on one entity, true when it may spawn.
    private static boolean allowed(LimitedRegion region, Entity entity, Collection<EntityTransformer> transformers) {
        Location at = entity.getLocation();
        boolean allowed = true;
        for (EntityTransformer t : transformers) {
            allowed = t.transform(region, at.getBlockX(), at.getBlockY(), at.getBlockZ(), entity, allowed);
        }
        return allowed;
    }

    // Writes the placement into the limited region of a block populator.
    private void placeInRegion(LimitedRegion region, StructureTemplates.Request request,
            Collection<BlockTransformer> blockTransformers, Collection<EntityTransformer> entityTransformers) {
        StructureTemplates.Processed done = StructureTemplates.process(request);
        for (StructureTemplates.BlockInfo b : done.blocks()) {
            if (!region.isInRegion(b.x(), b.y(), b.z())) {
                continue;
            }
            BlockState placed = RegionPlacer.state(region, b.x(), b.y(), b.z(), b.state(),
                    kindOf(dataOf(b.state()), b.nbt()), b.nbt());
            if (!blockTransformers.isEmpty()) {
                placed = transform(region, b.x(), b.y(), b.z(), placed, region.getBlockState(b.x(), b.y(), b.z()),
                        blockTransformers);
            }
            region.setBlockState(b.x(), b.y(), b.z(), placed);
        }
        for (byte[] tag : done.entities()) {
            Entity e = RegionPlacer.entity(region, Nbt.decodeCompound(tag));
            if (e != null && region.isInRegion(e.getLocation()) && allowed(region, e, entityTransformers)) {
                region.addEntity(e);
            }
        }
    }

    // Runs the transformers over the processed blocks, then places the outcome as one template.
    private void placeTransformed(MagnetiteWorld world, StructureTemplates.Request request, BlockVector at,
            Collection<BlockTransformer> blockTransformers, Collection<EntityTransformer> entityTransformers) {
        StructureTemplates.Processed done = StructureTemplates.process(request);
        LimitedRegion region = LiveRegion.around(world, at.getBlockX() >> 4, at.getBlockZ() >> 4);
        List<int[]> placed = new ArrayList<>();
        List<byte @Nullable []> tiles = new ArrayList<>();
        for (StructureTemplates.BlockInfo b : done.blocks()) {
            BlockData data = dataOf(b.state());
            String kind = kindOf(data, b.nbt());
            BlockState state = MagnetiteBlockState.unplaced(world, b.x(), b.y(), b.z(), data, kind,
                    kind == null ? null : b.nbt() == null ? Nbt.encode(Nbt.compound()) : b.nbt());
            if (!blockTransformers.isEmpty()) {
                state = transform(region, b.x(), b.y(), b.z(), state, world.getBlockState(b.x(), b.y(), b.z()),
                        blockTransformers);
            }
            TileSnapshot snap = TileSnapshot.of(state);
            if (snap != null) {
                Map<String, Object> nbt = Nbt.decodeCompound(snap.nbt());
                nbt.put("id", snap.kind());
                placed.add(new int[] {b.x(), b.y(), b.z(), snap.state()});
                tiles.add(Nbt.encode(nbt));
            } else {
                placed.add(new int[] {b.x(), b.y(), b.z(), StateBlockData.stateOf(state.getBlockData())});
                tiles.add(null);
            }
        }
        if (!placed.isEmpty()) {
            int[] min = {Integer.MAX_VALUE, Integer.MAX_VALUE, Integer.MAX_VALUE};
            int[] max = {Integer.MIN_VALUE, Integer.MIN_VALUE, Integer.MIN_VALUE};
            for (int[] p : placed) {
                for (int i = 0; i < 3; i++) {
                    min[i] = Math.min(min[i], p[i]);
                    max[i] = Math.max(max[i], p[i]);
                }
            }
            byte[] outcome = Nbt.encode(compound(placed, tiles, min, max));
            StructureTemplates.place(world, new StructureTemplates.Request(min[0], min[1], min[2], outcome, 0,
                    new byte[0], 0, 0, false, request.seed()));
        }
        for (byte[] tag : done.entities()) {
            Entity e = GenEntity.unspawned(world, Nbt.decodeCompound(tag));
            if (e != null && allowed(region, e, entityTransformers)) {
                GenEntity.add(e, world);
            }
        }
    }

    // A one palette template compound of final blocks, relative to the lowest corner.
    private static Map<String, Object> compound(List<int[]> placed, List<byte @Nullable []> tiles, int[] min,
            int[] max) {
        Map<Integer, Integer> ids = new HashMap<>();
        List<Object> palette = new ArrayList<>();
        List<Object> blocks = new ArrayList<>();
        for (int i = 0; i < placed.size(); i++) {
            int[] p = placed.get(i);
            Integer id = ids.get(p[3]);
            if (id == null) {
                id = palette.size();
                ids.put(p[3], id);
                palette.add(stateTag(p[3]));
            }
            Map<String, Object> block = Nbt.compound();
            block.put("pos", new ArrayList<>(List.of(p[0] - min[0], p[1] - min[1], p[2] - min[2])));
            block.put("state", id);
            byte[] tile = tiles.get(i);
            if (tile != null) {
                block.put("nbt", Nbt.decodeCompound(tile));
            }
            blocks.add(block);
        }
        Map<String, Object> out = Nbt.compound();
        out.put("size", new ArrayList<>(List.of(max[0] - min[0] + 1, max[1] - min[1] + 1, max[2] - min[2] + 1)));
        out.put("palette", palette);
        out.put("blocks", blocks);
        out.put("entities", new ArrayList<>());
        return out;
    }

    // A palette entry like NbtUtils writeBlockState.
    private static Map<String, Object> stateTag(int state) {
        Map<String, Object> tag = Nbt.compound();
        BlockStates.Info block = BlockStates.ofState(state);
        tag.put("Name", block == null ? "minecraft:air" : block.key().toString());
        Map<String, String> props = StateBlockData.properties(state);
        if (!props.isEmpty()) {
            Map<String, Object> p = Nbt.compound();
            props.entrySet().stream().sorted(Map.Entry.comparingByKey()).forEach(e -> p.put(e.getKey(), e.getValue()));
            tag.put("Properties", p);
        }
        return tag;
    }

    @Override
    public void fill(Location corner1, Location corner2, boolean includeEntities) {
        Preconditions.checkArgument(corner1 != null, "Location corner1 cannot be null");
        Preconditions.checkArgument(corner2 != null, "Location corner2 cannot be null");
        World world = corner1.getWorld();
        Preconditions.checkArgument(world != null, "World of corner1 Location cannot be null");
        Location origin = new Location(world, Math.min(corner1.getBlockX(), corner2.getBlockX()),
                Math.min(corner1.getBlockY(), corner2.getBlockY()), Math.min(corner1.getBlockZ(), corner2.getBlockZ()));
        BlockVector size = new BlockVector(Math.abs(corner1.getBlockX() - corner2.getBlockX()),
                Math.abs(corner1.getBlockY() - corner2.getBlockY()), Math.abs(corner1.getBlockZ() - corner2.getBlockZ()));
        fill(origin, size, includeEntities);
    }

    @Override
    public void fill(Location origin, BlockVector size, boolean includeEntities) {
        Preconditions.checkArgument(origin != null, "Location origin cannot be null");
        World world = origin.getWorld();
        Preconditions.checkArgument(world != null, "World of Location origin cannot be null");
        Preconditions.checkArgument(size != null, "BlockVector size cannot be null");
        Preconditions.checkArgument(size.getBlockX() >= 1 && size.getBlockY() >= 1 && size.getBlockZ() >= 1,
                "Size must be at least 1x1x1 but was %sx%sx%s", size.getBlockX(), size.getBlockY(), size.getBlockZ());
        if (!(world instanceof MagnetiteWorld w)) {
            throw new IllegalArgumentException("Cannot fill a structure from " + world);
        }
        StructureTemplates.Info filled = StructureTemplates.fill(w,
                new int[] {origin.getBlockX(), origin.getBlockY(), origin.getBlockZ()},
                new int[] {size.getBlockX(), size.getBlockY(), size.getBlockZ()}, includeEntities, "?");
        info = filled;
        changed();
    }

    @Override
    public String toString() {
        int[] s = info.size();
        return "MagnetiteStructure{size=" + s[0] + "x" + s[1] + "x" + s[2] + ", palettes=" + info.palettes().size()
                + ", entities=" + info.entities().size() + "}";
    }

    /** One palette, like CraftPalette, whose blocks are fresh unplaced states on each call. */
    private static final class View implements Palette {
        private final List<StructureTemplates.BlockInfo> blocks;

        View(List<StructureTemplates.BlockInfo> blocks) {
            this.blocks = blocks;
        }

        @Override
        public List<BlockState> getBlocks() {
            MagnetiteWorld world = (MagnetiteWorld) Bukkit.getWorlds().get(0);
            List<BlockState> out = new ArrayList<>(blocks.size());
            for (StructureTemplates.BlockInfo b : blocks) {
                BlockData data = dataOf(b.state());
                String kind = kindOf(data, b.nbt());
                out.add(MagnetiteBlockState.unplaced(world, b.x(), b.y(), b.z(), data, kind,
                        kind == null ? null : b.nbt() == null ? Nbt.encode(Nbt.compound()) : b.nbt()));
            }
            return out;
        }

        @Override
        public int getBlockCount() {
            return blocks.size();
        }
    }
}
