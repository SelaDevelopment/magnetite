package dev.magnetite.bridge.world;

import dev.magnetite.bridge.ShapeClass;
import java.lang.reflect.InvocationHandler;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import org.bukkit.block.data.BlockData;
import org.bukkit.craftbukkit.block.data.CraftBlockData;

/** Makes one CraftBlockData class per block data interface. */
final class BlockDataClasses {

    private static final String PACKAGE = BlockData.class.getPackageName() + ".";
    private static final Map<Class<?>, ShapeClass<CraftBlockData>> MADE = new ConcurrentHashMap<>();

    private BlockDataClasses() {
    }

    /** Makes block data of an interface that answers through a handler. */
    static BlockData make(Class<? extends BlockData> shape, InvocationHandler handler) {
        return MADE.computeIfAbsent(shape, BlockDataClasses::named).make(handler);
    }

    private static ShapeClass<CraftBlockData> named(Class<?> shape) {
        String name = shape.getName().replace(PACKAGE, "").replace('.', '$');
        return ShapeClass.of(CraftBlockData.class, CraftBlockData.class.getName() + "$" + name, shape);
    }
}
