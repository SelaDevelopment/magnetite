package dev.magnetite.bridge.generator;

import dev.magnetite.bridge.ServerThread;
import dev.magnetite.bridge.plugin.MagnetitePluginManager;
import java.util.Collection;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.function.Predicate;
import org.bukkit.Bukkit;
import org.bukkit.generator.BlockPopulator;

/** The block populator list of a world. */
public final class PopulatorList extends CopyOnWriteArrayList<BlockPopulator> {

    private static final long serialVersionUID = 1L;

    /** Creates an empty list. */
    public PopulatorList() {
    }

    private <T> T changed(T result) {
        if (ServerThread.isCurrent()) {
            GeneratorHost.syncPopulators();
            if (Bukkit.getPluginManager() instanceof MagnetitePluginManager m) {
                m.updateEventFlags();
            }
        }
        return result;
    }

    @Override
    public boolean add(BlockPopulator e) {
        return changed(super.add(e));
    }

    @Override
    public void add(int index, BlockPopulator e) {
        super.add(index, e);
        changed(Boolean.TRUE);
    }

    @Override
    public boolean addAll(Collection<? extends BlockPopulator> c) {
        return changed(super.addAll(c));
    }

    @Override
    public boolean addAll(int index, Collection<? extends BlockPopulator> c) {
        return changed(super.addAll(index, c));
    }

    @Override
    public BlockPopulator set(int index, BlockPopulator e) {
        return changed(super.set(index, e));
    }

    @Override
    public BlockPopulator remove(int index) {
        return changed(super.remove(index));
    }

    @Override
    public boolean remove(Object o) {
        return changed(super.remove(o));
    }

    @Override
    public boolean removeAll(Collection<?> c) {
        return changed(super.removeAll(c));
    }

    @Override
    public boolean retainAll(Collection<?> c) {
        return changed(super.retainAll(c));
    }

    @Override
    public boolean removeIf(Predicate<? super BlockPopulator> filter) {
        return changed(super.removeIf(filter));
    }

    @Override
    public void clear() {
        super.clear();
        changed(Boolean.TRUE);
    }
}
