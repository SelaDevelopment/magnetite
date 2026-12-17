package dev.magnetite.bridge;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

import dev.magnetite.bridge.persistence.MagnetitePersistentDataContainer;
import dev.magnetite.bridge.world.MagnetiteWorld;
import java.util.List;
import org.bukkit.Bukkit;
import org.bukkit.NamespacedKey;
import org.bukkit.World;
import org.bukkit.persistence.PersistentDataType;

/** The data plugins store on worlds reaches Rust and comes back. */
final class WorldDataHarness {

    private static final NamespacedKey KEPT = new NamespacedKey("shop", "kept");

    private WorldDataHarness() {
    }

    static void run(HookEventHarness.OnServer server) throws Exception {
        HookEventHarness.withHostCalls(() -> {
            server.run(WorldDataHarness::check);
            return null;
        });
    }

    private static Void check() throws Exception {
        FakeRust.WORLD_VALUES.clear();
        List<World> worlds = Bukkit.getWorlds();
        MagnetiteWorld first = (MagnetiteWorld) worlds.get(0);
        MagnetiteWorld second = (MagnetiteWorld) worlds.get(1);
        MagnetitePersistentDataContainer saved = new MagnetitePersistentDataContainer();
        saved.set(KEPT, PersistentDataType.INTEGER, 7);
        FakeRust.WORLD_VALUES.put(second.rustId(), saved.serializeToBytes());
        assertEquals(7, second.getPersistentDataContainer().get(KEPT, PersistentDataType.INTEGER));

        first.getPersistentDataContainer().set(KEPT, PersistentDataType.STRING, "here");
        first.saveValues();
        MagnetitePersistentDataContainer back = new MagnetitePersistentDataContainer();
        back.readFromBytes(FakeRust.WORLD_VALUES.get(first.rustId()), true);
        assertEquals("here", back.get(KEPT, PersistentDataType.STRING));

        // Unchanged data is not sent again.
        FakeRust.WORLD_VALUES.remove(first.rustId());
        first.saveValues();
        assertFalse(FakeRust.WORLD_VALUES.containsKey(first.rustId()));
        first.getPersistentDataContainer().remove(KEPT);
        first.saveValues();
        assertTrue(FakeRust.WORLD_VALUES.containsKey(first.rustId()));
        return null;
    }
}
