package dev.magnetite.bridge.tile;

import dev.magnetite.bridge.inventory.MetaText;
import dev.magnetite.bridge.inventory.TileInventories;
import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.server.Text;
import java.util.Map;
import org.bukkit.inventory.ItemStack;
import org.jspecify.annotations.Nullable;

/** The Lockable methods over the saved lock. */
final class LockCode implements TileCode {

    private static final String LOCK = "lock";
    private static final String COMPONENTS = "components";
    private static final String CUSTOM_NAME = "minecraft:custom_name";

    @Override
    public @Nullable Object call(TileAccess t, String name, Object[] a) {
        switch (name) {
            case "isLocked" -> {
                return !t.peek(LOCK).isEmpty();
            }
            case "getLock" -> {
                Object key = t.peek(LOCK).get(COMPONENTS) instanceof Map<?, ?> c ? c.get(CUSTOM_NAME) : null;
                return key == null ? "" : Text.toLegacy(ComponentTags.fromTag(key));
            }
            case "setLock" -> {
                String key = (String) a[0];
                if (key == null || key.isEmpty()) {
                    t.put(LOCK, null);
                    return null;
                }
                Map<String, Object> components = Nbt.compound();
                components.put(CUSTOM_NAME, ComponentTags.toTag(MetaText.parse(key)));
                Map<String, Object> lock = Nbt.compound();
                lock.put(COMPONENTS, components);
                t.put(LOCK, lock);
                return null;
            }
            case "setLockItem" -> {
                t.put(LOCK, lockOf((ItemStack) a[0]));
                return null;
            }
            default -> {
                return TileTypes.UNHANDLED;
            }
        }
    }

    // The item type and every component the key item sets have to match.
    private static @Nullable Object lockOf(@Nullable ItemStack key) {
        if (!(TileInventories.tag(key) instanceof Map<?, ?> item)) {
            return null;
        }
        Map<String, Object> lock = Nbt.compound();
        lock.put("items", String.valueOf(item.get("id")));
        if (item.get(COMPONENTS) instanceof Map<?, ?> set) {
            Map<String, Object> components = Nbt.compound();
            set.forEach((k, v) -> {
                if (!((String) k).startsWith("!")) {
                    components.put((String) k, v);
                }
            });
            if (!components.isEmpty()) {
                lock.put(COMPONENTS, components);
            }
        }
        return lock;
    }
}
