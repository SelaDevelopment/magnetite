package dev.magnetite.bridge.vanilla;

import dev.magnetite.bridge.ServerThread;
import dev.magnetite.bridge.world.LevelAccess;
import java.util.Arrays;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.resources.Identifier;
import net.minecraft.util.ProblemReporter;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.entity.BlockEntityType;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.storage.TagValueInput;
import org.jspecify.annotations.Nullable;

/** The Minecraft block entities plugins hold and the way of their changes back to Rust. Used on the Server thread. */
final class LiveTiles {

    /** A block entity a plugin got with the data Rust gave and the data it had then. */
    private record Loan(BlockEntity entity, String kind, byte[] given, CompoundTag start) {
    }

    private final WorldLevel level;
    private final Map<BlockPos, Loan> loans = new HashMap<>();
    private @Nullable BlockPos last;

    LiveTiles(WorldLevel level) {
        this.level = level;
    }

    /** Returns the block entity of a block. */
    @Nullable BlockEntity get(BlockPos pos) {
        return ServerThread.ask(() -> read(pos));
    }

    /** Puts the data of a block entity a plugin made on its block. */
    void put(BlockEntity made) {
        ServerThread.run(() -> write(made));
    }

    /** Writes what a plugin changed in a block entity. */
    void flush(BlockPos pos) {
        ServerThread.run(() -> save(pos));
    }

    /** Lets a block entity go and starts its block with a new one. */
    void clear(BlockPos pos) {
        ServerThread.run(() -> reset(pos));
    }

    /** Writes the changes to a block entity whose block goes and lets it go. */
    void gone(BlockPos pos) {
        ServerThread.run(() -> release(pos));
    }

    private @Nullable BlockEntity read(BlockPos pos) {
        BlockPos before = last;
        if (before != null) {
            save(before);
        }
        save(pos);
        LevelAccess.Tile tile = LevelAccess.tile(level.getWorld(), pos.getX(), pos.getY(), pos.getZ());
        if (tile == null) {
            loans.remove(pos);
            return null;
        }
        Loan known = loans.get(pos);
        if (known != null && known.kind.equals(tile.kind()) && Arrays.equals(known.given, tile.data())) {
            return known.entity;
        }
        BlockEntityType<?> type = BuiltInRegistries.BLOCK_ENTITY_TYPE.getValue(Identifier.parse(tile.kind()));
        BlockState state = level.getBlockState(pos);
        if (type == null || !type.isValid(state)) {
            return null;
        }
        BlockPos at = pos.immutable();
        BlockEntity made = type.create(at, state);
        made.setLevel(level);
        made.loadWithComponents(TagValueInput.create(ProblemReporter.DISCARDING, level.registryAccess(),
                Tags.read(tile.data())));
        lend(at, new Loan(made, tile.kind(), tile.data(), save(made)));
        return made;
    }

    private void lend(BlockPos pos, Loan loan) {
        if (loans.isEmpty()) {
            ServerThread.later(this::settle);
        }
        loans.put(pos, loan);
        last = pos;
    }

    private void write(BlockEntity made) {
        BlockPos pos = made.getBlockPos().immutable();
        made.setLevel(level);
        String kind = String.valueOf(BuiltInRegistries.BLOCK_ENTITY_TYPE.getKey(made.getType()));
        lend(pos, new Loan(made, kind, new byte[0], new CompoundTag()));
        save(pos);
    }

    private void save(BlockPos pos) {
        Loan loan = loans.get(pos);
        if (loan == null) {
            return;
        }
        CompoundTag now = save(loan.entity);
        if (now.equals(loan.start)) {
            return;
        }
        LevelAccess.setTile(level.getWorld(),
                new LevelAccess.Tile(pos.getX(), pos.getY(), pos.getZ(), loan.kind, Tags.write(now)));
        LevelAccess.Tile written = LevelAccess.tile(level.getWorld(), pos.getX(), pos.getY(), pos.getZ());
        loans.put(pos, new Loan(loan.entity, loan.kind, written == null ? new byte[0] : written.data(), now));
    }

    /** Lets the block entities of a section go. */
    void gone(int chunkX, int chunkZ, int minY) {
        for (BlockPos pos : List.copyOf(loans.keySet())) {
            if (pos.getX() >> 4 == chunkX && pos.getZ() >> 4 == chunkZ && pos.getY() >> 4 == minY >> 4) {
                release(pos);
            }
        }
    }

    private void reset(BlockPos pos) {
        release(pos);
        LevelAccess.Tile tile = LevelAccess.tile(level.getWorld(), pos.getX(), pos.getY(), pos.getZ());
        if (tile != null) {
            LevelAccess.clearTile(level.getWorld(), tile);
        }
    }

    private void release(BlockPos pos) {
        save(pos);
        loans.remove(pos);
    }

    // Writes every change of the last tick.
    private void settle() {
        List.copyOf(loans.keySet()).forEach(this::save);
        loans.clear();
        last = null;
    }

    private CompoundTag save(BlockEntity entity) {
        return entity.saveWithoutMetadata(level.registryAccess());
    }
}
