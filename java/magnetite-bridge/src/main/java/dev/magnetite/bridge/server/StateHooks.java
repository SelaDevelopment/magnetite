package dev.magnetite.bridge.server;

import com.destroystokyo.paper.loottable.LootableInventory;
import com.destroystokyo.paper.loottable.LootableInventoryReplenishEvent;
import dev.magnetite.bridge.entity.MagnetitePlayer;
import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.persistence.MagnetitePersistentDataContainer;
import io.papermc.paper.event.connection.configuration.PlayerConnectionReconfigureEvent;
import io.papermc.paper.event.server.AsyncServerDataFixerRemoveBlockEntityEvent;
import io.papermc.paper.math.BlockPosition;
import io.papermc.paper.math.Position;
import java.util.Set;
import net.kyori.adventure.key.Key;
import net.kyori.adventure.text.Component;
import org.bukkit.GameMode;
import org.bukkit.entity.Entity;
import org.bukkit.event.entity.EntityRemoveEvent;
import org.bukkit.event.player.PlayerGameModeChangeEvent;

/** Events about changed players and old chunks. */
final class StateHooks {

    static final int GAME_MODE = 342;
    static final int BLOCK_ENTITY_LOST = 343;
    static final int LOOT_REPLENISH = 344;
    static final int ENTITY_REMOVE = 346;

    // Events that run on chunk loading threads.
    static final Set<Integer> NETWORK = Set.of(BLOCK_ENTITY_LOST);

    private StateHooks() {
    }

    static void add() {
        Hooks.on(GAME_MODE, "GAME_MODE", StateHooks::gameMode, PlayerGameModeChangeEvent::getHandlerList);
        Hooks.on(BLOCK_ENTITY_LOST, "BLOCK_ENTITY_LOST", StateHooks::blockEntityLost,
                AsyncServerDataFixerRemoveBlockEntityEvent::getHandlerList);
        Hooks.on(LOOT_REPLENISH, "LOOT_REPLENISH", StateHooks::lootReplenish,
                LootableInventoryReplenishEvent::getHandlerList);
        Hooks.on(LoginHooks.RECONFIGURE, "RECONFIGURE", LoginHooks::reconfigure,
                PlayerConnectionReconfigureEvent::getHandlerList);
        Hooks.on(ENTITY_REMOVE, "ENTITY_REMOVE", StateHooks::entityRemove, EntityRemoveEvent::getHandlerList);
    }

    private static byte[] entityRemove(EventIn in) {
        Entity entity = in.entity();
        if (entity != null) {
            Hooks.call(in, new EntityRemoveEvent(entity,
                    EventIn.named(EntityRemoveEvent.Cause.class, in.text(), EntityRemoveEvent.Cause.DISCARD)));
        }
        return Hooks.NONE;
    }

    private static byte[] lootReplenish(EventIn in) {
        MagnetitePlayer player = in.player(in.i32());
        Object holder = in.flag() ? in.entity() : in.block().getState();
        boolean refused = in.flag();
        if (player == null || !(holder instanceof LootableInventory inventory)) {
            return EventIn.result(refused).toBytes();
        }
        LootableInventoryReplenishEvent event = new LootableInventoryReplenishEvent(player, inventory);
        event.setCancelled(refused);
        return EventIn.result(Hooks.call(in, event).isCancelled()).toBytes();
    }

    private static byte[] blockEntityLost(EventIn in) {
        Key world = Key.key(in.text());
        Key type = Key.key(in.text());
        BlockPosition at = Position.block(in.i32(), in.i32(), in.i32());
        Hooks.call(in, new AsyncServerDataFixerRemoveBlockEntityEvent(world, type, at,
                MagnetitePersistentDataContainer.fromNbt(Nbt.decodeCompound(in.in.bytes()))));
        return Hooks.NONE;
    }

    private static byte[] gameMode(EventIn in) {
        MagnetitePlayer player = in.player(in.i32());
        @SuppressWarnings("deprecation")
        GameMode mode = GameMode.getByValue(in.i32());
        String cause = in.text();
        if (player == null || mode == null) {
            return Hooks.NONE;
        }
        PlayerGameModeChangeEvent event = Hooks.call(in, new PlayerGameModeChangeEvent(player, mode,
                EventIn.named(PlayerGameModeChangeEvent.Cause.class, cause, PlayerGameModeChangeEvent.Cause.UNKNOWN),
                null));
        Component message = event.cancelMessage();
        return EventIn.result(event.isCancelled()).text(message == null ? "" : Text.toJson(message)).toBytes();
    }
}
