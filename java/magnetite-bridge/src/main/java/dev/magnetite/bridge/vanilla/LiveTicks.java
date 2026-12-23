package dev.magnetite.bridge.vanilla;

import net.minecraft.core.BlockPos;
import net.minecraft.world.level.levelgen.structure.BoundingBox;
import net.minecraft.world.ticks.LevelTicks;
import net.minecraft.world.ticks.ScheduledTick;

/** Hands scheduled ticks to Rust and asks it for them. */
final class LiveTicks<T> extends LevelTicks<T> {

    /** Schedules a tick of a type with a delay. */
    interface Target<T> {

        /** Schedules the tick. */
        void schedule(BlockPos pos, T type, int delay, int priority);

        /** Tells whether a tick of the type waits at a block. */
        boolean waits(BlockPos pos, T type);
    }

    private final WorldLevel level;
    private final Target<T> target;

    LiveTicks(WorldLevel level, Target<T> target) {
        super(key -> true);
        this.level = level;
        this.target = target;
    }

    @Override
    public void schedule(ScheduledTick<T> tick) {
        long delay = Math.clamp(tick.triggerTick() - level.getGameTime(), 0, Integer.MAX_VALUE);
        target.schedule(tick.pos(), tick.type(), (int) delay, tick.priority().getValue());
    }

    @Override
    public boolean hasScheduledTick(BlockPos pos, T type) {
        return target.waits(pos, type);
    }

    @Override
    public boolean willTickThisTick(BlockPos pos, T type) {
        return false;
    }

    @Override
    public void clearArea(BoundingBox area) {
        // Rust keeps the ticks.
    }
}
