package dev.magnetite.bridge.world;

import static java.lang.foreign.ValueLayout.JAVA_INT;
import static java.lang.foreign.ValueLayout.JAVA_LONG;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import java.lang.foreign.Arena;
import java.lang.foreign.FunctionDescriptor;
import java.lang.foreign.Linker;
import java.lang.invoke.MethodHandles;
import java.util.Random;
import java.util.function.LongFunction;
import org.bukkit.NamespacedKey;
import org.jspecify.annotations.Nullable;

/** The random of a loot event context, every draw goes to the random the roll uses, like RandomWrapper in Paper. */
public final class LootRandom extends Random {

    private static final long serialVersionUID = 1L;

    static final int BOUNDED = 0;
    static final int FLOAT = 1;
    static final int BOOL = 2;
    static final int INT = 3;
    static final int LONG = 4;
    static final int DOUBLE = 5;
    static final int GAUSSIAN = 6;
    static final int SEED = 7;

    private final transient @Nullable Random plugin;
    private final transient @Nullable NamespacedKey table;
    private final transient int fill;
    // Serves the draws once the roll is over and Rust no longer keeps its random.
    private transient @Nullable Random spare;

    /** Draws from the random a plugin put in its context. */
    LootRandom(Random plugin) {
        this.plugin = plugin;
        this.table = null;
        this.fill = 0;
    }

    /** Draws from the random of a running container fill, or from the one of the table for zero. */
    public LootRandom(NamespacedKey table, int fill) {
        this.plugin = null;
        this.table = table;
        this.fill = fill;
    }

    private long draw(int kind, long arg) {
        Random own = plugin;
        NamespacedKey key = table;
        if (own != null) {
            return of(own, kind, arg);
        }
        // The constructor of Random sets a seed before the fields are in place.
        if (key == null) {
            return 0;
        }
        Random kept = spare;
        if (kept != null) {
            return of(kept, kind, arg);
        }
        HostCall.Result r = HostCall.call(HostCall.LOOT, 0, new Wire.Writer().text(key.toString())
                .i32(KeyLootTable.DRAW).i32(fill).i32(kind).i64(arg).toBytes());
        if (r.ok()) {
            return r.reader().i64();
        }
        kept = new Random();
        spare = kept;
        return of(kept, kind, arg);
    }

    // One draw of a random in the form both sides use.
    private static long of(Random r, int kind, long arg) {
        return switch (kind) {
            case BOUNDED -> r.nextInt((int) arg);
            case FLOAT -> Float.floatToRawIntBits(r.nextFloat());
            case BOOL -> r.nextBoolean() ? 1 : 0;
            case INT -> r.nextInt();
            case LONG -> r.nextLong();
            case DOUBLE -> Double.doubleToRawLongBits(r.nextDouble());
            case GAUSSIAN -> Double.doubleToRawLongBits(r.nextGaussian());
            case SEED -> {
                r.setSeed(arg);
                yield 0;
            }
            default -> throw new IllegalArgumentException("unknown draw " + kind);
        };
    }

    @Override
    public void setSeed(long seed) {
        draw(SEED, seed);
    }

    @Override
    public int nextInt() {
        return (int) draw(INT, 0);
    }

    @Override
    public int nextInt(int bound) {
        if (bound <= 0) {
            throw new IllegalArgumentException("Bound must be positive");
        }
        return (int) draw(BOUNDED, bound);
    }

    @Override
    public int nextInt(int origin, int bound) {
        if (origin >= bound) {
            throw new IllegalArgumentException("bound - origin is non positive");
        }
        return origin + nextInt(bound - origin);
    }

    @Override
    public long nextLong() {
        return draw(LONG, 0);
    }

    @Override
    public boolean nextBoolean() {
        return draw(BOOL, 0) != 0;
    }

    @Override
    public float nextFloat() {
        return Float.intBitsToFloat((int) draw(FLOAT, 0));
    }

    @Override
    public double nextDouble() {
        return Double.longBitsToDouble(draw(DOUBLE, 0));
    }

    @Override
    public double nextGaussian() {
        return Double.longBitsToDouble(draw(GAUSSIAN, 0));
    }

    // The plugin random of the roll running on a thread, with what it threw.
    private static final class Roll {
        private final Random random;
        private @Nullable Throwable thrown;

        private Roll(Random random) {
            this.random = random;
        }
    }

    private static final ThreadLocal<@Nullable Roll> ROLL = new ThreadLocal<>();

    // The address of the stub Rust draws through, made on the first roll with a plugin random.
    private static final class Stub {
        private static final long ADDRESS = make();

        @SuppressWarnings("restricted")
        private static long make() {
            try {
                FunctionDescriptor descriptor = FunctionDescriptor.of(JAVA_LONG, JAVA_INT, JAVA_INT);
                return Linker.nativeLinker().upcallStub(MethodHandles.lookup().findStatic(LootRandom.class, "upcall",
                        descriptor.toMethodType()), descriptor, Arena.global()).address();
            } catch (ReflectiveOperationException e) {
                throw new IllegalStateException("Could not make the loot random upcall", e);
            }
        }
    }

    /** Answers one draw of the roll running on this thread, the upcall Rust makes. */
    static long upcall(int kind, int bound) {
        Roll roll = ROLL.get();
        if (roll != null && roll.thrown == null) {
            try {
                return of(roll.random, kind, bound);
            } catch (Throwable t) {
                // Nothing may leave an upcall, the roll ends on zeros and throws this afterwards.
                roll.thrown = t;
            }
        }
        return 0;
    }

    /** Makes a host call whose draws a plugin random answers, with zero for the stub address without one. */
    static HostCall.Result rolling(@Nullable Random random, LongFunction<HostCall.Result> call) {
        if (random == null) {
            return call.apply(0);
        }
        Roll before = ROLL.get();
        Roll now = new Roll(random);
        ROLL.set(now);
        HostCall.Result result;
        try {
            result = call.apply(Stub.ADDRESS);
        } finally {
            if (before == null) {
                ROLL.remove();
            } else {
                ROLL.set(before);
            }
        }
        Throwable thrown = now.thrown;
        if (thrown instanceof RuntimeException e) {
            throw e;
        }
        if (thrown instanceof Error e) {
            throw e;
        }
        return result;
    }
}
