package dev.magnetite.bridge.server;

import com.destroystokyo.paper.event.entity.EntityTeleportEndGatewayEvent;
import com.destroystokyo.paper.event.player.PlayerTeleportEndGatewayEvent;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.world.MagnetiteWorld;
import io.papermc.paper.event.entity.EntityInsideBlockEvent;
import io.papermc.paper.event.entity.EntityPortalReadyEvent;
import org.bukkit.Location;
import org.bukkit.PortalType;
import org.bukkit.block.Block;
import org.bukkit.block.BlockFace;
import org.bukkit.block.EndGateway;
import org.bukkit.entity.Entity;
import org.bukkit.entity.Player;
import org.bukkit.event.Cancellable;
import org.bukkit.event.Event;
import org.bukkit.event.block.Action;
import org.bukkit.event.block.BlockRedstoneEvent;
import org.bukkit.event.entity.EntityInteractEvent;
import org.bukkit.event.entity.EntityPortalEnterEvent;
import org.bukkit.event.entity.EntityPortalEvent;
import org.bukkit.event.entity.EntityPortalExitEvent;
import org.bukkit.event.entity.EntityTeleportEvent;
import org.bukkit.event.player.PlayerInteractEvent;
import org.bukkit.event.player.PlayerPortalEvent;
import org.bukkit.event.player.PlayerTeleportEvent;
import org.bukkit.event.player.PlayerTeleportEvent.TeleportCause;
import org.bukkit.util.Vector;
import org.jspecify.annotations.Nullable;

/** Hook events of blocks that react to a touch or to power and of portals. */
final class TouchHooks {

    static final int PHYSICAL = 267;
    static final int BLOCK_REDSTONE = 268;
    static final int INSIDE_BLOCK = 269;
    static final int PORTAL_ENTER = 270;
    static final int PORTAL_READY = 271;
    static final int PORTAL_TRAVEL = 272;
    static final int GATEWAY_TRAVEL = 273;
    static final int PORTAL_EXIT = 274;

    private TouchHooks() {
    }

    static void add() {
        Hooks.on(PHYSICAL, "PHYSICAL", TouchHooks::physical, PlayerInteractEvent::getHandlerList,
                EntityInteractEvent::getHandlerList);
        Hooks.on(BLOCK_REDSTONE, "BLOCK_REDSTONE", TouchHooks::redstone, BlockRedstoneEvent::getHandlerList);
        Hooks.on(INSIDE_BLOCK, "INSIDE_BLOCK", TouchHooks::inside, EntityInsideBlockEvent::getHandlerList);
        Hooks.on(PORTAL_ENTER, "PORTAL_ENTER", TouchHooks::enter, EntityPortalEnterEvent::getHandlerList);
        Hooks.on(PORTAL_READY, "PORTAL_READY", TouchHooks::ready, EntityPortalReadyEvent::getHandlerList);
        Hooks.on(PORTAL_TRAVEL, "PORTAL_TRAVEL", TouchHooks::travel, PlayerPortalEvent::getHandlerList,
                EntityPortalEvent::getHandlerList);
        Hooks.on(GATEWAY_TRAVEL, "GATEWAY_TRAVEL", TouchHooks::gateway, PlayerTeleportEvent::getHandlerList,
                EntityTeleportEvent::getHandlerList);
        Hooks.on(PORTAL_EXIT, "PORTAL_EXIT", TouchHooks::exit, EntityPortalExitEvent::getHandlerList);
    }

    private static <E extends Event & Cancellable> byte[] ask(EventIn in, E event) {
        Hooks.call(in, event);
        return EventIn.result(event.isCancelled()).toBytes();
    }

    // Entity and block.
    private static byte[] physical(EventIn in) {
        Entity entity = in.entity();
        Block block = in.block();
        if (entity instanceof Player player) {
            PlayerInteractEvent event = new PlayerInteractEvent(player, Action.PHYSICAL, null, block, BlockFace.SELF, null);
            Hooks.call(in, event);
            return EventIn.result(event.useInteractedBlock() == Event.Result.DENY).toBytes();
        }
        return entity == null ? Hooks.NONE : ask(in, new EntityInteractEvent(entity, block));
    }

    // Block, old and new power. Result the power to use.
    private static byte[] redstone(EventIn in) {
        BlockRedstoneEvent event = new BlockRedstoneEvent(in.block(), in.i32(), in.i32());
        Hooks.call(in, event);
        return EventIn.result(false).i32(event.getNewCurrent()).toBytes();
    }

    // Entity and block.
    private static byte[] inside(EventIn in) {
        Entity entity = in.entity();
        return entity == null ? Hooks.NONE : ask(in, new EntityInsideBlockEvent(entity, in.block()));
    }

    private static PortalType type(int kind) {
        return switch (kind) {
            case 0 -> PortalType.NETHER;
            case 1 -> PortalType.ENDER;
            default -> PortalType.END_GATEWAY;
        };
    }

    // Entity, kind of portal and block.
    private static byte[] enter(EventIn in) {
        Entity entity = in.entity();
        PortalType type = type(in.i32());
        return entity == null ? Hooks.NONE
                : ask(in, new EntityPortalEnterEvent(entity, in.block().getLocation(), type));
    }

    // Entity, kind of portal and target world. Result the world to go to.
    private static byte[] ready(EventIn in) {
        Entity entity = in.entity();
        PortalType type = type(in.i32());
        MagnetiteWorld to = in.server.world(in.i32());
        if (entity == null) {
            return Hooks.NONE;
        }
        EntityPortalReadyEvent event = new EntityPortalReadyEvent(entity, to, type);
        Hooks.call(in, event);
        boolean refused = event.isCancelled() || !(event.getTargetWorld() instanceof MagnetiteWorld);
        Wire.Writer out = EventIn.result(refused);
        return event.getTargetWorld() instanceof MagnetiteWorld target ? out.i32(target.rustId()).toBytes()
                : out.toBytes();
    }

    private static Location target(EventIn in) {
        MagnetiteWorld world = in.server.world(in.i32());
        Location to = in.rotated();
        to.setWorld(world);
        return to;
    }

    // World, position and rotation. Null when the target is gone.
    private static Wire.@Nullable Writer target(Wire.Writer out, @Nullable Location to) {
        if (to == null || !(to.getWorld() instanceof MagnetiteWorld world)) {
            return null;
        }
        out.i32(world.rustId());
        for (double v : new double[] {to.getX(), to.getY(), to.getZ(), to.getYaw(), to.getPitch()}) {
            EventIn.dbl(out, v);
        }
        return out;
    }

    private static Vector vector(EventIn in) {
        double[] v = in.vec();
        return new Vector(v[0], v[1], v[2]);
    }

    private static byte[] refused() {
        return EventIn.result(true).toBytes();
    }

    // Entity, kind of portal, target, search radius, whether a portal may be built and how far away.
    private static byte[] travel(EventIn in) {
        Entity entity = in.entity();
        int kind = in.i32();
        Location to = target(in);
        int search = in.i32();
        boolean create = in.flag();
        int room = in.i32();
        if (entity == null) {
            return Hooks.NONE;
        }
        Location from = entity.getLocation();
        if (entity instanceof Player player) {
            TeleportCause cause = kind == 0 ? TeleportCause.NETHER_PORTAL : TeleportCause.END_PORTAL;
            PlayerPortalEvent event = new PlayerPortalEvent(player, from, to, cause, search, create, room);
            Hooks.call(in, event);
            return exit(event.isCancelled(), event.getTo(), event.getSearchRadius(), event.getCanCreatePortal(),
                    event.getCreationRadius());
        }
        EntityPortalEvent event = new EntityPortalEvent(entity, from, to, search, create, room, type(kind));
        Hooks.call(in, event);
        return exit(event.isCancelled(), event.getTo(), event.getSearchRadius(), event.getCanCreatePortal(),
                event.getCreationRadius());
    }

    private static byte[] exit(boolean cancelled, @Nullable Location to, int search, boolean create, int room) {
        Wire.Writer out = cancelled ? null : target(EventIn.result(false), to);
        return out == null ? refused() : out.i32(search).i32(create ? 1 : 0).i32(room).toBytes();
    }

    // Entity, gateway block and target. Result the target to use.
    private static byte[] gateway(EventIn in) {
        Entity entity = in.entity();
        Block block = in.block();
        Location to = target(in);
        if (entity == null || !(block.getState() instanceof EndGateway gate)) {
            return Hooks.NONE;
        }
        Location from = entity.getLocation();
        boolean cancelled;
        Location result;
        if (entity instanceof Player player) {
            PlayerTeleportEndGatewayEvent event = new PlayerTeleportEndGatewayEvent(player, from, to, gate);
            Hooks.call(in, event);
            cancelled = event.isCancelled();
            result = event.getTo();
        } else {
            EntityTeleportEndGatewayEvent event = new EntityTeleportEndGatewayEvent(entity, from, to, gate);
            Hooks.call(in, event);
            cancelled = event.isCancelled();
            result = event.getTo();
        }
        Wire.Writer out = cancelled ? null : target(EventIn.result(false), result);
        return out == null ? refused() : out.toBytes();
    }

    // Entity, target and the speed before and after. Result the target and speed to use.
    private static byte[] exit(EventIn in) {
        Entity entity = in.entity();
        Location to = target(in);
        Vector before = vector(in);
        Vector speed = vector(in);
        if (entity == null) {
            return Hooks.NONE;
        }
        EntityPortalExitEvent event = new EntityPortalExitEvent(entity, entity.getLocation(), to.clone(), before, speed);
        Hooks.call(in, event);
        Location there = event.isCancelled() ? null : event.getTo();
        Vector after = event.getAfter();
        if (there == null) {
            // A refused exit keeps the place and the speed the entity had.
            there = event.getFrom().clone();
            there.setWorld(to.getWorld());
            after = event.getBefore();
        }
        Wire.Writer out = target(EventIn.result(false), there);
        if (out == null) {
            return Hooks.NONE;
        }
        for (double d : new double[] {after.getX(), after.getY(), after.getZ()}) {
            EventIn.dbl(out, d);
        }
        return out.toBytes();
    }
}
