package dev.magnetite.bridge.server;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertSame;

import dev.magnetite.bridge.nbt.Nbt;
import io.papermc.paper.connection.PlayerCommonConnection;
import io.papermc.paper.dialog.DialogResponseView;
import io.papermc.paper.event.player.PlayerCustomClickEvent;
import java.lang.reflect.Proxy;
import java.util.Map;
import net.kyori.adventure.key.Key;
import org.junit.jupiter.api.Test;

/** Checks the Paper custom click event the bridge builds from event 63. */
class CustomClickEventTest {

    private static PlayerCommonConnection connection() {
        return (PlayerCommonConnection) Proxy.newProxyInstance(CustomClickEventTest.class.getClassLoader(),
                new Class<?>[] {PlayerCommonConnection.class}, (proxy, method, args) -> null);
    }

    @Test
    void dialogPayloadReadsLikeVanillaCompoundGetters() {
        Map<String, Object> values = Nbt.compound();
        values.put("name", "Ann");
        values.put("agree", (byte) 1);
        values.put("volume", 0.5f);
        PlayerCommonConnection c = connection();
        MagnetiteCustomClickEvent event = new MagnetiteCustomClickEvent(Key.key("shop:buy"), c,
                "{agree:1b,name:\"Ann\",volume:0.5f}", Nbt.encode(values));
        assertEquals(Key.key("shop", "buy"), event.getIdentifier());
        assertSame(c, event.getCommonConnection());
        assertNotNull(event.getTag());
        assertEquals("{agree:1b,name:\"Ann\",volume:0.5f}", event.getTag().string());
        DialogResponseView view = event.getDialogResponseView();
        assertNotNull(view);
        assertEquals("Ann", view.getText("name"));
        assertNull(view.getText("agree"));
        assertEquals(Boolean.TRUE, view.getBoolean("agree"));
        assertEquals(Float.valueOf(0.5f), view.getFloat("volume"));
        assertEquals(Float.valueOf(1.0f), view.getFloat("agree"));
        assertNull(view.getBoolean("name"));
        assertSame(PlayerCustomClickEvent.getHandlerList(), event.getHandlers());
    }

    @Test
    void clicksWithoutCompoundsHaveNoView() {
        MagnetiteCustomClickEvent bare = new MagnetiteCustomClickEvent(Key.key("a:b"), connection(), null, null);
        assertNull(bare.getTag());
        assertNull(bare.getDialogResponseView());
        MagnetiteCustomClickEvent number = new MagnetiteCustomClickEvent(Key.key("a:b"), connection(), "5",
                Nbt.encode(5));
        assertEquals("5", number.getTag().string());
        assertNull(number.getDialogResponseView());
    }
}
