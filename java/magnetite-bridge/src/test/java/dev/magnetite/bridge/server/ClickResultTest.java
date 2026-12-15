package dev.magnetite.bridge.server;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.lang.reflect.Proxy;
import java.util.function.Consumer;
import org.bukkit.block.Block;
import org.bukkit.block.BlockFace;
import org.bukkit.entity.Player;
import org.bukkit.event.Event;
import org.bukkit.event.block.Action;
import org.bukkit.event.player.PlayerInteractEvent;
import org.junit.jupiter.api.Test;

/** Checks what a click event tells the server to deny. */
class ClickResultTest {

    private static final int BLOCK = 2;
    private static final int ITEM = 4;
    private static final int BOTH = 1 | BLOCK | ITEM;

    private static <T> T fake(Class<T> type) {
        return type.cast(Proxy.newProxyInstance(ClickResultTest.class.getClassLoader(), new Class<?>[] {type},
                (proxy, method, args) -> null));
    }

    private static int denied(boolean air, Consumer<PlayerInteractEvent> listener) {
        PlayerInteractEvent event = new PlayerInteractEvent(fake(Player.class),
                air ? Action.RIGHT_CLICK_AIR : Action.RIGHT_CLICK_BLOCK, null, air ? null : fake(Block.class),
                BlockFace.UP);
        listener.accept(event);
        return GameEvents.denied(event);
    }

    @Test
    @SuppressWarnings("deprecation")
    void itemsWorkInTheAirWhileAPluginListens() {
        assertEquals(0, denied(true, event -> assertTrue(event.isCancelled())) & ITEM);
        assertEquals(ITEM, denied(true, event -> event.setCancelled(true)) & ITEM);
        assertEquals(ITEM, denied(true, event -> event.setUseItemInHand(Event.Result.DENY)) & ITEM);
    }

    @Test
    void blockAndItemAreDeniedApart() {
        assertEquals(0, denied(false, event -> { }));
        assertEquals(BOTH, denied(false, event -> event.setCancelled(true)));
        assertEquals(BLOCK, denied(false, event -> event.setUseInteractedBlock(Event.Result.DENY)));
        assertEquals(ITEM, denied(false, event -> event.setUseItemInHand(Event.Result.DENY)));
    }
}
