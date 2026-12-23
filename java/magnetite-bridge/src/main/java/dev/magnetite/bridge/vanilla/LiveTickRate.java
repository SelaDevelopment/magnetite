package dev.magnetite.bridge.vanilla;

import net.minecraft.commands.CommandSourceStack;
import net.minecraft.server.ServerTickRateManager;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.world.entity.Entity;
import org.bukkit.Bukkit;
import org.bukkit.ServerTickManager;

/** The tick rate Rust runs the server with. */
public final class LiveTickRate extends ServerTickRateManager {

    private static final float MILLIS = 1000;
    private static final long NANOS = 1_000_000_000L;

    // Never runs.
    private LiveTickRate() {
        super(null);
        throw new IllegalStateException();
    }

    /** Makes the tick rate. */
    public static LiveTickRate make() {
        return Players.allocate(LiveTickRate.class);
    }

    private static ServerTickManager ticks() {
        return Bukkit.getServerTickManager();
    }

    @Override
    public float tickrate() {
        return ticks().getTickRate();
    }

    @Override
    public float millisecondsPerTick() {
        return MILLIS / tickrate();
    }

    @Override
    public long nanosecondsPerTick() {
        return (long) (NANOS / (double) tickrate());
    }

    @Override
    public void setTickRate(float rate) {
        ticks().setTickRate(rate);
    }

    @Override
    public boolean runsNormally() {
        return ticks().isRunningNormally();
    }

    @Override
    public boolean isSteppingForward() {
        return ticks().isStepping();
    }

    @Override
    public boolean isSprinting() {
        return ticks().isSprinting();
    }

    @Override
    public boolean isFrozen() {
        return ticks().isFrozen();
    }

    @Override
    public void setFrozen(boolean frozen) {
        ticks().setFrozen(frozen);
    }

    @Override
    public int frozenTicksToRun() {
        return ticks().getFrozenTicksToRun();
    }

    @Override
    public void setFrozenTicksToRun(int count) {
        ticks().stepGameIfFrozen(count);
    }

    @Override
    public boolean stepGameIfPaused(int count) {
        return ticks().stepGameIfFrozen(count);
    }

    @Override
    public boolean stopStepping() {
        return ticks().stopStepping();
    }

    @Override
    public boolean stopSprinting(CommandSourceStack source) {
        return ticks().stopSprinting();
    }

    @Override
    public boolean requestGameToSprint(int count) {
        return ticks().requestGameToSprint(count);
    }

    @Override
    public boolean isEntityFrozen(Entity entity) {
        return ticks().isFrozen(LiveEntity.bukkit(entity));
    }

    @Override
    public void tick() {
        // Rust counts the ticks.
    }

    @Override
    public boolean checkShouldSprintThisTick() {
        return isSprinting();
    }

    @Override
    public void endTickWork() {
        // Rust counts the ticks.
    }

    @Override
    public void updateJoiningPlayer(ServerPlayer player) {
        // Rust tells players that join.
    }
}
