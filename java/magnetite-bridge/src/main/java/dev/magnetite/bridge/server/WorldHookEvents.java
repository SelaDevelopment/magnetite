package dev.magnetite.bridge.server;

import com.destroystokyo.paper.event.server.PaperServerListPingEvent;
import com.destroystokyo.paper.network.StatusClient;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.entity.MagnetiteDamageSource;
import dev.magnetite.bridge.entity.MagnetitePlayer;
import dev.magnetite.bridge.inventory.ItemCodec;
import dev.magnetite.bridge.world.KeyLootTable;
import dev.magnetite.bridge.world.LootRandom;
import dev.magnetite.bridge.world.Worlds;
import io.papermc.paper.event.player.PlayerItemFrameChangeEvent.ItemFrameChangeAction;
import io.papermc.paper.event.player.PlayerItemFrameChangeEvent;
import io.papermc.paper.loot.LootContextKeys;
import io.papermc.paper.math.Position;
import io.papermc.paper.world.WorldClock;
import io.papermc.paper.world.WorldClocks;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.net.SocketAddress;
import java.net.UnknownHostException;
import java.util.ArrayList;
import java.util.List;
import java.util.UUID;
import java.util.logging.Level;
import net.kyori.adventure.pointer.Pointers;
import net.kyori.adventure.text.Component;
import org.bukkit.Chunk;
import org.bukkit.Location;
import org.bukkit.NamespacedKey;
import org.bukkit.Raid;
import org.bukkit.Registry;
import org.bukkit.TreeType;
import org.bukkit.World;
import org.bukkit.block.Block;
import org.bukkit.block.BlockFace;
import org.bukkit.block.BlockState;
import org.bukkit.damage.DamageSource;
import org.bukkit.damage.DamageType;
import org.bukkit.entity.Entity;
import org.bukkit.entity.Hanging;
import org.bukkit.entity.ItemFrame;
import org.bukkit.entity.LightningStrike;
import org.bukkit.entity.LivingEntity;
import org.bukkit.entity.Player;
import org.bukkit.entity.Raider;
import org.bukkit.entity.Vehicle;
import org.bukkit.event.Event;
import org.bukkit.event.entity.EntityDismountEvent;
import org.bukkit.event.entity.EntityMountEvent;
import org.bukkit.event.hanging.HangingBreakByEntityEvent;
import org.bukkit.event.hanging.HangingBreakEvent;
import org.bukkit.event.hanging.HangingPlaceEvent;
import org.bukkit.event.raid.RaidFinishEvent;
import org.bukkit.event.raid.RaidSpawnWaveEvent;
import org.bukkit.event.raid.RaidStopEvent;
import org.bukkit.event.raid.RaidTriggerEvent;
import org.bukkit.event.vehicle.VehicleCreateEvent;
import org.bukkit.event.vehicle.VehicleDamageEvent;
import org.bukkit.event.vehicle.VehicleDestroyEvent;
import org.bukkit.event.vehicle.VehicleEnterEvent;
import org.bukkit.event.vehicle.VehicleEntityCollisionEvent;
import org.bukkit.event.vehicle.VehicleExitEvent;
import org.bukkit.event.vehicle.VehicleMoveEvent;
import org.bukkit.event.weather.LightningStrikeEvent;
import org.bukkit.event.weather.ThunderChangeEvent;
import org.bukkit.event.weather.WeatherChangeEvent;
import org.bukkit.event.world.ClockTimeSkipEvent;
import org.bukkit.event.world.EntitiesLoadEvent;
import org.bukkit.event.world.EntitiesUnloadEvent;
import org.bukkit.event.world.LootGenerateEvent;
import org.bukkit.event.world.PortalCreateEvent;
import org.bukkit.event.world.SpawnChangeEvent;
import org.bukkit.event.world.StructureGrowEvent;
import org.bukkit.event.world.TimeSkipEvent;
import org.bukkit.inventory.EquipmentSlot;
import org.bukkit.inventory.InventoryHolder;
import org.bukkit.inventory.ItemStack;
import org.bukkit.loot.LootContext;
import org.bukkit.util.CachedServerIcon;
import org.jspecify.annotations.Nullable;

/** Vehicle, hanging, weather, world, ping, raid, loot, item frame and chunk entity events. */
@SuppressWarnings({"deprecation", "removal"})
final class WorldHookEvents {

    private static final byte[] NONE = new byte[0];

    private WorldHookEvents() {
    }

    static byte[] handle(MagnetiteServer server, GameEvent kind, byte[] payload) {
        if (kind == GameEvent.BATCH) {
            return batch(server, payload);
        }
        if (kind == GameEvent.SERVER_PING) {
            return ping(server, payload);
        }
        EventIn e = new EventIn(server, payload);
        return switch (kind) {
            case VEHICLE -> vehicle(e);
            case VEHICLE_MOVE -> vehicleMove(e);
            case HANGING -> hanging(e);
            case WEATHER -> weather(e);
            case WORLD_CHANGE -> worldChange(e);
            case RAID -> raid(e);
            case LOOT_GENERATE -> lootGenerate(e);
            case ITEM_FRAME -> itemFrame(e);
            case CHUNK_ENTITIES -> chunkEntities(e);
            default -> NONE;
        };
    }

    // A container fill between its roll and its placement, with the loot to place as the answer.
    private static byte[] lootGenerate(EventIn e) {
        NamespacedKey key = NamespacedKey.fromString(e.text());
        int fill = e.i32();
        MagnetitePlayer opener = e.player(e.i32());
        Object at = e.flag() ? e.entity() : e.block().getState();
        InventoryHolder holder = at instanceof InventoryHolder h ? h : null;
        double[] origin = e.vec();
        float luck = (float) e.f64();
        int n = e.i32();
        List<ItemStack> loot = new ArrayList<>(Math.max(n, 0));
        for (int i = 0; i < n; i++) {
            loot.add(e.item());
        }
        if (key == null) {
            return NONE;
        }
        LootContext.Builder context = LootContext.builder(e.world).withRandom(new LootRandom(key, fill)).luck(luck)
                .with(LootContextKeys.ORIGIN, Position.fine(origin[0], origin[1], origin[2]));
        if (opener != null) {
            context.with(LootContextKeys.THIS_ENTITY, opener);
        }
        LootGenerateEvent event = new LootGenerateEvent(e.world, opener, holder, new KeyLootTable(key),
                context.build(), loot, false);
        call(e, event);
        if (event.isCancelled()) {
            return new byte[] {1};
        }
        return KeyLootTable.items(new Wire.Writer().raw(new byte[] {0}), event.getLoot()).toBytes();
    }

    private static void call(EventIn e, Event event) {
        e.server.plugins().callEvent(event);
    }

    // A count, then the kind and bytes of each queued record. Results are dropped.
    private static byte[] batch(MagnetiteServer server, byte[] payload) {
        Wire.Reader in = new Wire.Reader(payload);
        int n = in.i32();
        for (int i = 0; i < n; i++) {
            GameEvent kind = GameEvent.of(in.i32());
            byte[] record = in.bytes();
            if (kind == null) {
                continue;
            }
            try {
                switch (kind) {
                    case VEHICLE_MOVE, VEHICLE, HANGING, WEATHER, WORLD_CHANGE, RAID -> handle(server, kind, record);
                    case BLOCK_SPREAD, BLOCK_FORM, BLOCK_GROW, BLOCK_FADE, BLOCK_IGNITE, BLOCK_PHYSICS, BLOCK_DISPENSE,
                            BLOCK_FERTILIZE, BLOCK_CAN_BUILD, FLUID_LEVEL, SPONGE_ABSORB, MOISTURE_CHANGE, NOTE_PLAY ->
                            BlockHookEvents.handle(server, kind, record);
                    default -> EntityHookEvents.handle(server, kind, record);
                }
            } catch (RuntimeException ex) {
                server.getLogger().log(Level.SEVERE, "Batched event " + kind + " failed", ex);
            }
        }
        return NONE;
    }

    static DamageType damageType(String key) {
        NamespacedKey k = NamespacedKey.fromString(key);
        try {
            DamageType type = k == null ? null : Registry.DAMAGE_TYPE.get(k);
            return type != null ? type : DamageType.GENERIC;
        } catch (RuntimeException ex) {
            return DamageType.GENERIC;
        }
    }

    static DamageSource source(String key, @Nullable Entity attacker, Location at) {
        return new MagnetiteDamageSource(damageType(key), attacker, attacker, at,
                Pointers.empty());
    }

    // Sub kind, the vehicle, then the fields of each kind as the ABI document lists them.
    private static byte[] vehicle(EventIn e) {
        int sub = e.i32();
        Entity entity = e.entity();
        if (sub == 2) {
            return mount(e, entity, e.entity());
        }
        if (sub == 3) {
            return dismount(e, entity, e.entity(), e.flag());
        }
        if (!(entity instanceof Vehicle vehicle)) {
            return NONE;
        }
        switch (sub) {
            case 0 -> {
                VehicleCreateEvent event = new VehicleCreateEvent(vehicle);
                call(e, event);
                return EventIn.result(event.isCancelled()).toBytes();
            }
            case 1 -> {
                Entity attacker = e.entity();
                DamageSource source = source(e.text(), attacker, vehicle.getLocation());
                VehicleDestroyEvent event = new VehicleDestroyEvent(vehicle, source, attacker);
                call(e, event);
                return EventIn.result(event.isCancelled()).toBytes();
            }
            case 4 -> {
                Entity attacker = e.entity();
                DamageSource source = source(e.text(), attacker, vehicle.getLocation());
                double damage = e.f64();
                VehicleDamageEvent event = new VehicleDamageEvent(vehicle, source, attacker, damage);
                call(e, event);
                return EventIn.dbl(EventIn.result(event.isCancelled()), event.getDamage()).toBytes();
            }
            default -> {
                Entity other = e.entity();
                if (other == null) {
                    return NONE;
                }
                VehicleEntityCollisionEvent event = new VehicleEntityCollisionEvent(vehicle, other);
                call(e, event);
                int bits = (event.isCollisionCancelled() ? 2 : 0) | (event.isPickupCancelled() ? 4 : 0);
                return EventIn.result(event.isCancelled(), bits).toBytes();
            }
        }
    }

    // Vehicles ask about living riders first, then every entity asks about every rider.
    private static byte[] mount(EventIn e, @Nullable Entity mount, @Nullable Entity rider) {
        if (mount == null || rider == null) {
            return NONE;
        }
        if (mount instanceof Vehicle vehicle && rider instanceof LivingEntity) {
            VehicleEnterEvent event = new VehicleEnterEvent(vehicle, rider);
            call(e, event);
            if (event.isCancelled()) {
                return EventIn.result(true).toBytes();
            }
        }
        EntityMountEvent event = new EntityMountEvent(rider, mount);
        call(e, event);
        return EventIn.result(event.isCancelled()).toBytes();
    }

    private static byte[] dismount(EventIn e, @Nullable Entity mount, @Nullable Entity rider, boolean cancellable) {
        if (mount == null || rider == null) {
            return NONE;
        }
        if (mount instanceof Vehicle vehicle && rider instanceof LivingEntity living) {
            VehicleExitEvent event = new VehicleExitEvent(vehicle, living, cancellable);
            call(e, event);
            if (cancellable && event.isCancelled()) {
                return EventIn.result(true).toBytes();
            }
        }
        EntityDismountEvent event = new EntityDismountEvent(rider, mount, cancellable);
        call(e, event);
        return EventIn.result(event.isCancelled()).toBytes();
    }

    // The frame, the player, what it does and the item. Bit 2 when a listener set another item, which follows.
    private static byte[] itemFrame(EventIn e) {
        Entity entity = e.entity();
        MagnetitePlayer player = e.player(e.i32());
        ItemFrameChangeAction action = ItemFrameChangeAction.values()[e.i32()];
        ItemStack item = e.item();
        if (!(entity instanceof ItemFrame frame) || player == null) {
            return NONE;
        }
        PlayerItemFrameChangeEvent event = new PlayerItemFrameChangeEvent(player, frame, item.clone(), action);
        call(e, event);
        if (event.isCancelled() || event.getItemStack().equals(item)) {
            return EventIn.result(event.isCancelled()).toBytes();
        }
        return EventIn.result(false, 2).bytes(ItemCodec.encode(event.getItemStack())).toBytes();
    }

    // Chunk, whether it loaded, and the ids of its entities.
    private static byte[] chunkEntities(EventIn e) {
        Chunk chunk = e.world.getChunkAt(e.i32(), e.i32());
        boolean loaded = e.flag();
        List<Entity> entities = new ArrayList<>();
        for (int n = e.i32(); n > 0; n--) {
            Entity entity = e.byId(e.i32());
            if (entity != null) {
                entities.add(entity);
            }
        }
        call(e, loaded ? new EntitiesLoadEvent(chunk, entities) : new EntitiesUnloadEvent(chunk, entities));
        return NONE;
    }

    // The vehicle, then from and to with yaw and pitch. Always batched, never cancelled.
    private static byte[] vehicleMove(EventIn e) {
        Entity entity = e.entity();
        Location from = e.rotated();
        Location to = e.rotated();
        if (entity instanceof Vehicle vehicle) {
            call(e, new VehicleMoveEvent(vehicle, from, to));
        }
        return NONE;
    }

    // Sub kind 0 is place with player, block, face and item, 1 is break with cause. Result cancel.
    private static byte[] hanging(EventIn e) {
        int sub = e.i32();
        Entity entity = e.entity();
        if (sub == 0) {
            MagnetitePlayer player = e.player(e.i32());
            Block block = e.block();
            BlockFace face = EventIn.face(e.i32());
            EquipmentSlot hand = e.i32() == 1 ? EquipmentSlot.OFF_HAND : EquipmentSlot.HAND;
            ItemStack item = e.item();
            if (!(entity instanceof Hanging hanging)) {
                return NONE;
            }
            HangingPlaceEvent event = new HangingPlaceEvent(hanging, player, block, face, hand, item);
            call(e, event);
            return EventIn.result(event.isCancelled()).toBytes();
        }
        HangingBreakEvent.RemoveCause cause = EventIn.named(HangingBreakEvent.RemoveCause.class, e.text(),
                HangingBreakEvent.RemoveCause.DEFAULT);
        Entity remover = e.entity();
        String type = e.text();
        if (!(entity instanceof Hanging hanging)) {
            return NONE;
        }
        HangingBreakEvent event = remover != null
                ? new HangingBreakByEntityEvent(hanging, remover, source(type, remover, hanging.getLocation()), cause)
                : new HangingBreakEvent(hanging, cause);
        call(e, event);
        return EventIn.result(event.isCancelled()).toBytes();
    }

    // Sub kind 0 weather, 1 thunder with new state and cause, 2 lightning bolt. Result cancel.
    private static byte[] weather(EventIn e) {
        int sub = e.i32();
        if (sub == 2) {
            Entity bolt = e.entity();
            LightningStrikeEvent.Cause cause = EventIn.named(LightningStrikeEvent.Cause.class, e.text(),
                    LightningStrikeEvent.Cause.UNKNOWN);
            if (!(bolt instanceof LightningStrike strike)) {
                return NONE;
            }
            LightningStrikeEvent event = new LightningStrikeEvent(e.world, strike, cause);
            call(e, event);
            return EventIn.result(event.isCancelled()).toBytes();
        }
        boolean to = e.flag();
        String cause = e.text();
        if (sub == 1) {
            ThunderChangeEvent event = new ThunderChangeEvent(e.world, to,
                    EventIn.named(ThunderChangeEvent.Cause.class, cause, ThunderChangeEvent.Cause.UNKNOWN));
            call(e, event);
            return EventIn.result(event.isCancelled()).toBytes();
        }
        WeatherChangeEvent event = new WeatherChangeEvent(e.world, to,
                EventIn.named(WeatherChangeEvent.Cause.class, cause, WeatherChangeEvent.Cause.UNKNOWN));
        call(e, event);
        return EventIn.result(event.isCancelled()).toBytes();
    }

    private static List<BlockState> states(EventIn e) {
        int n = e.i32();
        List<BlockState> out = new ArrayList<>(Math.max(n, 0));
        for (int i = 0; i < n; i++) {
            out.add(e.blockState());
        }
        return out;
    }

    // A world clock of the dimension, the overworld clock for every world with a day cycle.
    private static WorldClock clock(EventIn e) {
        return e.world.getEnvironment() == World.Environment.THE_END ? WorldClocks.THE_END
                : WorldClocks.OVERWORLD;
    }

    // Sub kind 0 structure grow, 1 portal create, 2 spawn change or 3 time skip.
    private static byte[] worldChange(EventIn e) {
        int sub = e.i32();
        switch (sub) {
            case 0 -> {
                Location at = e.block().getLocation();
                TreeType species = EventIn.named(TreeType.class, e.text(), TreeType.TREE);
                boolean bonemeal = e.flag();
                MagnetitePlayer player = e.player(e.i32());
                List<BlockState> blocks = states(e);
                StructureGrowEvent event = new StructureGrowEvent(at, species, bonemeal, player, blocks);
                call(e, event);
                Wire.Writer out = EventIn.result(event.isCancelled()).i32(event.getBlocks().size());
                for (BlockState s : event.getBlocks()) {
                    out.i32(s.getX()).i32(s.getY()).i32(s.getZ()).i32(EventIn.stateOf(s));
                }
                return out.toBytes();
            }
            case 1 -> {
                PortalCreateEvent.CreateReason reason = EventIn.named(PortalCreateEvent.CreateReason.class, e.text(),
                        PortalCreateEvent.CreateReason.FIRE);
                Entity entity = e.byId(e.i32());
                List<BlockState> blocks = states(e);
                PortalCreateEvent event = new PortalCreateEvent(blocks, e.world, entity, reason);
                call(e, event);
                return EventIn.result(event.isCancelled()).toBytes();
            }
            case 2 -> {
                call(e, new SpawnChangeEvent(e.world, e.rotated()));
                return NONE;
            }
            default -> {
                ClockTimeSkipEvent.SkipReason reason = EventIn.named(
                        ClockTimeSkipEvent.SkipReason.class, e.text(),
                        ClockTimeSkipEvent.SkipReason.CUSTOM);
                long amount = e.i64();
                TimeSkipEvent event = new TimeSkipEvent(e.world, clock(e), reason, amount);
                call(e, event);
                return EventIn.result(event.isCancelled()).i64(event.getSkipAmount()).toBytes();
            }
        }
    }

    private static List<Player> players(EventIn e) {
        int n = e.i32();
        List<Player> out = new ArrayList<>();
        for (int i = 0; i < n; i++) {
            MagnetitePlayer p = e.player(e.i32());
            if (p != null) {
                out.add(p);
            }
        }
        return out;
    }

    // Sub kind, raid record, then 0 trigger, 1 wave, 2 finish or 3 stop. Result cancel on trigger.
    private static byte[] raid(EventIn e) {
        int sub = e.i32();
        Raid raid = Worlds.raid(e.world, e.in);
        switch (sub) {
            case 0 -> {
                MagnetitePlayer player = e.player(e.i32());
                if (player == null) {
                    return NONE;
                }
                RaidTriggerEvent event = new RaidTriggerEvent(raid, e.world, player);
                call(e, event);
                return EventIn.result(event.isCancelled()).toBytes();
            }
            case 1 -> {
                Entity leader = e.byId(e.i32());
                int n = e.i32();
                List<Raider> raiders = new ArrayList<>();
                for (int i = 0; i < n; i++) {
                    if (e.byId(e.i32()) instanceof Raider r) {
                        raiders.add(r);
                    }
                }
                Raider head = leader instanceof Raider r ? r : raiders.isEmpty() ? null : raiders.getFirst();
                if (head != null) {
                    call(e, new RaidSpawnWaveEvent(raid, e.world, head, raiders));
                }
                return NONE;
            }
            case 2 -> {
                call(e, new RaidFinishEvent(raid, e.world, players(e)));
                return NONE;
            }
            default -> {
                RaidStopEvent.Reason reason = EventIn.named(RaidStopEvent.Reason.class, e.text(),
                        RaidStopEvent.Reason.NOT_IN_VILLAGE);
                call(e, new RaidStopEvent(raid, e.world, reason));
                return NONE;
            }
        }
    }

    /** A server icon as the data text of the status answer. */
    record Icon(@Nullable String data) implements CachedServerIcon {
        @Override
        public @Nullable String getData() {
            return data;
        }
    }

    private static InetSocketAddress address(byte[] ip, int port) {
        try {
            return new InetSocketAddress(InetAddress.getByAddress(ip), port);
        } catch (UnknownHostException ex) {
            return InetSocketAddress.createUnresolved("0.0.0.0", port);
        }
    }

    // Runs on a network thread. Address, protocol, motd, counts, version, favicon, contact and sample.
    private static byte[] ping(MagnetiteServer server, byte[] payload) {
        Wire.Reader in = new Wire.Reader(payload);
        InetSocketAddress remote = address(in.bytes(), in.i32());
        String host = in.text();
        int hostPort = in.i32();
        int clientProtocol = in.i32();
        Component motd = Text.fromJson(in.text());
        int online = in.i32();
        int max = in.i32();
        String version = in.text();
        int protocol = in.i32();
        String favicon = in.text();
        String contact = in.text();
        int n = in.i32();
        List<PaperServerListPingEvent.ListedPlayerInfo> sample = new ArrayList<>();
        for (int i = 0; i < n; i++) {
            String name = in.text();
            sample.add(new PaperServerListPingEvent.ListedPlayerInfo(name, new UUID(in.i64(), in.i64())));
        }
        InetSocketAddress virtual = host.isEmpty() ? null : InetSocketAddress.createUnresolved(host, hostPort);
        StatusClient client = new StatusClient() {
            @Override
            public SocketAddress getSocketAddress() {
                return remote;
            }

            @Override
            public InetSocketAddress getAddress() {
                return remote;
            }

            @Override
            public int getProtocolVersion() {
                return clientProtocol;
            }

            @Override
            public @Nullable InetSocketAddress getVirtualHost() {
                return virtual;
            }
        };
        PaperServerListPingEvent event = new PaperServerListPingEvent(client, motd, online, max, version, protocol,
                favicon.isEmpty() ? null : new Icon(favicon), contact.isEmpty() ? null : contact);
        event.getListedPlayers().addAll(sample);
        server.plugins().callEvent(event);
        Wire.Writer out = EventIn.result(event.isCancelled(), event.shouldHidePlayers() ? 2 : 0)
                .text(Text.toJson(event.motd())).i32(event.getNumPlayers()).i32(event.getMaxPlayers())
                .text(event.getVersion()).i32(event.getProtocolVersion());
        CachedServerIcon icon = event.getServerIcon();
        String data = icon == null ? null : icon.getData();
        out.text(data == null ? "" : data);
        String shown = event.getContact();
        out.text(shown == null ? "" : shown);
        List<PaperServerListPingEvent.ListedPlayerInfo> listed = event.getListedPlayers();
        out.i32(listed.size());
        for (PaperServerListPingEvent.ListedPlayerInfo p : listed) {
            out.text(p.name()).i64(p.id().getMostSignificantBits()).i64(p.id().getLeastSignificantBits());
        }
        return out.toBytes();
    }
}
