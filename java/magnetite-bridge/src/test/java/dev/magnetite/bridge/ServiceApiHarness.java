package dev.magnetite.bridge;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import io.papermc.paper.entity.poi.PoiType;
import io.papermc.paper.registry.RegistryAccess;
import io.papermc.paper.registry.RegistryKey;
import java.util.List;
import org.bukkit.Bukkit;
import org.bukkit.Fluid;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.StructureType;
import org.bukkit.Tag;
import org.bukkit.World;
import org.bukkit.command.ConsoleCommandSender;
import org.bukkit.conversations.Conversation;
import org.bukkit.conversations.ConversationContext;
import org.bukkit.conversations.ConversationFactory;
import org.bukkit.conversations.Prompt;
import org.bukkit.conversations.StringPrompt;
import org.bukkit.craftbukkit.util.ApiVersion;
import org.bukkit.plugin.Plugin;

/** Server services plugins call without an event. */
@SuppressWarnings({"deprecation", "removal"})
final class ServiceApiHarness extends BodyEventHarness {

    private static final int DATA_RELOAD = 58;

    private final Plugin asker;

    private ServiceApiHarness(HookEventHarness.OnServer server, Plugin plugin) {
        super(server, plugin);
        this.asker = plugin;
    }

    static void run(HookEventHarness.OnServer server) throws Exception {
        ServiceApiHarness h = new ServiceApiHarness(server, Bukkit.getPluginManager().getPlugin("AdapterBase"));
        try {
            server.run(h::conversations);
            server.run(h::explorerMaps);
            server.run(h::versions);
            HookEventHarness.withHostCalls(() -> {
                server.run(h::points);
                return null;
            });
            h.tags();
        } finally {
            h.forget();
        }
    }

    private Prompt ask(String what) {
        return new StringPrompt() {
            @Override
            public String getPromptText(ConversationContext context) {
                seen.add("ask " + what);
                return what;
            }

            @Override
            public Prompt acceptInput(ConversationContext context, String input) {
                seen.add(what + " " + input);
                return Prompt.END_OF_CONVERSATION;
            }
        };
    }

    private Void versions() {
        assertEquals(Bukkit.getMinecraftVersion(), ApiVersion.CURRENT.getVersionString());
        ApiVersion old = ApiVersion.getOrCreateVersion("1.20.6");
        assertTrue(ApiVersion.CURRENT.isNewerThan(old));
        assertTrue(old.isOlderThanOrSameAs(ApiVersion.getOrCreateVersion("1.20.6")));
        assertThrows(IllegalArgumentException.class, () -> ApiVersion.getOrCreateVersion("1"));
        return null;
    }

    // The second conversation waits for the first one.
    private Void conversations() {
        ConsoleCommandSender console = Bukkit.getConsoleSender();
        ConversationFactory factory = new ConversationFactory(asker);
        assertFalse(console.isConversing());
        Conversation first = factory.withFirstPrompt(ask("name")).buildConversation(console);
        Conversation second = factory.withFirstPrompt(ask("age")).buildConversation(console);
        first.begin();
        second.begin();
        assertTrue(console.isConversing());
        console.acceptConversationInput("Alex");
        console.acceptConversationInput("7");
        assertFalse(console.isConversing());
        assertEquals(List.of("ask name", "name Alex", "ask age", "age 7"), seen);
        seen.clear();

        Conversation left = factory.withFirstPrompt(ask("left")).buildConversation(console);
        left.begin();
        console.abandonConversation(left);
        assertEquals(Conversation.ConversationState.ABANDONED, left.getState());
        assertFalse(console.isConversing());
        seen.clear();
        return null;
    }

    private Void explorerMaps() {
        World world = Bukkit.getWorlds().getFirst();
        Location at = new Location(world, 0, 64, 0);
        assertThrows(IllegalArgumentException.class,
                () -> Bukkit.createExplorerMap(null, at, StructureType.WOODLAND_MANSION));
        assertThrows(IllegalStateException.class,
                () -> Bukkit.createExplorerMap(world, at, StructureType.VILLAGE), "no village is near");
        return null;
    }

    private Void points() {
        PoiType meeting = RegistryAccess.registryAccess().getRegistry(RegistryKey.POINT_OF_INTEREST_TYPE)
                .getOrThrow(NamespacedKey.minecraft("meeting"));
        assertTrue(meeting.hasOccupants());
        assertTrue(meeting.is(Bukkit.createBlockData(Material.STONE)));
        assertFalse(meeting.is(Bukkit.createBlockData(Material.GRASS_BLOCK)));
        return null;
    }

    // A data pack reload brings new tags.
    private void tags() throws Exception {
        NamespacedKey swords = NamespacedKey.minecraft("swords");
        assertThrows(IllegalArgumentException.class,
                () -> Bukkit.getTag(Tag.REGISTRY_ITEMS, swords, Fluid.class), "items are materials");
        assertThrows(IllegalArgumentException.class, () -> Bukkit.getTags("shop", Material.class));
        NamespacedKey key = new NamespacedKey("shop", "fuel");
        assertEquals(null, Bukkit.getTag(Tag.REGISTRY_ITEMS, key, Material.class));
        FakeRust.packTags = true;
        try {
            fire(DATA_RELOAD, new Wire.Writer());
            Tag<Material> fuel = Bukkit.getTag(Tag.REGISTRY_ITEMS, key, Material.class);
            assertEquals(1, fuel.getValues().size());
        } finally {
            FakeRust.packTags = false;
            fire(DATA_RELOAD, new Wire.Writer());
        }
        assertEquals(null, Bukkit.getTag(Tag.REGISTRY_ITEMS, key, Material.class));
    }
}
