package dev.magnetite.bridge.world;

import dev.magnetite.bridge.ShapeClass;
import java.lang.reflect.InvocationHandler;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import org.bukkit.block.data.BlockData;
import org.bukkit.craftbukkit.block.data.CraftBlockData;
import org.bukkit.craftbukkit.block.impl.ImplPackage;
import org.jspecify.annotations.Nullable;

/** Makes one CraftBlockData class per block data interface. */
public final class BlockDataClasses {

    /** The start of the names plugins look up. */
    public static final String IMPL = ImplPackage.class.getPackageName() + ".Craft";

    private static final String PACKAGE = BlockData.class.getPackageName() + ".";
    private static final String TYPES = PACKAGE + "type.";
    private static final Map<Class<?>, ShapeClass<CraftBlockData>> MADE = new ConcurrentHashMap<>();

    private BlockDataClasses() {
    }

    /** Makes block data of an interface that answers through a handler. */
    static BlockData make(Class<? extends BlockData> shape, InvocationHandler handler) {
        return known(shape).make(handler);
    }

    /** Returns the class of a block data name plugins look up. */
    public static @Nullable Class<?> find(String name) {
        if (!name.startsWith(IMPL)) {
            return null;
        }
        try {
            Class<?> shape = Class.forName(TYPES + name.substring(IMPL.length()), false,
                    BlockData.class.getClassLoader());
            return shape.isInterface() && BlockData.class.isAssignableFrom(shape) ? known(shape).type() : null;
        } catch (ClassNotFoundException e) {
            return null;
        }
    }

    private static ShapeClass<CraftBlockData> known(Class<?> shape) {
        return MADE.computeIfAbsent(shape, BlockDataClasses::named);
    }

    private static ShapeClass<CraftBlockData> named(Class<?> shape) {
        if (shape.getName().startsWith(TYPES) && !shape.isMemberClass()) {
            return ShapeClass.of(CraftBlockData.class, ImplPackage.class, IMPL + shape.getSimpleName(), shape);
        }
        String name = shape.getName().replace(PACKAGE, "").replace('.', '$');
        return ShapeClass.of(CraftBlockData.class, CraftBlockData.class.getName() + "$" + name, shape);
    }
}
