package dev.magnetite.bridge.vanilla;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;
import net.minecraft.server.permissions.LevelBasedPermissionSet;
import net.minecraft.server.players.NameAndId;
import net.minecraft.server.players.ServerOpList;
import net.minecraft.server.players.ServerOpListEntry;
import org.junit.jupiter.api.Tag;
import org.junit.jupiter.api.Test;

/** Tests Minecraft's account lists over entries that live elsewhere. */
@Tag("vanilla")
class AccountListsVanillaTest {

    // Test classes may not name Minecraft types in their own methods.
    private static final class Made {

        static ServerOpListEntry entry(NameAndId who) {
            return new ServerOpListEntry(who, LevelBasedPermissionSet.OWNER, true);
        }

        static ServerOpList over(Map<String, ServerOpListEntry> kept) {
            return AccountLists.operators(new AccountLists.Source<>(() -> new ArrayList<>(kept.values()),
                    entry -> entry.getUser().id().toString(),
                    entry -> kept.put(entry.getUser().id().toString(), entry), kept::remove));
        }
    }

    @Test
    void listsReadAndChangeTheEntriesBehindThem() {
        Map<String, ServerOpListEntry> kept = new LinkedHashMap<>();
        ServerOpList list = Made.over(kept);
        NameAndId first = new NameAndId(new UUID(1, 1), "First");
        NameAndId second = new NameAndId(new UUID(2, 2), "Second");
        assertTrue(list.isEmpty());
        assertNull(list.get(first));

        // An entry that appears behind the list is seen at once.
        kept.put(first.id().toString(), Made.entry(first));
        assertNotNull(list.get(first));
        assertTrue(list.canBypassPlayerLimit(first));
        assertFalse(list.canBypassPlayerLimit(second));

        assertTrue(list.add(Made.entry(second)));
        assertEquals(List.of(first.id().toString(), second.id().toString()), List.copyOf(kept.keySet()));
        assertArrayEquals(new String[] {"First", "Second"}, list.getUserList());
        assertTrue(list.remove(first));
        assertFalse(list.remove(first));
        assertEquals(1, list.getEntries().size());
        list.clear();
        assertTrue(kept.isEmpty());
    }
}
