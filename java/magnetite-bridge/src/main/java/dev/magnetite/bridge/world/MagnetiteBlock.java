package dev.magnetite.bridge.world;

import com.destroystokyo.paper.block.BlockSoundGroup;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.base.AbstractBlock;
import dev.magnetite.bridge.inventory.ItemCodec;
import dev.magnetite.bridge.registry.GameData;
import java.util.ArrayList;
import java.util.Collection;
import java.util.List;
import java.util.Objects;
import org.bukkit.Chunk;
import org.bukkit.FluidCollisionMode;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.Sound;
import org.bukkit.SoundGroup;
import org.bukkit.World;
import org.bukkit.block.Biome;
import org.bukkit.block.Block;
import org.bukkit.block.BlockFace;
import org.bukkit.block.BlockState;
import org.bukkit.block.PistonMoveReaction;
import org.bukkit.block.data.BlockData;
import org.bukkit.entity.Entity;
import org.bukkit.entity.Player;
import org.bukkit.inventory.ItemStack;
import org.bukkit.metadata.MetadataValue;
import org.bukkit.plugin.Plugin;
import org.bukkit.util.BoundingBox;
import org.bukkit.util.RayTraceResult;
import org.bukkit.util.Vector;
import org.bukkit.util.VoxelShape;
import org.jspecify.annotations.Nullable;

/** A block position whose type is read from and written to Rust, air when Rust is late. */
@SuppressWarnings({"deprecation", "removal"})
public final class MagnetiteBlock extends AbstractBlock {

    private final MagnetiteWorld world;
    private final int x;
    private final int y;
    private final int z;
    private int forced = -1;

    /** Creates a block handle. */
    public MagnetiteBlock(MagnetiteWorld world, int x, int y, int z) {
        this.world = world;
        this.x = x;
        this.y = y;
        this.z = z;
    }

    /** Creates a handle that reports a block state that is about to be placed. */
    public static MagnetiteBlock pending(MagnetiteWorld world, int x, int y, int z, int state) {
        MagnetiteBlock block = new MagnetiteBlock(world, x, y, z);
        block.forced = state;
        return block;
    }

    @Override
    public int getX() {
        return x;
    }

    @Override
    public int getY() {
        return y;
    }

    @Override
    public int getZ() {
        return z;
    }

    @Override
    public World getWorld() {
        return world;
    }

    @Override
    public Location getLocation() {
        return new Location(world, x, y, z);
    }

    @Override
    public @Nullable Location getLocation(@Nullable Location loc) {
        if (loc != null) {
            loc.setWorld(world);
            loc.setX(x);
            loc.setY(y);
            loc.setZ(z);
            loc.setYaw(0);
            loc.setPitch(0);
        }
        return loc;
    }

    @Override
    public Material getType() {
        return forced >= 0 ? GameData.get().blockMaterial(forced) : world.blockType(x, y, z);
    }

    @Override
    public void setType(Material type) {
        setType(type, true);
    }

    @Override
    public void setType(Material type, boolean applyPhysics) {
        world.setBlockType(x, y, z, Objects.requireNonNull(type, "type"), applyPhysics);
    }

    @Override
    public BlockData getBlockData() {
        int id = forced >= 0 ? forced : world.blockStates(new int[] {x, y, z})[0];
        BlockData data = StateBlockData.ofState(id);
        return data != null ? data : MaterialBlockData.of(getType());
    }

    @Override
    public void setBlockData(BlockData data) {
        setBlockData(data, true);
    }

    // Like CraftBlock, the legacy data value of the flattening table.
    @Override
    @SuppressWarnings("deprecation")
    public byte getData() {
        return LegacyData.rawData(getBlockData());
    }

    @Override
    public void setBlockData(BlockData data, boolean applyPhysics) {
        world.setBlockState(x, y, z, StateBlockData.stateOf(Objects.requireNonNull(data, "data")), applyPhysics);
    }

    int rustWorld() {
        return world.rustId();
    }

    @Override
    public BlockState getState() {
        return MagnetiteBlockState.of(this);
    }

    @Override
    public BlockState getState(boolean useSnapshot) {
        return MagnetiteBlockState.of(this);
    }

    @Override
    public Collection<ItemStack> getDrops() {
        return getDrops(null, null);
    }

    @Override
    public Collection<ItemStack> getDrops(ItemStack tool) {
        return getDrops(tool, null);
    }

    @Override
    public Collection<ItemStack> getDrops(
            @Nullable ItemStack tool, @Nullable Entity entity) {
        // Like Paper, a given tool must be right for the block, no tool rolls the loot as is.
        if (tool != null) {
            int state = stateId();
            if (state >= 0 && !LevelCalls.preferredTool(state, tool)) {
                return new ArrayList<>();
            }
        }
        byte[] item = ItemCodec.encode(tool);
        HostCall.Result r = HostCall.call(
                HostCall.BLOCK_DROPS, world.rustId(),
                new Wire.Writer().i32(x).i32(y).i32(z).bytes(item).toBytes());
        List<ItemStack> out = new ArrayList<>();
        if (r.ok()) {
            Wire.Reader in = r.reader();
            int n = in.i32();
            for (int i = 0; i < n; i++) {
                ItemStack stack = ItemCodec.decode(in.bytes());
                if (stack != null) {
                    out.add(stack);
                }
            }
        }
        return out;
    }

    @Override
    public boolean breakNaturally() {
        return breakNaturally(null, true, true, true);
    }

    @Override
    public boolean breakNaturally(ItemStack tool) {
        return breakNaturally(tool, true, true, true);
    }

    @Override
    public boolean breakNaturally(boolean triggerEffect, boolean dropExperience) {
        return breakNaturally(null, triggerEffect, dropExperience, true);
    }

    @Override
    public boolean breakNaturally(ItemStack tool, boolean triggerEffect, boolean dropExperience) {
        return breakNaturally(tool, triggerEffect, dropExperience, true);
    }

    @Override
    public boolean breakNaturally(@Nullable ItemStack tool, boolean triggerEffect,
            boolean dropExperience, boolean forceEffect) {
        if (isEmpty()) {
            return false;
        }
        byte[] item = ItemCodec.encode(tool);
        return HostCall.call(HostCall.BLOCK_BREAK, world.rustId(),
                new Wire.Writer().i32(x).i32(y).i32(z).bytes(item).i32(1).toBytes()).ok();
    }

    @Override
    public boolean isEmpty() {
        return getType().isAir();
    }

    @Override
    public boolean isLiquid() {
        return (flags() & GameData.FLUID) != 0;
    }

    @Override
    public boolean isSolid() {
        return getType().isSolid();
    }

    @Override
    public boolean isPassable() {
        return !getType().isSolid();
    }

    @Override
    public boolean isReplaceable() {
        return (flags() & GameData.REPLACEABLE) != 0;
    }

    // Flag bits of the block type, zero when unknown.
    private int flags() {
        return Math.max(0, GameData.get().blockFlags(getType().getKey()));
    }

    // Shapes, sounds and names, from the block state.

    private int stateId() {
        return forced >= 0 ? forced : world.blockStates(new int[] {x, y, z})[0];
    }

    @Override
    public VoxelShape getCollisionShape() {
        int state = stateId();
        return state < 0 ? BlockSounds.shape(0) : BlockSounds.shape(state);
    }

    // The union of the collision boxes in world space, a point box for blocks without any.
    @Override
    public BoundingBox getBoundingBox() {
        BoundingBox out = null;
        for (BoundingBox box : getCollisionShape().getBoundingBoxes()) {
            BoundingBox placed = box.clone().shift(x, y, z);
            out = out == null ? placed : out.union(placed);
        }
        return out != null ? out : new BoundingBox(x, y, z, x, y, z);
    }

    @Override
    public boolean isCollidable() {
        return !getCollisionShape().getBoundingBoxes().isEmpty();
    }

    @Override
    public String translationKey() {
        return getType().translationKey();
    }

    @Override
    public String getTranslationKey() {
        return translationKey();
    }

    @Override
    public @Nullable RayTraceResult rayTrace(Location start, Vector direction,
            double maxDistance, FluidCollisionMode fluidCollisionMode) {
        RayTraceResult hit = RayTracer.blocks(world, start.toVector(), direction, maxDistance,
                fluidCollisionMode, false, b -> b.getX() == x && b.getY() == y && b.getZ() == z);
        return hit != null && hit.getHitBlock() != null && hit.getHitBlock().equals(this) ? hit : null;
    }

    // Light and biome, read from Rust on each call.

    // The sky darkening, sky light and block light here, zeros when Rust cannot answer.
    private int[] light() {
        int[] light = WorldData.light(world, x, y, z);
        return light != null ? light : new int[3];
    }

    // Like vanilla getMaxLocalRawBrightness, sky light dimmed by the time and weather.
    @Override
    public byte getLightLevel() {
        int[] light = light();
        return (byte) Math.max(light[2], light[1] - light[0]);
    }

    @Override
    public byte getLightFromSky() {
        return (byte) light()[1];
    }

    @Override
    public byte getLightFromBlocks() {
        return (byte) light()[2];
    }

    @Override
    public Biome getBiome() {
        return world.getBiome(x, y, z);
    }

    @Override
    public void setBiome(Biome bio) {
        world.setBiome(x, y, z, bio);
    }

    // Redstone power, read through Rust like the CraftBlock checks.

    private int[] power(BlockFace face) {
        return LevelCalls.power(world, x, y, z, LevelCalls.face(face));
    }

    @Override
    public boolean isBlockPowered() {
        return power(BlockFace.SELF)[0] != 0;
    }

    @Override
    public boolean isBlockIndirectlyPowered() {
        return power(BlockFace.SELF)[1] != 0;
    }

    @Override
    public boolean isBlockFacePowered(BlockFace face) {
        return LevelCalls.face(face) >= 0 && LevelCalls.face(face) < 6 && power(face)[2] != 0;
    }

    @Override
    public boolean isBlockFaceIndirectlyPowered(BlockFace face) {
        return LevelCalls.face(face) >= 0 && LevelCalls.face(face) < 6 && power(face)[3] != 0;
    }

    @Override
    public int getBlockPower(BlockFace face) {
        return LevelCalls.face(face) < 0 ? 0 : power(face)[4];
    }

    // Breaking, placing and tools.

    @Override
    public float getBreakSpeed(Player player) {
        if (player == null) {
            throw new IllegalArgumentException("player cannot be null");
        }
        return LevelCalls.breakSpeed(world, x, y, z, player.getEntityId());
    }

    @Override
    public boolean canPlace(BlockData data) {
        if (data == null) {
            throw new IllegalArgumentException("Data cannot be null");
        }
        return LevelCalls.canPlace(world, x, y, z, StateBlockData.stateOf(data));
    }

    @Override
    public boolean isPreferredTool(ItemStack tool) {
        if (tool == null) {
            throw new IllegalArgumentException("tool must not be null");
        }
        int state = stateId();
        return state >= 0 && LevelCalls.preferredTool(state, tool);
    }

    // Like Paper, a tool is valid when the block drops something with it.
    @Override
    public boolean isValidTool(ItemStack tool) {
        return !getDrops(tool).isEmpty();
    }

    @Override
    public boolean isSuffocating() {
        int state = stateId();
        return state >= 0 && LevelCalls.suffocating(state);
    }

    @Override
    public boolean isBuildable() {
        return isSolid();
    }

    // Like Paper, a block burns when lava can set it alight.
    @Override
    public boolean isBurnable() {
        LevelCalls.Facts f = LevelCalls.facts(getType().getKey());
        return f != null && f.has(LevelCalls.FLAMMABLE);
    }

    @Override
    public PistonMoveReaction getPistonMoveReaction() {
        LevelCalls.Facts f = LevelCalls.facts(getType().getKey());
        PistonMoveReaction r = f == null ? null
                : PistonMoveReaction.getById(f.push());
        return r != null ? r : PistonMoveReaction.MOVE;
    }

    @Override
    public boolean applyBoneMeal(BlockFace face) {
        int f = LevelCalls.face(face);
        if (f < 0 || f > 5) {
            throw new IllegalArgumentException("Bone meal needs a block face, not " + face);
        }
        return LevelCalls.act(world, LevelCalls.ACT_BONE_MEAL, x, y, z, f);
    }

    @Override
    public void tick() {
        LevelCalls.act(world, LevelCalls.ACT_TICK, x, y, z, 1);
    }

    @Override
    public void randomTick() {
        LevelCalls.act(world, LevelCalls.ACT_RANDOM_TICK, x, y, z, 1);
    }

    @Override
    public void fluidTick() {
        LevelCalls.act(world, LevelCalls.ACT_FLUID_TICK, x, y, z, 1);
    }

    // Climate of the biome here, the zoomed biome like CraftBlock.

    @Override
    public double getTemperature() {
        double[] c = LevelCalls.climate(world, x, y, z, true);
        return c == null ? 0.8 : c[1];
    }

    @Override
    public double getHumidity() {
        return world.getHumidity(x, y, z);
    }

    @Override
    public Biome getComputedBiome() {
        return world.getComputedBiome(x, y, z);
    }

    @Override
    public BlockSoundGroup getSoundGroup() {
        SoundGroup g = getBlockSoundGroup();
        return new BlockSoundGroup() {
            @Override
            public Sound getBreakSound() {
                return g.getBreakSound();
            }

            @Override
            public Sound getStepSound() {
                return g.getStepSound();
            }

            @Override
            public Sound getPlaceSound() {
                return g.getPlaceSound();
            }

            @Override
            public Sound getHitSound() {
                return g.getHitSound();
            }

            @Override
            public Sound getFallSound() {
                return g.getFallSound();
            }
        };
    }

    @Override
    public SoundGroup getBlockSoundGroup() {
        return getBlockData().getSoundGroup();
    }

    // Metadata, kept per world like CraftBukkit's block metadata store.

    @Override
    public void setMetadata(String metadataKey, MetadataValue newMetadataValue) {
        world.blockMetadata().setMetadata(this, metadataKey, newMetadataValue);
    }

    @Override
    public List<MetadataValue> getMetadata(String metadataKey) {
        return world.blockMetadata().getMetadata(this, metadataKey);
    }

    @Override
    public boolean hasMetadata(String metadataKey) {
        return world.blockMetadata().hasMetadata(this, metadataKey);
    }

    @Override
    public void removeMetadata(String metadataKey, Plugin owningPlugin) {
        world.blockMetadata().removeMetadata(this, metadataKey, owningPlugin);
    }

    @Override
    public Chunk getChunk() {
        return world.getChunkAt(x >> 4, z >> 4);
    }

    @Override
    public Block getRelative(int modX, int modY, int modZ) {
        return new MagnetiteBlock(world, x + modX, y + modY, z + modZ);
    }

    @Override
    public Block getRelative(BlockFace face) {
        return getRelative(face, 1);
    }

    @Override
    public Block getRelative(BlockFace face, int distance) {
        return getRelative(face.getModX() * distance, face.getModY() * distance, face.getModZ() * distance);
    }

    @Override
    public @Nullable BlockFace getFace(Block block) {
        for (BlockFace face : BlockFace.values()) {
            if (x + face.getModX() == block.getX() && y + face.getModY() == block.getY()
                    && z + face.getModZ() == block.getZ()) {
                return face;
            }
        }
        return null;
    }

    @Override
    public boolean equals(Object obj) {
        return obj instanceof MagnetiteBlock other && other.world == world && other.x == x && other.y == y
                && other.z == z;
    }

    @Override
    public int hashCode() {
        return Objects.hash(world, x, y, z);
    }

    @Override
    public String toString() {
        return "MagnetiteBlock{x=" + x + ", y=" + y + ", z=" + z + "}";
    }
}
