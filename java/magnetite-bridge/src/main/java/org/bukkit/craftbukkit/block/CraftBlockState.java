// Magnetite class under the CraftBukkit name plugins look up. Not Paper or Mojang code.
package org.bukkit.craftbukkit.block;

import dev.magnetite.bridge.vanilla.Blocks;
import java.util.Collection;
import java.util.List;
import net.minecraft.core.BlockPos;
import org.bukkit.Chunk;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.World;
import org.bukkit.block.Block;
import org.bukkit.block.BlockState;
import org.bukkit.block.data.BlockData;
import org.bukkit.entity.Entity;
import org.bukkit.inventory.ItemStack;
import org.bukkit.material.MaterialData;
import org.bukkit.metadata.MetadataValue;
import org.bukkit.plugin.Plugin;
import org.jspecify.annotations.Nullable;

/** A block snapshot under its CraftBukkit name. */
@SuppressWarnings({"deprecation", "removal"})
public class CraftBlockState implements BlockState {

    private static final int UPDATE_ALL = 3;

    private final BlockState shown;
    private int flags;

    /** Makes a snapshot with the update flags its change had. */
    public CraftBlockState(BlockState shown, int flags) {
        this.shown = shown;
        this.flags = flags;
    }

    /** Makes a snapshot of a place that shows another state. */
    protected CraftBlockState(World world, BlockPos position,
            net.minecraft.world.level.block.state.BlockState state) {
        this(changed(world, position, state), UPDATE_ALL);
    }

    private static BlockState changed(World world, BlockPos position,
            net.minecraft.world.level.block.state.BlockState state) {
        BlockState made = world.getBlockAt(position.getX(), position.getY(), position.getZ()).getState();
        made.setBlockData(Blocks.data(state));
        return made;
    }

    /** Returns the position. */
    public BlockPos getPosition() {
        return new BlockPos(getX(), getY(), getZ());
    }

    /** Returns the Minecraft block state. */
    public net.minecraft.world.level.block.state.BlockState getHandle() {
        return Blocks.state(getBlockData());
    }

    /** Sets the Minecraft block state. */
    public void setBlock(net.minecraft.world.level.block.state.BlockState state) {
        setBlockData(Blocks.data(state));
    }

    /** Returns the update flags of the change. */
    public int getFlags() {
        return flags;
    }

    /** Sets the update flags of the change. */
    public void setFlags(int flags) {
        this.flags = flags;
    }

    @Override
    public Block getBlock() {
        return shown.getBlock();
    }

    @Override
    public MaterialData getData() {
        return shown.getData();
    }

    @Override
    public BlockData getBlockData() {
        return shown.getBlockData();
    }

    @Override
    public CraftBlockState copy() {
        return new CraftBlockState(shown.copy(), flags);
    }

    @Override
    public BlockState copy(Location location) {
        return new CraftBlockState(shown.copy(location), flags);
    }

    @Override
    public Material getType() {
        return shown.getType();
    }

    @Override
    public byte getLightLevel() {
        return shown.getLightLevel();
    }

    @Override
    public World getWorld() {
        return shown.getWorld();
    }

    @Override
    public int getX() {
        return shown.getX();
    }

    @Override
    public int getY() {
        return shown.getY();
    }

    @Override
    public int getZ() {
        return shown.getZ();
    }

    @Override
    public Location getLocation() {
        return shown.getLocation();
    }

    @Override
    public @Nullable Location getLocation(@Nullable Location into) {
        return shown.getLocation(into);
    }

    @Override
    public Chunk getChunk() {
        return shown.getChunk();
    }

    @Override
    public void setData(MaterialData data) {
        shown.setData(data);
    }

    @Override
    public void setBlockData(BlockData data) {
        shown.setBlockData(data);
    }

    @Override
    public void setType(Material type) {
        shown.setType(type);
    }

    @Override
    public boolean update() {
        return shown.update();
    }

    @Override
    public boolean update(boolean force) {
        return shown.update(force);
    }

    @Override
    public boolean update(boolean force, boolean physics) {
        return shown.update(force, physics);
    }

    @Override
    public byte getRawData() {
        return shown.getRawData();
    }

    @Override
    public void setRawData(byte data) {
        shown.setRawData(data);
    }

    @Override
    public boolean isPlaced() {
        return shown.isPlaced();
    }

    @Override
    public boolean isCollidable() {
        return shown.isCollidable();
    }

    @Override
    public boolean isSuffocating() {
        return shown.isSuffocating();
    }

    @Override
    public Collection<ItemStack> getDrops(@Nullable ItemStack tool, @Nullable Entity entity) {
        return shown.getDrops(tool, entity);
    }

    @Override
    public void setMetadata(String key, MetadataValue value) {
        shown.setMetadata(key, value);
    }

    @Override
    public List<MetadataValue> getMetadata(String key) {
        return shown.getMetadata(key);
    }

    @Override
    public boolean hasMetadata(String key) {
        return shown.hasMetadata(key);
    }

    @Override
    public void removeMetadata(String key, Plugin plugin) {
        shown.removeMetadata(key, plugin);
    }
}
