package dev.magnetite.bridge.tile;

import com.google.common.base.Preconditions;
import org.bukkit.NamespacedKey;
import org.bukkit.block.data.BlockData;
import org.bukkit.block.data.type.StructureBlock;
import org.bukkit.block.structure.Mirror;
import org.bukkit.block.structure.StructureRotation;
import org.bukkit.block.structure.UsageMode;
import org.bukkit.entity.LivingEntity;
import org.bukkit.util.BlockVector;
import org.jspecify.annotations.Nullable;

/** The Structure methods over the saved settings of a structure block. */
final class StructureCode implements TileCode {

    private static final int MOST = 48;

    @Override
    public @Nullable Object call(TileAccess t, String name, Object[] a) {
        return switch (name) {
            case "getStructureName" -> t.text("name");
            case "getAuthor" -> t.text("author");
            case "getRelativePosition" ->
                new BlockVector(t.number("posX", 0), t.number("posY", 1), t.number("posZ", 0));
            case "getStructureSize" ->
                new BlockVector(t.number("sizeX", 0), t.number("sizeY", 0), t.number("sizeZ", 0));
            case "getMirror" -> named(Mirror.values(), t.text("mirror"), Mirror.NONE);
            case "getRotation" -> named(StructureRotation.values(), t.text("rotation"), StructureRotation.NONE);
            case "getUsageMode" -> mode(t);
            case "isIgnoreEntities" -> t.flag("ignoreEntities", true);
            case "isShowAir" -> t.flag("showair", false);
            case "isBoundingBoxVisible" -> t.flag("showboundingbox", true);
            case "getIntegrity" -> (float) t.number("integrity", 1.0);
            case "getSeed" -> t.number("seed", 0L);
            case "getMetadata" -> t.text("metadata");
            default -> set(t, name, a);
        };
    }

    private static @Nullable Object set(TileAccess t, String name, Object[] a) {
        switch (name) {
            case "setStructureName" -> {
                Preconditions.checkArgument(a[0] != null, "Structure name cannot be null");
                NamespacedKey key = NamespacedKey.fromString((String) a[0]);
                t.put("name", key == null ? "" : key.toString());
            }
            case "setAuthor" -> {
                Preconditions.checkArgument(a[0] != null, "Author cannot be null");
                String author = a[0] instanceof LivingEntity e ? e.getName() : (String) a[0];
                Preconditions.checkArgument(!author.isEmpty(), "Author name cannot be empty");
                t.put("author", author);
            }
            case "setRelativePosition" -> vector(t, "pos", "Structure Position", (BlockVector) a[0], -MOST);
            case "setStructureSize" -> vector(t, "size", "Structure Size", (BlockVector) a[0], 0);
            case "setMirror" -> put(t, "mirror", (Mirror) a[0]);
            case "setRotation" -> put(t, "rotation", (StructureRotation) a[0]);
            case "setUsageMode" -> {
                put(t, "mode", (UsageMode) a[0]);
                showMode(t, (UsageMode) a[0]);
            }
            case "setIgnoreEntities" -> t.flag("ignoreEntities", a[0]);
            case "setShowAir" -> t.flag("showair", a[0]);
            case "setBoundingBoxVisible" -> t.flag("showboundingbox", a[0]);
            case "setIntegrity" -> {
                float integrity = (Float) a[0];
                Preconditions.checkArgument(integrity >= 0 && integrity <= 1,
                        "Integrity must be between 0.0f and 1.0f but got %s", integrity);
                t.put("integrity", integrity);
            }
            case "setSeed" -> t.put("seed", a[0]);
            case "setMetadata" -> {
                Preconditions.checkArgument(a[0] != null, "Structure metadata cannot be null");
                if (mode(t) == UsageMode.DATA) {
                    t.put("metadata", a[0]);
                }
            }
            default -> {
                return TileTypes.UNHANDLED;
            }
        }
        return null;
    }

    private static UsageMode mode(TileAccess t) {
        return named(UsageMode.values(), t.text("mode"), UsageMode.DATA);
    }

    // The block shows the mode too.
    private static void showMode(TileAccess t, UsageMode mode) {
        BlockData data = t.block();
        if (data instanceof StructureBlock block) {
            block.setMode(StructureBlock.Mode.valueOf(mode.name()));
            t.block(data);
        }
    }

    private static <E extends Enum<E>> E named(E[] all, String name, E fallback) {
        for (E e : all) {
            if (e.name().equals(name)) {
                return e;
            }
        }
        return fallback;
    }

    private static void put(TileAccess t, String key, @Nullable Enum<?> value) {
        Preconditions.checkArgument(value != null, "%s cannot be null", key);
        t.put(key, value.name());
    }

    private static void vector(TileAccess t, String key, String what, @Nullable BlockVector v, int least) {
        Preconditions.checkArgument(v != null, "%s cannot be null", what);
        int[] parts = {v.getBlockX(), v.getBlockY(), v.getBlockZ()};
        for (int i = 0; i < parts.length; i++) {
            char axis = "XYZ".charAt(i);
            Preconditions.checkArgument(parts[i] >= least && parts[i] <= MOST, "%s must be between %s and %s but %s is %s",
                    what, least, MOST, axis, parts[i]);
            t.put(key + axis, parts[i]);
        }
    }
}
