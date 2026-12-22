package dev.magnetite.bridge.vanilla;

import java.util.ArrayList;
import java.util.List;
import java.util.function.Consumer;
import java.util.function.Predicate;
import net.minecraft.network.FriendlyByteBuf;
import net.minecraft.world.level.chunk.PalettedContainer;
import net.minecraft.world.level.chunk.PalettedContainerRO;
import net.minecraft.world.level.chunk.Strategy;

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
    }

    private Cells<T> cells;

    // Never runs.
    private LiveContainer(T value, Strategy<T> strategy) {
        super(value, strategy);
        throw new IllegalStateException();
    }

    @SuppressWarnings("unchecked")
    static <T> LiveContainer<T> of(Cells<T> cells) {
        LiveContainer<T> made = Players.allocate(LiveContainer.class);
        made.cells = cells;
        return made;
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
        return cells.get(x, y, z);
    }

    @Override
    protected T get(int index) {
        return cells.get(index & 15, index >> 8, index >> 4 & 15);
    }

    @Override
    public T getAndSet(int x, int y, int z, T value) {
        T old = cells.get(x, y, z);
        cells.set(x, y, z, value);
        return old;
    }

    @Override
    public T getAndSetUnchecked(int x, int y, int z, T value) {
        return getAndSet(x, y, z, value);
    }

    @Override
    public void set(int x, int y, int z, T value) {
        cells.set(x, y, z, value);
    }

    @Override
    public void setUnchecked(int x, int y, int z, T value) {
        cells.set(x, y, z, value);
    }

    @Override
    public void fillUnchecked(int minX, int minY, int minZ, int maxX, int maxY, int maxZ, T value) {
        for (int y = minY; y <= maxY; y++) {
            for (int z = minZ; z <= maxZ; z++) {
                for (int x = minX; x <= maxX; x++) {
                    cells.set(x, y, z, value);
                }
            }
        }
    }

    @Override
    public PalettedContainer<T> copy() {
        PalettedContainer<T> made = cells.make();
        List<T> all = cells.all();
        for (int i = 0; i < all.size(); i++) {
            made.set(i & 15, i >> 8, i >> 4 & 15, all.get(i));
        }
        return made;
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
        new ArrayList<>(cells.all()).stream().distinct().forEach(consumer);
    }

    @Override
    public void forEachInPalette(Consumer<T> consumer) {
        getAll(consumer);
    }

    @Override
    public boolean maybeHas(Predicate<T> test) {
        return cells.all().stream().anyMatch(test);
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
            cells.set(i & 15, i >> 8, i >> 4 & 15, sent.get(i & 15, i >> 8, i >> 4 & 15));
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
