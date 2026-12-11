package dev.magnetite.bridge.server;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import org.bukkit.ServerTickManager;
import org.bukkit.entity.Entity;
import org.bukkit.entity.Player;

/** The tick rate manager like CraftServerTickManager, reading live and applying at next sync. */
public final class MagnetiteTickManager implements ServerTickManager {

    private static final int GET = 0;
    private static final int SET = 1;
    private static final int RATE = 0;
    private static final int FROZEN = 1;
    private static final int STEP = 2;
    private static final int STOP_STEP = 3;
    private static final int SPRINT = 4;
    private static final int STOP_SPRINT = 5;

    /** Creates the manager over the tick state that Rust holds. */
    public MagnetiteTickManager() {
    }

    // Rate bits, frozen, steps left, whether game elements run, sprinting.
    private volatile long[] last = {Float.floatToIntBits(20), 0, 0, 1, 0};

    private long[] state() {
        HostCall.Result r = HostCall.call(HostCall.SERVER, 0, new Wire.Writer().i32(GET).toBytes());
        if (r.ok()) {
            Wire.Reader in = r.reader();
            long[] s = new long[5];
            for (int i = 0; i < s.length; i++) {
                s[i] = in.i64();
            }
            last = s;
            return s;
        }
        return last;
    }

    private static void set(int field, long value) {
        HostCall.call(HostCall.SERVER, 0, new Wire.Writer().i32(SET).i32(field).i64(value).toBytes());
    }

    @Override
    public boolean isRunningNormally() {
        return state()[3] != 0;
    }

    @Override
    public boolean isStepping() {
        return state()[2] > 0;
    }

    @Override
    public boolean isSprinting() {
        return state()[4] != 0;
    }

    @Override
    public boolean isFrozen() {
        return state()[1] != 0;
    }

    @Override
    public float getTickRate() {
        return Float.intBitsToFloat((int) state()[0]);
    }

    @Override
    public void setTickRate(float tick) {
        if (tick < 1.0F || tick > 10000.0F) {
            throw new IllegalArgumentException("The tick rate must not be less than 1.0 or greater than 10000.0");
        }
        set(RATE, Float.floatToIntBits(tick));
    }

    @Override
    public void setFrozen(boolean frozen) {
        set(FROZEN, frozen ? 1 : 0);
    }

    @Override
    public boolean stepGameIfFrozen(int ticks) {
        // Like ServerTickRateManager stepGameIfPaused, stepping needs a frozen game.
        if (!isFrozen()) {
            return false;
        }
        set(STEP, ticks);
        return true;
    }

    @Override
    public boolean stopStepping() {
        if (!isStepping()) {
            return false;
        }
        set(STOP_STEP, 0);
        return true;
    }

    @Override
    public boolean requestGameToSprint(int ticks) {
        boolean interrupted = isSprinting();
        set(SPRINT, ticks);
        return interrupted;
    }

    @Override
    public boolean stopSprinting() {
        if (!isSprinting()) {
            return false;
        }
        set(STOP_SPRINT, 0);
        return true;
    }

    @Override
    public boolean isFrozen(Entity entity) {
        // Like isEntityFrozen, players and what carries a player keep moving.
        if (isRunningNormally() || entity instanceof Player) {
            return false;
        }
        for (Entity passenger : entity.getPassengers()) {
            if (passenger instanceof Player) {
                return false;
            }
        }
        return true;
    }

    @Override
    public int getFrozenTicksToRun() {
        return (int) state()[2];
    }
}
