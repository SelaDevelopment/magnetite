package dev.magnetite.bridge.vanilla;

import java.nio.file.Path;
import java.util.concurrent.CompletableFuture;
import net.minecraft.util.datafix.DataFixers;
import net.minecraft.world.level.saveddata.SavedData;
import net.minecraft.world.level.saveddata.SavedDataType;
import net.minecraft.world.level.saveddata.maps.MapIndex;
import net.minecraft.world.level.storage.SavedDataStorage;

/** The data files of the server that plugins may use. Rust saves them. */
public final class ServerStorage extends SavedDataStorage {

    private final Numbers numbers = new Numbers();

    /** Creates the storage of a folder. */
    public ServerStorage(Path folder) {
        super(folder, DataFixers.getDataFixer(), VanillaRuntime.registries());
        super.set(MapIndex.TYPE, numbers);
    }

    /** The number of the newest map. */
    private static final class Numbers extends MapIndex {

        void read(int atLeast) {
            WorldLevel.set(MapIndex.class, "lastMapId", this, SharedMaps.last(atLeast));
        }

        @Override
        public void setDirty(boolean dirty) {
            if (dirty) {
                read((int) WorldLevel.get(MapIndex.class, "lastMapId", this));
            }
        }

        @Override
        public boolean isDirty() {
            return false;
        }
    }

    private void check(SavedDataType<?> type) {
        if (!MapIndex.TYPE.equals(type)) {
            throw new UnsupportedOperationException("The server does not share " + type.id() + " with plugins");
        }
        numbers.read(-1);
    }

    @Override
    public <T extends SavedData> T computeIfAbsent(SavedDataType<T> type) {
        check(type);
        return super.computeIfAbsent(type);
    }

    @Override
    public <T extends SavedData> T get(SavedDataType<T> type) {
        check(type);
        return super.get(type);
    }

    @Override
    public <T extends SavedData> void set(SavedDataType<T> type, T value) {
        throw new UnsupportedOperationException("The server keeps its own " + type.id());
    }

    @Override
    public CompletableFuture<?> scheduleSave() {
        return CompletableFuture.completedFuture(null);
    }

    @Override
    public void saveAndJoin() {
        // Rust saves the files.
    }

    @Override
    public void close() {
        // Rust saves the files.
    }
}
