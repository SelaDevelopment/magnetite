package dev.magnetite.bridge.inventory;

import com.google.common.base.Preconditions;
import dev.magnetite.bridge.nbt.Nbt;
import java.util.Base64;
import java.util.Map;
import java.util.NoSuchElementException;
import java.util.Objects;
import org.bukkit.Material;
import org.bukkit.inventory.meta.ItemMeta;

/** Writes item metas for configuration files and reads them again. */
public final class SavedMeta {

    static final String TYPE = "meta-type";
    static final String UNHANDLED = "unhandled";
    static final String REMOVED = "removed";
    static final String INTERNAL = "internal";
    static final String PLUGIN_DATA = "PublicBukkitValues";
    static final String TILE_BLOCK = "blockMaterial";
    static final String TILE_COMPONENTS = "block-entity-components";
    static final String TILE_DATA = "block-entity-tag";
    static final String ENTITY_DATA = "entity-tag";

    private static final String MINECRAFT = "minecraft:";

    private SavedMeta() {
    }

    /** Writes a meta. */
    static Map<String, Object> write(ItemMetaHandler meta) {
        return new MetaWriter(meta).write();
    }

    /** Reads a meta. */
    public static ItemMeta read(Map<String, Object> saved) {
        Object type = saved.get(TYPE);
        if (type == null) {
            throw new NoSuchElementException(saved + " does not contain " + TYPE);
        }
        MetaKind kind = MetaKind.named(type);
        Preconditions.checkArgument(kind != null, "%s is not a valid %s", type, TYPE);
        Material block = saved.get(TILE_BLOCK) instanceof String name ? Material.matchMaterial(name) : null;
        ItemMeta meta = ItemMetaHandler.create(kind, block);
        new MetaReader(saved, meta, Objects.requireNonNull(ItemMetaHandler.of(meta))).read(kind);
        return meta;
    }

    /** Packs NBT as text. */
    static String pack(Map<String, Object> nbt) {
        return Base64.getEncoder().encodeToString(Nbt.compress(nbt));
    }

    /** Reads NBT that was packed as text. */
    static Map<String, Object> unpack(String text) {
        return Nbt.decompress(Base64.getMimeDecoder().decode(text));
    }

    /** Removes the Minecraft namespace of a component. */
    static String plain(String component) {
        return component.startsWith(MINECRAFT) ? component.substring(MINECRAFT.length()) : component;
    }

    /** Adds the Minecraft namespace to a component without one. */
    static String full(String component) {
        return component.contains(":") ? component : MINECRAFT + component;
    }
}
