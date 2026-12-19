package dev.magnetite.bridge.server;

import dev.magnetite.bridge.inventory.ItemCodec;
import dev.magnetite.bridge.map.MagnetiteMapView;
import io.papermc.paper.event.player.PlayerFailMoveEvent;
import io.papermc.paper.event.player.PlayerMapFilledEvent;
import org.bukkit.GameEvent;
import org.bukkit.Location;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.block.Block;
import org.bukkit.entity.Entity;
import org.bukkit.entity.Player;
import org.bukkit.entity.Vehicle;
import org.bukkit.event.server.MapInitializeEvent;
import org.bukkit.event.vehicle.VehicleBlockCollisionEvent;
import org.bukkit.event.vehicle.VehicleUpdateEvent;
import org.bukkit.event.world.GenericGameEvent;
import org.bukkit.inventory.ItemStack;
import org.bukkit.util.Vector;

/** Hook events of vehicles, maps, moves and vibrations. */
final class RoamHooks {

    static final int VEHICLE_BLOCK = 304;
    static final int VEHICLE_UPDATE = 305;
    static final int GAME_EVENT = 306;
    static final int MAP_FILLED = 307;
    static final int MAP_INIT = 308;
    static final int FAIL_MOVE = 309;

    private RoamHooks() {
    }

    static void add() {
        Hooks.on(VEHICLE_BLOCK, "VEHICLE_BLOCK", RoamHooks::bump, VehicleBlockCollisionEvent::getHandlerList);
        Hooks.on(VEHICLE_UPDATE, "VEHICLE_UPDATE", RoamHooks::update, VehicleUpdateEvent::getHandlerList);
        Hooks.on(GAME_EVENT, "GAME_EVENT", RoamHooks::gameEvent, GenericGameEvent::getHandlerList);
        Hooks.on(MAP_FILLED, "MAP_FILLED", RoamHooks::filled, PlayerMapFilledEvent::getHandlerList);
        Hooks.on(MAP_INIT, "MAP_INIT", RoamHooks::map, MapInitializeEvent::getHandlerList);
        Hooks.on(FAIL_MOVE, "FAIL_MOVE", RoamHooks::failMove, PlayerFailMoveEvent::getHandlerList);
    }

    // Vehicle, block and speed before the hit.
    private static byte[] bump(EventIn in) {
        Entity entity = in.entity();
        Block block = in.block();
        double[] speed = in.vec();
        if (entity instanceof Vehicle vehicle) {
            Hooks.call(in, new VehicleBlockCollisionEvent(vehicle, block, new Vector(speed[0], speed[1], speed[2])));
        }
        return Hooks.NONE;
    }

    // Vehicle.
    private static byte[] update(EventIn in) {
        if (in.entity() instanceof Vehicle vehicle) {
            Hooks.call(in, new VehicleUpdateEvent(vehicle));
        }
        return Hooks.NONE;
    }

    // Event, place, entity and radius. Result the radius.
    private static byte[] gameEvent(EventIn in) {
        NamespacedKey key = NamespacedKey.fromString(in.text());
        Location at = in.location().toBlockLocation();
        Entity entity = in.entity();
        int radius = in.i32();
        GameEvent kind = key == null ? null : Registry.GAME_EVENT.get(key);
        if (kind == null) {
            return Hooks.NONE;
        }
        GenericGameEvent event = Hooks.call(in, new GenericGameEvent(kind, at, entity, radius, false));
        return EventIn.result(event.isCancelled()).i32(event.getRadius()).toBytes();
    }

    // Player, empty map and filled map. Result the filled map.
    private static byte[] filled(EventIn in) {
        Player player = in.player(in.i32());
        ItemStack empty = in.item();
        ItemStack map = in.item();
        if (player == null) {
            return Hooks.NONE;
        }
        PlayerMapFilledEvent event = Hooks.call(in, new PlayerMapFilledEvent(player, empty, map));
        return EventIn.result(false).bytes(ItemCodec.encode(event.getCreatedMap())).toBytes();
    }

    // Map id.
    private static byte[] map(EventIn in) {
        MagnetiteMapView view = MagnetiteMapView.get(in.i32());
        if (view != null) {
            Hooks.call(in, new MapInitializeEvent(view));
        }
        return Hooks.NONE;
    }

    // Player, reason, whether it passes, whether it is logged, old place and new place. Result both choices.
    private static byte[] failMove(EventIn in) {
        Player player = in.player(in.i32());
        var reason = EventIn.named(PlayerFailMoveEvent.FailReason.class, in.text(),
                PlayerFailMoveEvent.FailReason.MOVED_WRONGLY);
        boolean allowed = in.flag();
        boolean warns = in.flag();
        Location from = in.rotated();
        Location to = in.rotated();
        if (player == null) {
            return Hooks.NONE;
        }
        var event = Hooks.call(in, new PlayerFailMoveEvent(player, reason, allowed, warns, from, to));
        return EventIn.result(false).i32(event.isAllowed() ? 1 : 0).i32(event.getLogWarning() ? 1 : 0).toBytes();
    }
}
