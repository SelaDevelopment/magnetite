package dev.magnetite.bridge.vanilla;

import dev.magnetite.bridge.ServerThread;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.VarHandle;
import java.lang.reflect.Field;
import java.util.List;
import java.util.function.Consumer;
import java.util.function.Predicate;
import net.minecraft.network.FriendlyByteBuf;
import net.minecraft.world.level.chunk.PalettedContainer;
import net.minecraft.world.level.chunk.PalettedContainerRO;
import net.minecraft.world.level.chunk.Strategy;
import org.jspecify.annotations.Nullable;

/** The blocks or biomes of a section that live in Rust. */
final class LiveContainer<T> extends PalettedContainer<T> {

    /** The length of the sides of a section. */
    static final int SIDE = 16;

    /** Reads and writes the values of one section. */
    interface Cells<T> {

        /** Returns the value of a cell. */
        T get(int x, int y, int z);

        /** Sets the value of a cell. */
        void set(int x, int y, int z, T value);

        /** Returns every value with x first and y last. */
        List<T> all();

        /** Makes a container of its own. */
        PalettedContainer<T> make();

        /** The ticks another thread may use a read again. */
        int age();

        /** Reads the values along with those of their neighbours. */
        default void readAlong() {
            // Most values are read alone.
        }
    }

    /** The values plugins saw and the tick they come from. */
    private record Seen<T>(long tick, PalettedContainer<T> values) {
    }

    private static final VarHandle DATA = data();

    private Cells<T> cells;
    private volatile @Nullable Seen<T> seen;

    // Never runs.
    private LiveContainer(T value, Strategy<T> strategy) {
        super(value, strategy);
        throw new IllegalStateException();
    }

    // Plugins read this field themselves.
    private static VarHandle data() {
        try {
            Field found = PalettedContainer.class.getDeclaredField("data");
            found.setAccessible(true);
            return MethodHandles.privateLookupIn(PalettedContainer.class, MethodHandles.lookup())
                    .unreflectVarHandle(found);
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException("Minecraft containers have no data", e);
        }
    }

    @SuppressWarnings("unchecked")
    static <T> LiveContainer<T> of(Cells<T> cells) {
        LiveContainer<T> made = Players.allocate(LiveContainer.class);
        made.cells = cells;
        return made;
    }

    private PalettedContainer<T> read() {
        PalettedContainer<T> made = cells.make();
        List<T> all = cells.all();
        for (int i = 0; i < all.size(); i++) {
            made.set(i & 15, i >> 8, i >> 4 & 15, all.get(i));
        }
        return made;
    }

    private synchronized void show(Seen<T> next) {
        Seen<T> known = seen;
        if (known == null || known.tick <= next.tick) {
            seen = next;
            DATA.setVolatile(this, DATA.getVolatile(next.values));
        }
    }

    /** Shows values read in a tick. */
    void show(long tick, PalettedContainer<T> values) {
        show(new Seen<>(tick, values));
    }

    /** Shows values a plugin made until the next read. */
    void show(PalettedContainer<T> made) {
        show(new Seen<>(Long.MIN_VALUE, made));
    }

    /** Reads the values from Rust once a tick. */
    void refresh() {
        refresh(0);
    }

    // The tick counts when the values arrive.
    private void refresh(int age) {
        if (old(age) && !ServerThread.isCurrent()) {
            cells.readAlong();
        }
        if (old(age)) {
            show(ServerThread.ask(() -> new Seen<>(LiveTick.now(), read())));
        }
    }

    private boolean old(int age) {
        Seen<T> known = seen;
        return known == null || known.tick < LiveTick.now() - age;
    }

    /** Returns the values plugins saw last or the current ones when none looked. */
    PalettedContainer<T> seen() {
        Seen<T> known = seen;
        return known == null ? read() : known.values;
    }

    // Other threads share one read for a few ticks.
    private PalettedContainer<T> values() {
        if (ServerThread.isCurrent()) {
            return read();
        }
        refresh(cells.age());
        return seen();
    }

    private void write(int x, int y, int z, T value) {
        cells.set(x, y, z, value);
        synchronized (this) {
            Seen<T> known = seen;
            if (known != null) {
                known.values.set(x, y, z, value);
                DATA.setVolatile(this, DATA.getVolatile(known.values));
            }
        }
    }

    @Override
    public void acquire() {
        // Rust guards the data.
    }

    @Override
    public void release() {
        // Rust guards the data.
    }

    @Override
    public T get(int x, int y, int z) {
        return ServerThread.isCurrent() ? cells.get(x, y, z) : values().get(x, y, z);
    }

    @Override
    protected T get(int index) {
        return get(index & 15, index >> 8, index >> 4 & 15);
    }

    @Override
    public T getAndSet(int x, int y, int z, T value) {
        T old = get(x, y, z);
        write(x, y, z, value);
        return old;
    }

    @Override
    public T getAndSetUnchecked(int x, int y, int z, T value) {
        return getAndSet(x, y, z, value);
    }

    @Override
    public void set(int x, int y, int z, T value) {
        write(x, y, z, value);
    }

    @Override
    public void setUnchecked(int x, int y, int z, T value) {
        write(x, y, z, value);
    }

    @Override
    public void fillUnchecked(int minX, int minY, int minZ, int maxX, int maxY, int maxZ, T value) {
        for (int y = minY; y <= maxY; y++) {
            for (int z = minZ; z <= maxZ; z++) {
                for (int x = minX; x <= maxX; x++) {
                    write(x, y, z, value);
                }
            }
        }
    }

    @Override
    public PalettedContainer<T> copy() {
        return values().copy();
    }

    @Override
    public PalettedContainer<T> recreate() {
        return cells.make();
    }

    @Override
    public PalettedContainer<T> recreate(T value, int bits) {
        return copy().recreate(value, bits);
    }

    @Override
    public void getAll(Consumer<T> consumer) {
        values().getAll(consumer);
    }

    @Override
    public void forEachInPalette(Consumer<T> consumer) {
        getAll(consumer);
    }

    @Override
    public boolean maybeHas(Predicate<T> test) {
        boolean[] found = new boolean[1];
        getAll(value -> found[0] |= test.test(value));
        return found[0];
    }

    @Override
    public void count(CountConsumer<T> consumer) {
        copy().count(consumer);
    }

    @Override
    public void read(FriendlyByteBuf in) {
        PalettedContainer<T> sent = cells.make();
        sent.read(in);
        for (int i = 0; i < SIDE * SIDE * SIDE; i++) {
            write(i & 15, i >> 8, i >> 4 & 15, sent.get(i & 15, i >> 8, i >> 4 & 15));
        }
    }

    @Override
    public void write(FriendlyByteBuf out) {
        copy().write(out);
    }

    @Override
    public PalettedContainerRO.PackedData<T> pack(Strategy<T> strategy) {
        return copy().pack(strategy);
    }

    @Override
    public int getSerializedSize() {
        return copy().getSerializedSize();
    }

    @Override
    public int bitsPerEntry() {
        return copy().bitsPerEntry();
    }
}
