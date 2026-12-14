package dev.magnetite.bridge.world;

import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;
import org.bukkit.Material;
import org.bukkit.block.BlockType;
import org.bukkit.block.data.BlockData;
import org.jspecify.annotations.Nullable;

/** Block data that knows only its block type, a proxy of the block data interface of that block. */
final class MaterialBlockData implements InvocationHandler {

    private final Material material;

    private MaterialBlockData(Material material) {
        this.material = material;
    }

    /** Creates the data of a block material. */
    @SuppressWarnings({"deprecation", "removal"})
    static BlockData of(Material material) {
        BlockType type = material.isBlock() ? material.asBlockType() : null;
        Class<? extends BlockData> shape = type != null ? type.getBlockDataClass() : BlockData.class;
        return BlockDataClasses.make(shape, new MaterialBlockData(material));
    }

    private static @Nullable Material materialOf(@Nullable Object data) {
        if (HandledBlockData.handlerOf(data) instanceof MaterialBlockData handler) {
            return handler.material;
        }
        return data instanceof BlockData other ? other.getMaterial() : null;
    }

    @Override
    public @Nullable Object invoke(Object proxy, Method method, Object @Nullable [] args) throws Throwable {
        int count = args == null ? 0 : args.length;
        String name = method.getName();
        if (count == 0) {
            switch (name) {
                case "getMaterial" -> {
                    return material;
                }
                case "getAsString" -> {
                    return material.getKey().toString();
                }
                case "clone" -> {
                    return proxy;
                }
                case "hashCode" -> {
                    return material.hashCode();
                }
                case "toString" -> {
                    return "BlockData[" + material.getKey() + "]";
                }
                default -> {
                    // Falls through to the not implemented error.
                }
            }
        } else if (count == 1 && args != null) {
            if (name.equals("equals") || name.equals("matches")) {
                return materialOf(args[0]) == material;
            }
            if (name.equals("getAsString")) {
                return material.getKey().toString();
            }
        }
        throw new UnsupportedOperationException("Magnetite does not implement BlockData." + name + " yet");
    }
}
