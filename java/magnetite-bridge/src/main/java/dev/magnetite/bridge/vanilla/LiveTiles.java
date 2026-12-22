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

/** The Minecraft block entities plugins hold and the way of their changes back to Rust. */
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
    synchronized @Nullable BlockEntity get(BlockPos pos) {
        BlockPos before = last;
        if (before != null) {
            flush(before);
        }
        flush(pos);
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

    /** Puts the data of a block entity a plugin made on its block. */
    synchronized void put(BlockEntity made) {
        BlockPos pos = made.getBlockPos().immutable();
        made.setLevel(level);
        String kind = String.valueOf(BuiltInRegistries.BLOCK_ENTITY_TYPE.getKey(made.getType()));
        lend(pos, new Loan(made, kind, new byte[0], new CompoundTag()));
        flush(pos);
    }

    /** Writes what a plugin changed in a block entity. */
    synchronized void flush(BlockPos pos) {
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

    /** Writes the changes to a block entity whose block goes and lets it go. */
    synchronized void gone(BlockPos pos) {
        flush(pos);
        loans.remove(pos);
    }

    // Writes every change of the last tick.
    private synchronized void settle() {
        List.copyOf(loans.keySet()).forEach(this::flush);
        loans.clear();
        last = null;
    }

    private CompoundTag save(BlockEntity entity) {
        return entity.saveWithoutMetadata(level.registryAccess());
    }
}
