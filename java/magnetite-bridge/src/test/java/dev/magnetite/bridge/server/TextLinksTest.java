package dev.magnetite.bridge.server;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.util.ArrayList;
import java.util.List;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.TextComponent;
import net.kyori.adventure.text.event.ClickEvent;
import net.kyori.adventure.text.minimessage.MiniMessage;
import org.junit.jupiter.api.Test;

/** Clickable links in messages, from legacy text like CraftBukkit and from MiniMessage. */
class TextLinksTest {

    // The text and link of every linked part.
    private static List<String> links(Component c) {
        List<String> out = new ArrayList<>();
        collect(c, out);
        return out;
    }

    private static void collect(Component c, List<String> out) {
        ClickEvent<?> click = c.clickEvent();
        if (click != null && c instanceof TextComponent t && click.payload() instanceof ClickEvent.Payload.Text url) {
            out.add(t.content() + " -> " + url.value());
        }
        for (Component child : c.children()) {
            collect(child, out);
        }
    }

    @Test
    void legacyMessagesGetClickableLinks() {
        assertEquals(List.of("https://example.com/a?b=1 -> https://example.com/a?b=1"),
                links(Text.fromLegacyMessage("§aSee https://example.com/a?b=1 now")));
        assertEquals(List.of("example.com -> http://example.com"),
                links(Text.fromLegacyMessage("Visit example.com.")));
        assertEquals(List.of(), links(Text.fromLegacyMessage("Version 1.21.5 is out")));
        Component call = Text.fromLegacyMessage("at dev.example.Main.run(Main.java:94)]");
        assertEquals(List.of(), links(call));
        assertEquals("at dev.example.Main.run(Main.java:94)]", Text.toPlain(call));
        assertEquals(List.of(), links(Text.fromLegacy("plain https://example.com")));
    }

    @Test
    void miniMessageLinksReachTheJsonRustReads() {
        Component c = MiniMessage.miniMessage().deserialize("<click:open_url:'https://example.com'>site</click>");
        String json = Text.toJson(c);
        assertTrue(json.contains("https://example.com") && json.contains("open_url"), json);
        assertTrue(json.contains("click_event") || json.contains("clickEvent"), json);
    }
}
