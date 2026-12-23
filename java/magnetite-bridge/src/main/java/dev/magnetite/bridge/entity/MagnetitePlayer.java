package dev.magnetite.bridge.entity;

import com.destroystokyo.paper.ClientOption;
import com.destroystokyo.paper.profile.PlayerProfile;
import com.google.common.base.Preconditions;
import dev.magnetite.bridge.Abi;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Native;
import dev.magnetite.bridge.ServerThread;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.command.SignedArguments;
import dev.magnetite.bridge.inventory.ItemCodec;
import dev.magnetite.bridge.inventory.LiveStack;
import dev.magnetite.bridge.inventory.MagnetiteInventory;
import dev.magnetite.bridge.inventory.MagnetiteInventoryView;
import dev.magnetite.bridge.inventory.MagnetitePlayerInventory;
import dev.magnetite.bridge.inventory.MenuTop;
import dev.magnetite.bridge.inventory.MenuViews;
import dev.magnetite.bridge.inventory.PluginMenu;
import dev.magnetite.bridge.map.MapPusher;
import dev.magnetite.bridge.scheduler.MagnetiteEntityScheduler;
import dev.magnetite.bridge.scoreboard.MagnetiteScoreboard;
import dev.magnetite.bridge.server.BungeeText;
import dev.magnetite.bridge.server.MagnetiteAdvancementProgress;
import dev.magnetite.bridge.server.MagnetiteServer;
import dev.magnetite.bridge.server.MagnetiteUnsafe;
import dev.magnetite.bridge.server.Text;
import dev.magnetite.bridge.world.Effects;
import dev.magnetite.bridge.world.LegacyData;
import dev.magnetite.bridge.world.MagnetiteWorld;
import dev.magnetite.bridge.world.StateBlockData;
import dev.magnetite.bridge.world.Worlds;
import io.papermc.paper.connection.PlayerGameConnection;
import io.papermc.paper.entity.LookAnchor;
import io.papermc.paper.entity.PlayerPostEffects;
import io.papermc.paper.entity.TeleportFlag;
import io.papermc.paper.math.Position;
import io.papermc.paper.threadedregions.scheduler.EntityScheduler;
import io.papermc.paper.world.damagesource.CombatTracker;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.net.SocketAddress;
import java.net.UnknownHostException;
import java.nio.charset.StandardCharsets;
import java.time.Duration;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collection;
import java.util.Collections;
import java.util.IdentityHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Objects;
import java.util.Set;
import java.util.UUID;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.ConcurrentLinkedDeque;
import java.util.concurrent.ThreadLocalRandom;
import java.util.function.Consumer;
import java.util.logging.Logger;
import net.kyori.adventure.bossbar.BossBar;
import net.kyori.adventure.chat.ChatType;
import net.kyori.adventure.chat.SignedMessage;
import net.kyori.adventure.key.Key;
import net.kyori.adventure.resource.ResourcePackRequest;
import net.kyori.adventure.sound.Sound;
import net.kyori.adventure.sound.SoundStop;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.format.NamedTextColor;
import net.kyori.adventure.text.serializer.gson.GsonComponentSerializer;
import net.kyori.adventure.title.Title;
import net.kyori.adventure.title.TitlePart;
import net.md_5.bungee.api.ChatMessageType;
import net.md_5.bungee.api.chat.BaseComponent;
import net.minecraft.server.level.ServerPlayer;
import org.bukkit.ChatColor;
import org.bukkit.FluidCollisionMode;
import org.bukkit.GameMode;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.OfflinePlayer;
import org.bukkit.Particle;
import org.bukkit.Server;
import org.bukkit.ServerLinks;
import org.bukkit.SoundCategory;
import org.bukkit.World;
import org.bukkit.WorldBorder;
import org.bukkit.advancement.Advancement;
import org.bukkit.advancement.AdvancementProgress;
import org.bukkit.attribute.Attribute;
import org.bukkit.attribute.AttributeInstance;
import org.bukkit.block.Block;
import org.bukkit.block.BlockFace;
import org.bukkit.block.BlockState;
import org.bukkit.block.data.BlockData;
import org.bukkit.craftbukkit.entity.CraftPlayer;
import org.bukkit.craftbukkit.persistence.CraftPersistentDataContainer;
import org.bukkit.damage.DamageSource;
import org.bukkit.entity.Entity;
import org.bukkit.entity.EntityType;
import org.bukkit.entity.LivingEntity;
import org.bukkit.entity.Player;
import org.bukkit.event.inventory.InventoryCloseEvent;
import org.bukkit.event.inventory.InventoryOpenEvent;
import org.bukkit.event.player.PlayerGameModeChangeEvent;
import org.bukkit.event.player.PlayerKickEvent;
import org.bukkit.event.player.PlayerResourcePackStatusEvent;
import org.bukkit.event.player.PlayerTeleportEvent.TeleportCause;
import org.bukkit.event.player.PlayerTeleportEvent;
import org.bukkit.inventory.EntityEquipment;
import org.bukkit.inventory.Inventory;
import org.bukkit.inventory.InventoryView;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.PlayerInventory;
import org.bukkit.metadata.MetadataValue;
import org.bukkit.permissions.PermissibleBase;
import org.bukkit.permissions.Permission;
import org.bukkit.permissions.PermissionAttachment;
import org.bukkit.permissions.PermissionAttachmentInfo;
import org.bukkit.persistence.PersistentDataContainer;
import org.bukkit.plugin.Plugin;
import org.bukkit.plugin.messaging.StandardMessenger;
import org.bukkit.potion.PotionEffect;
import org.bukkit.potion.PotionEffectType;
import org.bukkit.scoreboard.Scoreboard;
import org.bukkit.util.BoundingBox;
import org.bukkit.util.RayTraceResult;
import org.bukkit.util.Vector;
import org.jspecify.annotations.Nullable;

/** One online player backed by a Rust entity id. */
@SuppressWarnings({"deprecation", "removal"})
public final class MagnetitePlayer extends CraftPlayer {

    private static final Logger LOGGER = Logger.getLogger("Magnetite");
    private static volatile boolean warnedPluginMessage;

    private final Server server;
    private volatile @Nullable Component kickLeaveMessage;
    private final Map<String, CompletableFuture<byte @Nullable []>> cookieWaits = new ConcurrentHashMap<>();
    private final World world;
    private final int id;
    private final String name;
    private final UUID uuid;
    private final OfflinePlayerStore accounts;
    private final PlayerMetadataStore metadata;
    private final MagnetiteEntityScheduler scheduler;
    private final Player.Spigot spigot = new PlayerSpigot();
    private final Set<String> channels = ConcurrentHashMap.newKeySet();
    private volatile boolean online = true;
    private volatile @Nullable Component displayName;
    private volatile @Nullable Component playerListName;
    private volatile @Nullable Component listHeader;
    private volatile @Nullable Component listFooter;

    // Also kept in step with writes.
    private volatile GameMode gameMode;
    private volatile @Nullable GameMode previousGameMode;
    private volatile double health = 20;
    private volatile int foodLevel = 20;
    private volatile float saturation = 5;
    private volatile float exhaustion;
    private volatile int level;
    private volatile float exp;
    private volatile int totalExperience;
    private volatile boolean allowFlight;
    private volatile boolean flying;
    private volatile float walkSpeed = 0.2f;
    private volatile float flySpeed = 0.1f;
    private volatile @Nullable Location compassTarget;
    private final BorderView ownBorder;
    private volatile @Nullable Scoreboard scoreboard;
    // Set once the player spawned.
    private volatile boolean joined;
    private volatile boolean entered;
    // Last operator state Java saw.
    private volatile int seenOp = -1;
    private volatile @Nullable InetSocketAddress address;
    private final Map<BossBar, BarView> bossBars = Collections.synchronizedMap(new IdentityHashMap<>());
    // Built on first use.
    private volatile @Nullable MagnetitePlayerInventory inventory;
    private volatile @Nullable MagnetiteInventory enderChest;
    // Built on first use from the saved BukkitValues.
    private volatile @Nullable CraftPersistentDataContainer persistentData;

    /** Wraps a Rust player. */
    public MagnetitePlayer(Server server, World world, int id, String name, UUID uuid, long startTick,
            OfflinePlayerStore accounts, PlayerMetadataStore metadata) {
        this.server = server;
        this.world = world;
        this.id = id;
        this.ownBorder = new BorderView(id);
        this.name = name;
        this.uuid = uuid;
        this.accounts = accounts;
        this.metadata = metadata;
        this.scheduler = new MagnetiteEntityScheduler(startTick);
        this.gameMode = server.getDefaultGameMode();
        this.allowFlight = gameMode == GameMode.CREATIVE || gameMode == GameMode.SPECTATOR;
        this.perm = new PermissibleBase(this);
    }

    /** Returns the Rust entity id. */
    public int id() {
        return id;
    }

    /** Returns the entity scheduler for ticking. */
    public MagnetiteEntityScheduler entityScheduler() {
        return scheduler;
    }

    /** Marks the player offline, retires entity tasks and drops permission subscriptions. */
    public void invalidate() {
        // The conversations end before the player goes.
        abandonAllConversations();
        MapPusher.quit(this);
        online = false;
        removeHandle();
        scheduler.retire();
        permissible().clearPermissions();
        if (getScoreboard() instanceof MagnetiteScoreboard board) {
            board.hide(id, false);
        }
        synchronized (bossBars) {
            for (Map.Entry<BossBar, BarView> entry : bossBars.entrySet()) {
                entry.getKey().removeListener(entry.getValue());
            }
            bossBars.clear();
        }
    }

    /** Marks the player as spawned and sends the scoreboard it views. */
    public synchronized void joined() {
        joined = true;
        markOrigin(getLocation());
        // Rust already showed the scoreboard of the server.
        if (online && scoreboard instanceof MagnetiteScoreboard own
                && server.getScoreboardManager().getMainScoreboard() instanceof MagnetiteScoreboard main
                && own != main) {
            main.hide(id, true);
            own.show(id);
        }
    }

    // Reads the Rust state record.
    private long @Nullable [] state() {
        return online ? Native.playerState(id) : null;
    }

    private void writeState(int field, long value) {
        if (online) {
            Native.setPlayerState(id, field, value);
        }
    }

    private boolean flag(long bit, boolean fallback) {
        long[] s = state();
        return s != null ? (s[Abi.STATE_FLAGS] & bit) != 0 : fallback;
    }

    /** Queues a teleport without firing events. */
    public boolean teleportDirect(Location to) {
        return teleportDirect(to, 0);
    }

    private boolean teleportDirect(Location to, int keep) {
        if (online && to.getWorld() instanceof MagnetiteWorld target
                && (keep != 0 || target.rustId() != Worlds.playerWorld(id))
                && HostCall.available()) {
            Wire.Writer w = new Wire.Writer().i32(id);
            for (double v : new double[] {to.getX(), to.getY(), to.getZ(), to.getYaw(), to.getPitch()}) {
                w.i64(Double.doubleToLongBits(v));
            }
            boolean ok = HostCall.call(HostCall.PLAYER_TRAVEL,
                    target.rustId(), w.i32(keep).toBytes()).ok();
            Worlds.changed(id);
            return ok;
        }
        return online && Native.teleport(id, to.getX(), to.getY(), to.getZ(), to.getYaw(), to.getPitch());
    }

    // Reads the field every time.
    private PermissibleBase permissible() {
        PermissibleBase current = perm;
        if (current == null) {
            throw new IllegalStateException("Permissible of " + name + " is not set");
        }
        return current;
    }

    // Plugins look this method up on the class of the player.
    @Override
    public ServerPlayer getHandle() {
        return super.getHandle();
    }

    // Identity

    @Override
    public String getName() {
        return name;
    }

    @Override
    public UUID getUniqueId() {
        return uuid;
    }

    @Override
    public int getEntityId() {
        return id;
    }

    @Override
    public Server getServer() {
        return server;
    }

    @Override
    public World getWorld() {
        int dim = Worlds.playerWorld(id);
        if (dim != 0) {
            for (World w : server.getWorlds()) {
                if (w instanceof MagnetiteWorld mw && mw.rustId() == dim) {
                    return w;
                }
            }
        }
        return world;
    }

    @Override
    public EntityType getType() {
        return EntityType.PLAYER;
    }

    @Override
    boolean linked() {
        return online;
    }

    /** Lets the player count as online from now on. */
    void enter() {
        entered = true;
    }

    @Override
    public boolean isOnline() {
        return online && entered;
    }

    @Override
    public boolean isConnected() {
        return isOnline();
    }

    @Override
    public boolean isValid() {
        return isOnline() && !isDead();
    }

    @Override
    public @Nullable Player getPlayer() {
        return online ? this : null;
    }

    @Override
    public Player.Spigot spigot() {
        return spigot;
    }

    @Override
    public EntityScheduler getScheduler() {
        return scheduler;
    }

    @Override
    public PlayerProfile getPlayerProfile() {
        return liveProfile(uuid, name);
    }

    @Override
    public InetSocketAddress getAddress() {
        InetSocketAddress known = address;
        if (known != null) {
            return known;
        }
        // IP bytes.
        byte[] raw = online ? Native.playerAddress(id) : null;
        if (raw != null && (raw.length == 6 || raw.length == 18)) {
            try {
                InetAddress ip = InetAddress.getByAddress(Arrays.copyOf(raw, raw.length - 2));
                int port = (raw[raw.length - 2] & 0xFF) << 8 | raw[raw.length - 1] & 0xFF;
                known = new InetSocketAddress(ip, port);
                address = known;
                return known;
            } catch (UnknownHostException e) {
                // Falls back to loopback below.
            }
        }
        // Loopback keeps address readers working.
        return new InetSocketAddress(InetAddress.getLoopbackAddress(), 0);
    }

    @Override
    public @Nullable InetSocketAddress getVirtualHost() {
        String host = online ? Native.clientInfo(id, Abi.INFO_VIRTUAL_HOST) : null;
        return host == null ? null : virtualHost(host, server.getPort());
    }

    /** Reads the host and port a client connected to. */
    static @Nullable InetSocketAddress virtualHost(String host, int fallbackPort) {
        if (host.isEmpty()) {
            return null;
        }
        int colon = host.lastIndexOf(':');
        if (colon > 0 && colon > host.lastIndexOf(']')) {
            try {
                return InetSocketAddress.createUnresolved(host.substring(0, colon),
                        Integer.parseInt(host.substring(colon + 1)));
            } catch (IllegalArgumentException e) {
                // A bad port keeps the whole text as the host.
            }
        }
        return InetSocketAddress.createUnresolved(host, fallbackPort);
    }

    @Override
    public Locale locale() {
        String[] parts = getLocale().split("_", 2);
        return parts.length == 2 ? Locale.of(parts[0], parts[1].toUpperCase(Locale.ROOT)) : Locale.of(parts[0]);
    }

    @Override
    public String getLocale() {
        String locale = online ? Native.clientInfo(id, Abi.INFO_LOCALE) : null;
        return locale == null || locale.isEmpty() ? "en_us" : locale.toLowerCase(Locale.ROOT);
    }

    @Override
    public int getPing() {
        long[] s = state();
        return s != null ? (int) s[Abi.STATE_PING] : 0;
    }

    @Override
    public int getProtocolVersion() {
        return MagnetiteUnsafe.PROTOCOL_VERSION;
    }

    // Transfers and cookies.

    private HostCall.Result connection(int sub, Wire.Writer rest) {
        Wire.Writer w = new Wire.Writer().i32(id).i32(sub).raw(rest.toBytes());
        return HostCall.call(HostCall.CONNECTION, 0, w.toBytes());
    }

    @Override
    public boolean isTransferred() {
        if (!online) {
            return false;
        }
        HostCall.Result r = connection(0, new Wire.Writer());
        return r.ok() && r.reader().i32() != 0;
    }

    @Override
    public void transfer(String host, int port) {
        if (online) {
            connection(1, new Wire.Writer().text(host).i32(port));
        }
    }

    /** Takes the player out of the game and back to the configuration phase. */
    void reenterConfiguration() {
        if (online) {
            connection(5, new Wire.Writer());
        }
    }

    @Override
    public void storeCookie(NamespacedKey key, byte[] value) {
        if (value.length > 5120) {
            throw new IllegalArgumentException("Cookie value too large, must be smaller than 5120 bytes");
        }
        if (online) {
            connection(2, new Wire.Writer().text(key.asString()).bytes(value));
        }
    }

    // A request waits for the client answer.
    @Override
    public CompletableFuture<byte @Nullable []> retrieveCookie(NamespacedKey key) {
        String name = key.asString();
        CompletableFuture<byte @Nullable []> fresh = new CompletableFuture<>();
        CompletableFuture<byte @Nullable []> waiting = cookieWaits.putIfAbsent(name, fresh);
        if (waiting != null) {
            return waiting;
        }
        if (!online || !connection(3, new Wire.Writer().text(name)).ok()) {
            cookieWaits.remove(name);
            fresh.completeExceptionally(new IllegalStateException("Cannot request a cookie from " + this.name));
        }
        return fresh;
    }

    /** Completes cookie requests the client answered. Server thread. */
    public void pollCookies() {
        if (cookieWaits.isEmpty()) {
            return;
        }
        if (!online) {
            for (CompletableFuture<byte @Nullable []> f : cookieWaits.values()) {
                f.completeExceptionally(new IllegalStateException("The player left"));
            }
            cookieWaits.clear();
            return;
        }
        HostCall.Result r = connection(4, new Wire.Writer());
        if (!r.ok()) {
            return;
        }
        Wire.Reader in = r.reader();
        int n = in.i32();
        for (int i = 0; i < n; i++) {
            String key = in.text();
            byte[] value = in.i32() != 0 ? in.bytes() : null;
            CompletableFuture<byte @Nullable []> f = cookieWaits.remove(key);
            if (f != null) {
                f.complete(value);
            }
        }
    }

    @Override
    public EntityEquipment getEquipment() {
        return (EntityEquipment) getInventory();
    }

    @Override
    public PlayerGameConnection getConnection() {
        return new GameConnection(this);
    }

    @Override
    @SuppressWarnings("unchecked")
    public <T> T getClientOption(ClientOption<T> option) {
        if (option == ClientOption.LOCALE) {
            return (T) getLocale();
        }
        T value = online ? ClientOptions.read(option, kind -> Native.clientInfo(id, kind)) : null;
        if (value != null) {
            return value;
        }
        // Before the client sent its options the vanilla defaults apply.
        Object fallback = option == ClientOption.VIEW_DISTANCE
                ? Integer.valueOf(getClientViewDistance())
                : ClientOptions.all(getLocale(), 2, 0, true, 0, 1, false, true, 0).get(option);
        return (T) fallback;
    }

    @Override
    public @Nullable String getClientBrandName() {
        String brand = online ? Native.clientInfo(id, Abi.INFO_BRAND) : null;
        return brand == null || brand.isEmpty() ? null : brand;
    }

    @Override
    public int getViewDistance() {
        return server.getViewDistance();
    }

    @Override
    public int getClientViewDistance() {
        long[] s = state();
        return s != null && s[Abi.STATE_VIEW_DISTANCE] > 0 ? (int) s[Abi.STATE_VIEW_DISTANCE] : server.getViewDistance();
    }

    // Account

    @Override
    public boolean hasPlayedBefore() {
        return PlayTimes.of(uuid).returning();
    }

    @Override
    public long getFirstPlayed() {
        return PlayTimes.of(uuid).first();
    }

    @Override
    public long getLastPlayed() {
        return PlayTimes.of(uuid).last();
    }

    @Override
    public long getLastLogin() {
        return PlayTimes.of(uuid).login();
    }

    @Override
    public long getLastSeen() {
        return PlayTimes.of(uuid).seen();
    }

    @Override
    public boolean isWhitelisted() {
        return accounts.isWhitelisted(uuid);
    }

    @Override
    public void setWhitelisted(boolean value) {
        accounts.setWhitelisted(uuid, value);
    }

    @Override
    public boolean isBanned() {
        return accounts.isBanned(uuid);
    }

    // Location

    @Override
    public Location getLocation() {
        double[] pos = new double[5];
        if (online && Native.playerLocation(id, pos)) {
            return new Location(getWorld(), pos[0], pos[1], pos[2], (float) pos[3], (float) pos[4]);
        }
        return new Location(world, 0, 0, 0);
    }

    @Override
    public @Nullable Location getLocation(@Nullable Location loc) {
        if (loc == null) {
            return null;
        }
        Location now = getLocation();
        loc.setWorld(now.getWorld());
        loc.setX(now.getX());
        loc.setY(now.getY());
        loc.setZ(now.getZ());
        loc.setYaw(now.getYaw());
        loc.setPitch(now.getPitch());
        return loc;
    }

    @Override
    public Location getEyeLocation() {
        Location loc = getLocation();
        loc.setY(loc.getY() + getEyeHeight());
        return loc;
    }

    @Override
    public double getX() {
        return getLocation().getX();
    }

    @Override
    public double getY() {
        return getLocation().getY();
    }

    @Override
    public double getZ() {
        return getLocation().getZ();
    }

    @Override
    public float getYaw() {
        return getLocation().getYaw();
    }

    @Override
    public float getPitch() {
        return getLocation().getPitch();
    }

    // Vanilla player dimensions per pose.
    @Override
    public double getHeight() {
        return PlayerHost.dbl(record()[PlayerHost.HEIGHT]);
    }

    @Override
    public double getWidth() {
        return PlayerHost.dbl(record()[PlayerHost.WIDTH]);
    }

    @Override
    public double getEyeHeight() {
        return PlayerHost.dbl(record()[PlayerHost.EYE]);
    }

    @Override
    public double getEyeHeight(boolean ignorePose) {
        return ignorePose ? 1.62 : getEyeHeight();
    }

    @Override
    public BoundingBox getBoundingBox() {
        Location at = getLocation();
        double half = getWidth() / 2;
        return new BoundingBox(at.getX() - half, at.getY(), at.getZ() - half, at.getX() + half,
                at.getY() + getHeight(), at.getZ() + half);
    }

    @Override
    public BlockFace getFacing() {
        int i = (int) Math.floor(getLocation().getYaw() / 90.0 + 0.5) & 3;
        return switch (i) {
            case 0 -> BlockFace.SOUTH;
            case 1 -> BlockFace.WEST;
            case 2 -> BlockFace.NORTH;
            default -> BlockFace.EAST;
        };
    }

    // A rotation change is a teleport without events.
    @Override
    public void setRotation(float yaw, float pitch) {
        Location at = getLocation();
        at.setYaw(Location.normalizeYaw(yaw));
        at.setPitch(Location.normalizePitch(pitch));
        teleportDirect(at);
    }

    @Override
    public void lookAt(double x, double y, double z, LookAnchor anchor) {
        Location from = anchor == LookAnchor.EYES ? getEyeLocation() : getLocation();
        double dx = x - from.getX();
        double dy = y - from.getY();
        double dz = z - from.getZ();
        double flat = Math.sqrt(dx * dx + dz * dz);
        float pitch = (float) -Math.toDegrees(Math.atan2(dy, flat));
        float yaw = (float) Math.toDegrees(Math.atan2(dz, dx)) - 90.0F;
        setRotation(yaw, pitch);
    }

    @Override
    public void lookAt(Entity entity, LookAnchor playerAnchor,
            LookAnchor entityAnchor) {
        Location target = entityAnchor == LookAnchor.EYES
                && entity instanceof LivingEntity living ? living.getEyeLocation() : entity.getLocation();
        lookAt(target.getX(), target.getY(), target.getZ(), playerAnchor);
    }

    // Targets.

    @Override
    public @Nullable RayTraceResult rayTraceBlocks(double maxDistance,
            FluidCollisionMode fluidCollisionMode) {
        return Sight.rayTraceBlocks(this, maxDistance, fluidCollisionMode);
    }

    @Override
    public @Nullable Block getTargetBlockExact(int maxDistance,
            FluidCollisionMode fluidCollisionMode) {
        return Sight.targetBlockExact(this, maxDistance, fluidCollisionMode);
    }

    @Override
    public @Nullable BlockFace getTargetBlockFace(int maxDistance,
            FluidCollisionMode fluidMode) {
        return Sight.targetBlockFace(this, maxDistance, fluidMode);
    }

    @Override
    public Block getTargetBlock(@Nullable Set<Material> transparent, int maxDistance) {
        return Sight.targetBlock(this, transparent, maxDistance);
    }

    @Override
    public List<Block> getLineOfSight(@Nullable Set<Material> transparent,
            int maxDistance) {
        return Sight.lineOfSight(this, transparent, maxDistance, 0);
    }

    @Override
    public List<Block> getLastTwoTargetBlocks(@Nullable Set<Material> transparent,
            int maxDistance) {
        return Sight.lastTwoTargetBlocks(this, transparent, maxDistance);
    }

    @Override
    public @Nullable Entity getTargetEntity(int maxDistance, boolean ignoreBlocks) {
        return Sight.targetEntity(this, maxDistance, ignoreBlocks);
    }

    @Override
    public boolean hasLineOfSight(Entity other) {
        return Sight.hasLineOfSight(this, other);
    }

    @Override
    public boolean hasLineOfSight(Location location) {
        return Sight.hasLineOfSight(this, location);
    }

    @Override
    public List<Entity> getNearbyEntities(double x, double y, double z) {
        List<Entity> out = new ArrayList<>(getWorld().getNearbyEntities(getLocation(), x, y, z));
        out.remove(this);
        return out;
    }

    @Override
    public boolean isInWorld() {
        return online;
    }

    @Override
    public boolean isTicking() {
        return online;
    }

    @Override
    public @Nullable SocketAddress getSocketAddress() {
        return getAddress();
    }

    // Sounds and particles go to this client only.

    private int worldId() {
        return getWorld() instanceof MagnetiteWorld w ? w.rustId() : 0;
    }

    private static long seed() {
        return ThreadLocalRandom.current().nextLong();
    }

    @Override
    public void playSound(Location location, org.bukkit.Sound sound, SoundCategory category, float volume,
            float pitch) {
        playSound(location, Effects.name(sound), category, volume, pitch, seed());
    }

    @Override
    public void playSound(Location location, String sound, SoundCategory category, float volume, float pitch) {
        playSound(location, sound, category, volume, pitch, seed());
    }

    @Override
    public void playSound(Location location, org.bukkit.Sound sound, SoundCategory category, float volume,
            float pitch, long seed) {
        playSound(location, Effects.name(sound), category, volume, pitch, seed);
    }

    @Override
    public void playSound(Location location, String sound, SoundCategory category, float volume, float pitch,
            long seed) {
        if (online) {
            Effects.sound(worldId(), id, sound, Effects.source(category), location.getX(), location.getY(),
                    location.getZ(), volume, pitch, seed);
        }
    }

    @Override
    public void playSound(Entity entity, org.bukkit.Sound sound, SoundCategory category, float volume,
            float pitch) {
        playSound(entity, Effects.name(sound), category, volume, pitch, seed());
    }

    @Override
    public void playSound(Entity entity, String sound, SoundCategory category, float volume, float pitch) {
        playSound(entity, sound, category, volume, pitch, seed());
    }

    @Override
    public void playSound(Entity entity, org.bukkit.Sound sound, SoundCategory category, float volume,
            float pitch, long seed) {
        playSound(entity, Effects.name(sound), category, volume, pitch, seed);
    }

    @Override
    public void playSound(Entity entity, String sound, SoundCategory category, float volume, float pitch,
            long seed) {
        if (online) {
            Location at = entity.getLocation();
            Effects.soundAt(worldId(), id, sound, Effects.source(category), entity.getEntityId(), at.getX(), at.getY(),
                    at.getZ(), volume, pitch, seed);
        }
    }

    @Override
    public void playSound(Sound sound) {
        Location at = getLocation();
        playSound(sound, at.getX(), at.getY(), at.getZ());
    }

    @Override
    public void playSound(Sound sound, double x, double y, double z) {
        if (online) {
            Effects.sound(worldId(), id, sound.name().asString(), sound.source().ordinal(), x, y, z, sound.volume(),
                    sound.pitch(), sound.seed().orElse(seed()));
        }
    }

    @Override
    public void playSound(Sound sound, Sound.Emitter emitter) {
        Entity source = emitter == Sound.Emitter.self() ? this
                : emitter instanceof Entity e ? e : null;
        if (source == null || !online) {
            return;
        }
        Location at = source.getLocation();
        Effects.soundAt(worldId(), id, sound.name().asString(), sound.source().ordinal(), source.getEntityId(),
                at.getX(), at.getY(), at.getZ(), sound.volume(), sound.pitch(), sound.seed().orElse(seed()));
    }

    @Override
    public void stopSound(org.bukkit.Sound sound) {
        Effects.stop(id, Effects.name(sound), Effects.ANY);
    }

    @Override
    public void stopSound(String sound) {
        Effects.stop(id, sound, Effects.ANY);
    }

    @Override
    public void stopSound(org.bukkit.Sound sound, @Nullable SoundCategory category) {
        Effects.stop(id, Effects.name(sound), category == null ? Effects.ANY : Effects.source(category));
    }

    @Override
    public void stopSound(String sound, @Nullable SoundCategory category) {
        Effects.stop(id, sound, category == null ? Effects.ANY : Effects.source(category));
    }

    @Override
    public void stopSound(SoundCategory category) {
        Effects.stop(id, "", Effects.source(category));
    }

    @Override
    public void stopAllSounds() {
        Effects.stop(id, "", Effects.ANY);
    }

    @Override
    public void stopSound(SoundStop stop) {
        Key sound = stop.sound();
        Sound.Source source = stop.source();
        Effects.stop(id, sound == null ? "" : sound.asString(), source == null ? Effects.ANY : source.ordinal());
    }

    @Override
    public <T> void spawnParticle(Particle particle, double x, double y, double z, int count,
            double offsetX, double offsetY, double offsetZ, double speedX, double speedY, double speedZ,
            @Nullable T data, boolean force, Particle.RandomizationType randomizationType) {
        if (online) {
            Effects.particle(worldId(), id, particle, x, y, z, count, new double[] {offsetX, offsetY, offsetZ},
                    new double[] {speedX, speedY, speedZ}, data, force, randomizationType.ordinal());
        }
    }

    // Fake blocks only this client sees.

    @Override
    public void sendBlockChange(Location loc, BlockData block) {
        Effects.blocks(id, new int[] {loc.getBlockX(), loc.getBlockY(), loc.getBlockZ(),
            StateBlockData.stateOf(block)});
    }

    @Override
    @SuppressWarnings("deprecation")
    public void sendBlockChange(Location loc, Material material, byte data) {
        sendBlockChange(loc, LegacyData.blockData(material, data));
    }

    @Override
    public void sendBlockChanges(Collection<BlockState> blocks) {
        int[] records = new int[blocks.size() * 4];
        int i = 0;
        for (BlockState state : blocks) {
            records[i++] = state.getX();
            records[i++] = state.getY();
            records[i++] = state.getZ();
            records[i++] = StateBlockData.stateOf(state.getBlockData());
        }
        Effects.blocks(id, records);
    }

    @Override
    public void sendMultiBlockChange(Map<? extends Position, BlockData> changes) {
        int[] records = new int[changes.size() * 4];
        int i = 0;
        for (Map.Entry<? extends Position, BlockData> e : changes.entrySet()) {
            records[i++] = e.getKey().blockX();
            records[i++] = e.getKey().blockY();
            records[i++] = e.getKey().blockZ();
            records[i++] = StateBlockData.stateOf(e.getValue());
        }
        Effects.blocks(id, records);
    }

    // Experience math.

    private static int pointsFor(int level) {
        if (level >= 30) {
            return 112 + (level - 30) * 9;
        }
        return level >= 15 ? 37 + (level - 15) * 5 : 7 + level * 2;
    }

    @Override
    public int getExperiencePointsNeededForNextLevel() {
        return pointsFor(getLevel());
    }

    @Override
    public int calculateTotalExperiencePoints() {
        int total = 0;
        for (int l = 0; l < getLevel(); l++) {
            total += pointsFor(l);
        }
        return total + Math.round(getExp() * pointsFor(getLevel()));
    }

    @Override
    public void setExperienceLevelAndProgress(int totalExperience) {
        int left = Math.max(0, totalExperience);
        int level = 0;
        while (left >= pointsFor(level)) {
            left -= pointsFor(level);
            level++;
        }
        setLevel(level);
        setExp((float) left / pointsFor(level));
    }

    @Override
    public void giveExpLevels(int amount) {
        int level = getLevel() + amount;
        if (level < 0) {
            setLevel(0);
            setExp(0);
            return;
        }
        setLevel(level);
    }

    @Override
    public Vector getVelocity() {
        return EntityState.velocity(id);
    }

    @Override
    public boolean isOnGround() {
        return flag(Abi.FLAG_ON_GROUND, true);
    }

    @Override
    public Location getCompassTarget() {
        Location target = compassTarget;
        // A new world shows its own spawn again.
        return target != null && target.getWorld() == getWorld() ? target.clone() : getWorld().getSpawnLocation();
    }

    @Override
    public void setCompassTarget(Location loc) {
        Preconditions.checkArgument(loc != null, "Location cannot be null");
        compassTarget = new Location(getWorld(), loc.getBlockX(), loc.getBlockY(), loc.getBlockZ());
        if (online) {
            PlayerHost.client(id, PlayerHost.C_COMPASS, new Wire.Writer().text(loc.getWorld().getKey().toString())
                    .i32(loc.getBlockX()).i32(loc.getBlockY()).i32(loc.getBlockZ())
                    .i64(PlayerHost.bits(Location.normalizeYaw(loc.getYaw())))
                    .i64(PlayerHost.bits(Location.normalizePitch(loc.getPitch()))));
        }
    }

    @Override
    public boolean teleport(Location location) {
        return teleport(location, TeleportCause.PLUGIN);
    }

    @Override
    public boolean teleport(Location location, TeleportCause cause) {
        return teleport(location, cause, new TeleportFlag[0]);
    }

    @Override
    public boolean teleport(Location location, TeleportCause cause, TeleportFlag... flags) {
        Objects.requireNonNull(location, "location");
        // A blocking teleport belongs to the Server thread.
        if (!ServerThread.isCurrent()) {
            throw new IllegalStateException("Asynchronous player teleport!");
        }
        if (!online) {
            return false;
        }
        Preconditions.checkArgument(location.getWorld() != null, "Target world cannot be null");
        location.checkFinite();
        // A ridden player stays in its world.
        if (location.getWorld() != getWorld() && !isEmpty()) {
            return false;
        }
        Location to = location;
        Set<TeleportFlag.Relative> relative = Teleports.relative(flags, location.getWorld() == getWorld());
        if (PlayerTeleportEvent.getHandlerList().getRegisteredListeners().length > 0) {
            Location from = getLocation();
            PlayerTeleportEvent event = new PlayerTeleportEvent(this, from, location.clone(), cause,
                    Collections.unmodifiableSet(relative));
            server.getPluginManager().callEvent(event);
            if (event.isCancelled()) {
                return false;
            }
            to = event.getTo();
        }
        // A listener that moved the target leaves nothing relative.
        return teleportDirect(to, to.equals(location) ? Teleports.bits(relative) : 0);
    }

    @Override
    public boolean teleport(Entity destination) {
        return teleport(destination.getLocation());
    }

    @Override
    public boolean teleport(Entity destination, TeleportCause cause) {
        return teleport(destination.getLocation(), cause);
    }

    @Override
    public CompletableFuture<Boolean> teleportAsync(Location location, TeleportCause cause, TeleportFlag... flags) {
        if (ServerThread.isCurrent()) {
            return CompletableFuture.completedFuture(teleport(location, cause, flags));
        }
        Location target = location.clone();
        if (server instanceof MagnetiteServer magnetite) {
            return magnetite.onServerThread(() -> teleport(target, cause, flags));
        }
        return CompletableFuture.failedFuture(new IllegalStateException("No Server thread to teleport on"));
    }

    // Messages and commands

    @Override
    public void sendMessage(Component message) {
        if (online) {
            Native.sendMessage(id, Text.toJson(message));
        }
    }

    @Override
    public void sendMessage(String message) {
        // A modal conversation keeps other messages away.
        if (!isConversingModaly()) {
            sendMessage(Text.fromLegacyMessage(message));
        }
    }

    @Override
    public void sendMessage(String... messages) {
        for (String message : messages) {
            sendMessage(message);
        }
    }

    @Override
    public void sendMessage(@Nullable UUID sender, String message) {
        sendMessage(message);
    }

    @Override
    public void sendMessage(@Nullable UUID sender, String... messages) {
        sendMessage(messages);
    }

    @Override
    public void sendRawMessage(String message) {
        // Legacy colour codes become styles and links clickable.
        sendMessage(Text.fromLegacyMessage(message));
    }

    @Override
    public void sendRawMessage(@Nullable UUID sender, String message) {
        sendRawMessage(message);
    }

    @Override
    public boolean performCommand(String command) {
        return server.dispatchCommand(this, command);
    }

    @Override
    public void chat(String msg) {
        if (msg.startsWith("/")) {
            performCommand(msg.substring(1));
        } else if (server instanceof MagnetiteServer magnetite) {
            magnetite.dispatcher().playerChat(id, msg);
        }
    }

    @Override
    public void kickPlayer(@Nullable String message) {
        kick(message == null ? null : Text.fromLegacy(message), PlayerKickEvent.Cause.PLUGIN);
    }

    @Override
    public void kick(@Nullable Component message, PlayerKickEvent.Cause cause) {
        if (!online) {
            return;
        }
        Component reason = message != null ? message : Component.translatable("multiplayer.disconnect.kicked");
        if (!ServerThread.isCurrent()) {
            // Paper kicks on the main thread.
            if (server instanceof MagnetiteServer magnetite) {
                magnetite.onServerThread(() -> {
                    kick(reason, cause);
                    return null;
                });
            }
            return;
        }
        Component chosen = askKick(reason, cause);
        if (chosen != null) {
            Native.kick(id, Text.toJson(chosen));
        }
    }

    /** Asks plugins about a kick. Returns the reason or null when one objects. */
    public @Nullable Component askKick(Component reason, PlayerKickEvent.Cause cause) {
        Component leave = Component.translatable("multiplayer.player.left",
                NamedTextColor.YELLOW, Component.text(name));
        PlayerKickEvent event = new PlayerKickEvent(this, reason, leave, cause);
        server.getPluginManager().callEvent(event);
        if (event.isCancelled()) {
            return null;
        }
        kickLeaveMessage = event.leaveMessage();
        return event.reason();
    }

    /** Takes the leave message a kick chose for the quit event. */
    public @Nullable Component takeKickLeaveMessage() {
        Component out = kickLeaveMessage;
        kickLeaveMessage = null;
        return out;
    }

    @Override
    public Set<String> getListeningPluginChannels() {
        return Set.copyOf(channels);
    }

    /** Takes over the channels the client listed before the join. */
    void startChannels() {
        String listed = Native.clientInfo(id, Abi.INFO_CHANNELS);
        if (listed != null && !listed.isEmpty()) {
            channels.addAll(List.of(listed.split("\0")));
        }
    }

    /** Records a channel the client registered or unregistered. */
    public void listenChannel(String channel, boolean listen) {
        if (listen) {
            channels.add(channel);
        } else {
            channels.remove(channel);
        }
    }

    @Override
    public void sendPluginMessage(Plugin source, String channel, byte[] message) {
        StandardMessenger.validatePluginMessage(server.getMessenger(), source, channel, message);
        // Clients only get messages on channels they listed.
        if (!online || !channels.contains(channel)) {
            return;
        }
        String wire = StandardMessenger.validateAndCorrectChannel(channel);
        if (Native.pluginMessage(id, wire, message) == Abi.UNSUPPORTED && !warnedPluginMessage) {
            warnedPluginMessage = true;
            LOGGER.warning("Plugin messages need a version 2 table, first from " + source.getName() + " on " + channel);
        }
    }

    @Override
    public void updateCommands() {
        if (online) {
            Native.setPlayerState(id, Abi.STATE_REFRESH_COMMANDS, 0);
        }
    }

    @Override
    public void updateInventory() {
        if (online) {
            PlayerHost.action(id, PlayerHost.ACT_REFRESH_MENU, new byte[0]);
        }
    }

    /** Sends the client again what it forgets in a respawn. */
    public void resend(int what) {
        if (online) {
            PlayerHost.action(id, PlayerHost.ACT_RESEND, new byte[0], what);
        }
    }

    // Names

    @Override
    public Component name() {
        return Component.text(name);
    }

    @Override
    public Component displayName() {
        Component custom = displayName;
        return custom != null ? custom : Component.text(name);
    }

    @Override
    public void displayName(@Nullable Component displayName) {
        this.displayName = displayName;
    }

    @Override
    public String getDisplayName() {
        return Text.toLegacy(displayName());
    }

    @Override
    public void setDisplayName(@Nullable String name) {
        this.displayName = name == null ? null : Text.fromLegacy(name);
    }

    @Override
    public Component playerListName() {
        Component custom = playerListName;
        return custom != null ? custom : Component.text(name);
    }

    @Override
    public void playerListName(@Nullable Component name) {
        this.playerListName = name;
        if (online) {
            // Empty data resets the name to the plain player name.
            Native.sendUi(id, Abi.UI_LIST_NAME, name == null ? new byte[0] : Text.toJson(name).getBytes(StandardCharsets.UTF_8));
        }
    }

    @Override
    public String getPlayerListName() {
        return Text.toLegacy(playerListName());
    }

    @Override
    public void setPlayerListName(@Nullable String name) {
        playerListName(name == null ? null : Text.fromLegacy(name));
    }

    @Override
    public @Nullable Component playerListHeader() {
        return listHeader;
    }

    @Override
    public @Nullable Component playerListFooter() {
        return listFooter;
    }

    @Override
    public @Nullable String getPlayerListHeader() {
        Component header = listHeader;
        return header == null ? null : Text.toLegacy(header);
    }

    @Override
    public @Nullable String getPlayerListFooter() {
        Component footer = listFooter;
        return footer == null ? null : Text.toLegacy(footer);
    }

    // Rust keeps the header and footer per player and sends both on each change.
    private void listHeader(@Nullable Component header) {
        listHeader = header;
        ui(Abi.UI_HEADER, header == null ? Component.empty() : header);
    }

    private void listFooter(@Nullable Component footer) {
        listFooter = footer;
        ui(Abi.UI_FOOTER, footer == null ? Component.empty() : footer);
    }

    // Sets both with one packet.
    private void tabList(@Nullable Component header, @Nullable Component footer) {
        listHeader = header;
        listFooter = footer;
        if (online) {
            Native.sendUi(id, Abi.UI_TAB_LIST, new Wire.Writer().bytes(json(header)).bytes(json(footer)).toBytes());
        }
    }

    private static byte[] json(@Nullable Component text) {
        return Text.toJson(text == null ? Component.empty() : text).getBytes(StandardCharsets.UTF_8);
    }

    @Override
    public void setPlayerListHeader(@Nullable String header) {
        listHeader(header == null ? null : Text.fromLegacy(header));
    }

    @Override
    public void setPlayerListFooter(@Nullable String footer) {
        listFooter(footer == null ? null : Text.fromLegacy(footer));
    }

    @Override
    public void setPlayerListHeaderFooter(@Nullable String header, @Nullable String footer) {
        tabList(header == null ? null : Text.fromLegacy(header), footer == null ? null : Text.fromLegacy(footer));
    }

    @Override
    public void setPlayerListHeaderFooter(BaseComponent @Nullable [] header, BaseComponent @Nullable [] footer) {
        tabList(fromBungee(header), fromBungee(footer));
    }

    @Override
    public void setPlayerListHeaderFooter(@Nullable BaseComponent header, @Nullable BaseComponent footer) {
        tabList(header == null ? null : fromBungee(header), footer == null ? null : fromBungee(footer));
    }

    @Override
    public void sendPlayerListHeader(Component header) {
        listHeader(header);
    }

    @Override
    public void sendPlayerListFooter(Component footer) {
        listFooter(footer);
    }

    @Override
    public void sendPlayerListHeaderAndFooter(Component header, Component footer) {
        tabList(header, footer);
    }

    // Resource packs, server links and report details

    private final PlayerPacks packs = new PlayerPacks(this, this::isOnline,
            (kind, record) -> Native.sendUi(id(), kind, record));

    /** Records the client answer to a resource pack and runs its Adventure callback. */
    public PlayerResourcePackStatusEvent.@Nullable Status packAnswer(UUID pack, int action) {
        return packs.answer(pack, action);
    }

    @Override
    public void setResourcePack(String url, byte @Nullable [] hash, @Nullable String prompt, boolean force) {
        setResourcePack(PlayerPacks.idOf(url), url, hash, prompt, force);
    }

    @Override
    public void setResourcePack(UUID id, String url, byte @Nullable [] hash, @Nullable String prompt, boolean force) {
        setResourcePack(id, url, hash, prompt == null ? null : Text.fromLegacy(prompt), force);
    }

    @Override
    public void setResourcePack(UUID id, String url, byte @Nullable [] hash, @Nullable Component prompt, boolean force) {
        packs.push(id, url, PlayerPacks.hex(hash), force, prompt, true);
    }

    @Override
    public void addResourcePack(UUID id, String url, byte @Nullable [] hash, @Nullable String prompt, boolean force) {
        packs.push(id, url, PlayerPacks.hex(hash), force, prompt == null ? null : Text.fromLegacy(prompt), false);
    }

    @Override
    public void removeResourcePack(UUID id) {
        packs.pop(id);
    }

    @Override
    public void removeResourcePacks() {
        packs.pop(null);
    }

    @Override
    public void sendResourcePacks(ResourcePackRequest request) {
        packs.send(request);
    }

    @Override
    public void removeResourcePacks(UUID id, UUID... others) {
        packs.pop(id);
        for (UUID other : others) {
            packs.pop(other);
        }
    }

    @Override
    public void clearResourcePacks() {
        packs.pop(null);
    }

    @Override
    public PlayerResourcePackStatusEvent.@Nullable Status getResourcePackStatus() {
        return packs.status();
    }

    @Override
    public void sendLinks(ServerLinks links) {
        packs.links(links);
    }

    /** Sends details the client adds to its crash reports. */
    void sendReportDetails(Map<String, String> details) {
        packs.reportDetails(details);
    }

    // Titles, action bars and boss bars

    private void ui(int kind, Component text) {
        if (online) {
            Native.sendUi(id, kind, Text.toJson(text));
        }
    }

    private void uiEmpty(int kind) {
        if (online) {
            Native.sendUi(id, kind, new byte[0]);
        }
    }

    private static @Nullable Component fromBungee(BaseComponent @Nullable ... components) {
        if (components == null || components.length == 0) {
            return null;
        }
        return GsonComponentSerializer.gson().deserialize(BungeeText.toJson(components));
    }

    private void titleTimes(int fadeIn, int stay, int fadeOut) {
        if (online) {
            Native.sendUi(id, Abi.UI_TIMES, new Wire.Writer().i32(fadeIn).i32(stay).i32(fadeOut).toBytes());
        }
    }

    private static int ticks(Duration duration) {
        return (int) Math.min(Integer.MAX_VALUE, Math.max(0, duration.toMillis() / 50));
    }

    // Sends times.
    private void title(@Nullable Component title, @Nullable Component subtitle, int fadeIn, int stay, int fadeOut) {
        titleTimes(fadeIn, stay, fadeOut);
        if (subtitle != null) {
            ui(Abi.UI_SUBTITLE, subtitle);
        }
        if (title != null || subtitle != null) {
            ui(Abi.UI_TITLE, title != null ? title : Component.empty());
        }
    }

    @Override
    public void sendActionBar(Component message) {
        ui(Abi.UI_ACTION_BAR, message);
    }

    @Override
    public void sendActionBar(String message) {
        sendActionBar(Text.fromLegacy(message));
    }

    @Override
    public void sendActionBar(char alternateChar, String message) {
        sendActionBar(Text.fromLegacy(ChatColor.translateAlternateColorCodes(alternateChar, message)));
    }

    @Override
    public void sendActionBar(BaseComponent... message) {
        Component text = fromBungee(message);
        if (text != null) {
            sendActionBar(text);
        }
    }

    @Override
    public void showTitle(Title title) {
        Title.Times times = title.times();
        if (times != null) {
            titleTimes(ticks(times.fadeIn()), ticks(times.stay()), ticks(times.fadeOut()));
        }
        ui(Abi.UI_SUBTITLE, title.subtitle());
        ui(Abi.UI_TITLE, title.title());
    }

    @Override
    public <T> void sendTitlePart(TitlePart<T> part, T value) {
        Objects.requireNonNull(value, "value");
        if (part == TitlePart.TITLE) {
            ui(Abi.UI_TITLE, (Component) value);
        } else if (part == TitlePart.SUBTITLE) {
            ui(Abi.UI_SUBTITLE, (Component) value);
        } else if (part == TitlePart.TIMES && value instanceof Title.Times times) {
            titleTimes(ticks(times.fadeIn()), ticks(times.stay()), ticks(times.fadeOut()));
        } else {
            throw new IllegalArgumentException("Unknown title part " + part);
        }
    }

    @Override
    public void clearTitle() {
        uiEmpty(Abi.UI_CLEAR);
    }

    @Override
    public void resetTitle() {
        uiEmpty(Abi.UI_RESET);
    }

    @Override
    public void hideTitle() {
        clearTitle();
    }

    @Override
    public void sendTitle(@Nullable String title, @Nullable String subtitle) {
        sendTitle(title, subtitle, 10, 70, 20);
    }

    @Override
    public void sendTitle(@Nullable String title, @Nullable String subtitle, int fadeIn, int stay, int fadeOut) {
        title(title == null ? null : Text.fromLegacy(title), subtitle == null ? null : Text.fromLegacy(subtitle),
                fadeIn, stay, fadeOut);
    }

    @Override
    public void sendTitle(com.destroystokyo.paper.Title title) {
        title(fromBungee(title.getTitle()), fromBungee(title.getSubtitle()), title.getFadeIn(), title.getStay(),
                title.getFadeOut());
    }

    @Override
    public void updateTitle(com.destroystokyo.paper.Title title) {
        sendTitle(title);
    }

    @Override
    public void setTitleTimes(int fadeInTicks, int stayTicks, int fadeOutTicks) {
        titleTimes(fadeInTicks, stayTicks, fadeOutTicks);
    }

    @Override
    public void setSubtitle(BaseComponent[] subtitle) {
        Component text = fromBungee(subtitle);
        ui(Abi.UI_SUBTITLE, text != null ? text : Component.empty());
    }

    @Override
    public void setSubtitle(BaseComponent subtitle) {
        setSubtitle(new BaseComponent[] {subtitle});
    }

    @Override
    public void showTitle(BaseComponent[] title) {
        Component text = fromBungee(title);
        ui(Abi.UI_TITLE, text != null ? text : Component.empty());
    }

    @Override
    public void showTitle(BaseComponent title) {
        showTitle(new BaseComponent[] {title});
    }

    @Override
    public void showTitle(BaseComponent[] title, BaseComponent[] subtitle, int fadeInTicks, int stayTicks,
            int fadeOutTicks) {
        title(fromBungee(title), fromBungee(subtitle), fadeInTicks, stayTicks, fadeOutTicks);
    }

    @Override
    public void showTitle(BaseComponent title, BaseComponent subtitle, int fadeInTicks, int stayTicks,
            int fadeOutTicks) {
        title(fromBungee(title), fromBungee(subtitle), fadeInTicks, stayTicks, fadeOutTicks);
    }

    @Override
    public void showBossBar(BossBar bar) {
        if (!online) {
            return;
        }
        BarView view = new BarView();
        if (bossBars.putIfAbsent(bar, view) == null) {
            bar.addListener(view);
            view.send(Abi.BAR_ADD, ops -> ops.f32(bar.progress()).i32(bar.color().ordinal())
                    .i32(bar.overlay().ordinal()).i32(BarView.flags(bar)).text(Text.toJson(bar.name())));
        }
    }

    @Override
    public void hideBossBar(BossBar bar) {
        BarView view = bossBars.remove(bar);
        if (view != null) {
            bar.removeListener(view);
            view.send(Abi.BAR_REMOVE, ops -> { });
        }
    }

    @Override
    public Iterable<? extends BossBar> activeBossBars() {
        synchronized (bossBars) {
            return List.copyOf(bossBars.keySet());
        }
    }

    /** One boss bar as this player sees it. It sends every change of the bar. */
    private final class BarView implements BossBar.Listener {

        // Each viewer gets its own id.
        private final UUID barId = UUID.randomUUID();

        // Flag bits 1 darken, 2 music and 4 fog.
        static int flags(BossBar bar) {
            int bits = 0;
            for (BossBar.Flag flag : bar.flags()) {
                bits |= switch (flag) {
                    case DARKEN_SCREEN -> 1;
                    case PLAY_BOSS_MUSIC -> 2;
                    case CREATE_WORLD_FOG -> 4;
                };
            }
            return bits;
        }

        void send(int op, Consumer<Wire.Writer> data) {
            if (!online) {
                return;
            }
            Wire.Writer record = new Wire.Writer().i64(barId.getMostSignificantBits())
                    .i64(barId.getLeastSignificantBits()).i32(op);
            data.accept(record);
            Native.sendUi(id, Abi.UI_BOSS_BAR, record.toBytes());
        }

        @Override
        public void bossBarNameChanged(BossBar bar, Component oldName, Component newName) {
            send(Abi.BAR_NAME, ops -> ops.text(Text.toJson(newName)));
        }

        @Override
        public void bossBarProgressChanged(BossBar bar, float oldProgress, float newProgress) {
            send(Abi.BAR_PROGRESS, ops -> ops.f32(newProgress));
        }

        @Override
        public void bossBarColorChanged(BossBar bar, BossBar.Color oldColor, BossBar.Color newColor) {
            send(Abi.BAR_STYLE, ops -> ops.i32(newColor.ordinal()).i32(bar.overlay().ordinal()));
        }

        @Override
        public void bossBarOverlayChanged(BossBar bar, BossBar.Overlay oldOverlay, BossBar.Overlay newOverlay) {
            send(Abi.BAR_STYLE, ops -> ops.i32(bar.color().ordinal()).i32(newOverlay.ordinal()));
        }

        @Override
        public void bossBarFlagsChanged(BossBar bar, Set<BossBar.Flag> flagsAdded, Set<BossBar.Flag> flagsRemoved) {
            send(Abi.BAR_FLAGS, ops -> ops.i32(flags(bar)));
        }
    }

    // Visibility

    @Override
    public boolean canSee(Player player) {
        return Visibility.sees(this, player);
    }

    @Override
    public boolean canSee(Entity entity) {
        return Visibility.sees(this, entity);
    }

    @Override
    public void hidePlayer(Player player) {
        Visibility.set(this, null, player, false);
    }

    @Override
    public void hidePlayer(Plugin plugin, Player player) {
        Visibility.set(this, plugin, player, false);
    }

    @Override
    public void showPlayer(Player player) {
        Visibility.set(this, null, player, true);
    }

    @Override
    public void showPlayer(Plugin plugin, Player player) {
        Visibility.set(this, plugin, player, true);
    }

    @Override
    public void hideEntity(Plugin plugin, Entity entity) {
        Visibility.set(this, plugin, entity, false);
    }

    @Override
    public void showEntity(Plugin plugin, Entity entity) {
        Visibility.set(this, plugin, entity, true);
    }

    @Override
    public boolean isAllowingServerListings() {
        return getClientOption(ClientOption.ALLOW_SERVER_LISTINGS);
    }

    // Game state from the Rust state record

    @Override
    public GameMode getGameMode() {
        long[] s = state();
        GameMode mode = s != null ? GameMode.getByValue((int) s[Abi.STATE_GAME_MODE]) : null;
        return mode != null ? mode : gameMode;
    }

    @Override
    public @Nullable GameMode getPreviousGameMode() {
        long[] s = state();
        if (s == null) {
            return previousGameMode;
        }
        long previous = s[Abi.STATE_PREVIOUS_GAME_MODE];
        return previous < 0 ? null : GameMode.getByValue((int) previous);
    }

    @Override
    public void setGameMode(GameMode mode) {
        Objects.requireNonNull(mode, "mode");
        GameMode current = getGameMode();
        if (mode == current) {
            return;
        }
        if (ServerThread.isCurrent() && PlayerGameModeChangeEvent.getHandlerList().getRegisteredListeners().length > 0) {
            PlayerGameModeChangeEvent event = new PlayerGameModeChangeEvent(this, mode,
                    PlayerGameModeChangeEvent.Cause.PLUGIN, null);
            server.getPluginManager().callEvent(event);
            if (event.isCancelled()) {
                return;
            }
        }
        previousGameMode = current;
        gameMode = mode;
        allowFlight = mode == GameMode.CREATIVE || mode == GameMode.SPECTATOR;
        if (!allowFlight) {
            flying = false;
        }
        writeState(Abi.STATE_GAME_MODE, mode.getValue());
    }

    @Override
    public double getHealth() {
        long[] s = state();
        return s != null ? Double.longBitsToDouble(s[Abi.STATE_HEALTH]) : health;
    }

    @Override
    public void setHealth(double health) {
        MagnetiteMob.checkHealth(this, health);
        this.health = health;
        writeState(Abi.STATE_HEALTH, Double.doubleToLongBits(health));
    }

    @Override
    public double getMaxHealth() {
        long[] s = state();
        return s != null ? Double.longBitsToDouble(s[Abi.STATE_MAX_HEALTH]) : 20;
    }

    @Override
    public int getFoodLevel() {
        long[] s = state();
        return s != null ? (int) s[Abi.STATE_FOOD] : foodLevel;
    }

    @Override
    public void setFoodLevel(int value) {
        foodLevel = value;
        writeState(Abi.STATE_FOOD, value);
    }

    @Override
    public float getSaturation() {
        long[] s = state();
        return s != null ? (float) Double.longBitsToDouble(s[Abi.STATE_SATURATION]) : saturation;
    }

    @Override
    public void setSaturation(float value) {
        saturation = value;
        writeState(Abi.STATE_SATURATION, Double.doubleToLongBits(value));
    }

    @Override
    public float getExhaustion() {
        long[] s = state();
        return s != null ? (float) Double.longBitsToDouble(s[Abi.STATE_EXHAUSTION]) : exhaustion;
    }

    @Override
    public void setExhaustion(float value) {
        exhaustion = value;
        writeState(Abi.STATE_EXHAUSTION, Double.doubleToLongBits(value));
    }

    @Override
    public int getLevel() {
        long[] s = state();
        return s != null ? (int) s[Abi.STATE_LEVEL] : level;
    }

    @Override
    public void setLevel(int level) {
        this.level = level;
        writeState(Abi.STATE_LEVEL, level);
    }

    @Override
    public float getExp() {
        long[] s = state();
        return s != null ? (float) Double.longBitsToDouble(s[Abi.STATE_EXP]) : exp;
    }

    @Override
    public void setExp(float exp) {
        this.exp = exp;
        writeState(Abi.STATE_EXP, Double.doubleToLongBits(exp));
    }

    @Override
    public int getTotalExperience() {
        long[] s = state();
        return s != null ? (int) s[Abi.STATE_TOTAL_EXP] : totalExperience;
    }

    @Override
    public void setTotalExperience(int exp) {
        totalExperience = exp;
        writeState(Abi.STATE_TOTAL_EXP, exp);
    }

    // Points from one level to the next.
    private static int expToLevel(int lvl) {
        if (lvl >= 30) {
            return 112 + (lvl - 30) * 9;
        }
        return lvl >= 15 ? 37 + (lvl - 15) * 5 : 7 + lvl * 2;
    }

    @Override
    public int getExpToLevel() {
        return expToLevel(getLevel());
    }

    @Override
    public void giveExp(int amount, boolean applyMending) {
        int lvl = getLevel();
        float progress = getExp() + (float) amount / expToLevel(lvl);
        while (progress >= 1) {
            float extra = (progress - 1) * expToLevel(lvl);
            lvl++;
            progress = extra / expToLevel(lvl);
        }
        while (progress < 0 && lvl > 0) {
            float missing = progress * expToLevel(lvl);
            lvl--;
            progress = 1 + missing / expToLevel(lvl);
        }
        setTotalExperience((int) Math.max(0, Math.min(Integer.MAX_VALUE, (long) getTotalExperience() + amount)));
        setLevel(lvl);
        setExp(Math.max(0, progress));
    }

    @Override
    public boolean getAllowFlight() {
        return flag(Abi.FLAG_ALLOW_FLIGHT, allowFlight);
    }

    @Override
    public void setAllowFlight(boolean flight) {
        boolean fly = flight && isFlying();
        allowFlight = flight;
        flying = fly;
        writeState(Abi.STATE_FLAGS, (flight ? Abi.FLAG_ALLOW_FLIGHT : 0) | (fly ? Abi.FLAG_FLYING : 0));
    }

    @Override
    public boolean isFlying() {
        return flag(Abi.FLAG_FLYING, flying);
    }

    @Override
    public void setFlying(boolean value) {
        boolean allowed = getAllowFlight();
        if (value && !allowed) {
            throw new IllegalArgumentException("Player is not allowed to fly (check #getAllowFlight())");
        }
        flying = value;
        writeState(Abi.STATE_FLAGS, (allowed ? Abi.FLAG_ALLOW_FLIGHT : 0) | (value ? Abi.FLAG_FLYING : 0));
    }

    private static void checkSpeed(float value) {
        if (value < -1 || value > 1) {
            throw new IllegalArgumentException("Speed value (" + value + ") need to be between -1 and 1");
        }
    }

    // Rust holds vanilla speeds.
    @Override
    public float getWalkSpeed() {
        long[] s = state();
        return s != null ? (float) (Double.longBitsToDouble(s[Abi.STATE_WALK_SPEED]) * 2) : walkSpeed;
    }

    @Override
    public void setWalkSpeed(float value) {
        checkSpeed(value);
        walkSpeed = value;
        writeState(Abi.STATE_WALK_SPEED, Double.doubleToLongBits(value / 2.0));
    }

    @Override
    public float getFlySpeed() {
        long[] s = state();
        return s != null ? (float) (Double.longBitsToDouble(s[Abi.STATE_FLY_SPEED]) * 2) : flySpeed;
    }

    @Override
    public void setFlySpeed(float value) {
        checkSpeed(value);
        flySpeed = value;
        writeState(Abi.STATE_FLY_SPEED, Double.doubleToLongBits(value / 2.0));
    }

    @Override
    public boolean isInWater() {
        return flag(Abi.FLAG_IN_WATER, false);
    }

    @Override
    public boolean isSneaking() {
        return flag(Abi.FLAG_SNEAKING, false);
    }

    @Override
    public boolean isSprinting() {
        return flag(Abi.FLAG_SPRINTING, false);
    }

    @Override
    public boolean isSleeping() {
        return flag(Abi.FLAG_SLEEPING, false);
    }

    @Override
    public boolean isBlocking() {
        return flag(Abi.FLAG_BLOCKING, false);
    }

    // Inventories mirror Rust containers

    @Override
    public synchronized PlayerInventory getInventory() {
        MagnetitePlayerInventory current = inventory;
        if (current == null) {
            current = new MagnetitePlayerInventory(this, id);
            inventory = current;
        }
        return current;
    }

    @Override
    public synchronized Inventory getEnderChest() {
        MagnetiteInventory current = enderChest;
        if (current == null) {
            current = MagnetiteInventory.enderChest(this, id);
            enderChest = current;
        }
        return current;
    }

    /** Returns the ender chest while it is open from a block. */
    public Inventory enderChestAt(Block from) {
        Inventory chest = getEnderChest();
        ((MagnetiteInventory) chest).openedFrom(from);
        return chest;
    }

    /** Forgets the block of the ender chest once a view no longer shows it. */
    public void lidClosed(InventoryView view) {
        MagnetiteInventory chest = enderChest;
        if (chest != null && view.getTopInventory() == chest) {
            chest.openedFrom(null);
        }
    }

    @Override
    public ItemStack getItemInHand() {
        return getInventory().getItemInMainHand();
    }

    @Override
    public void setItemInHand(@Nullable ItemStack item) {
        getInventory().setItemInMainHand(item);
    }

    @Override
    public ItemStack getItemOnCursor() {
        return LiveStack.tie(cursor(), this::cursor, this::setItemOnCursor);
    }

    private ItemStack cursor() {
        byte[] buffer = Native.inventoryRead(id, Abi.CONTAINER_CURSOR);
        if (buffer == null) {
            return ItemStack.empty();
        }
        Wire.Reader reader = new Wire.Reader(buffer);
        if (reader.i32() < 1) {
            return ItemStack.empty();
        }
        ItemStack stack = ItemCodec.decode(reader.bytes());
        return stack == null ? ItemStack.empty() : stack;
    }

    @Override
    public void setItemOnCursor(@Nullable ItemStack item) {
        Native.inventoryWrite(id, Abi.CONTAINER_CURSOR, 0, ItemCodec.encode(item));
    }

    private static final int LEAVING_LIMIT = 8;

    private volatile @Nullable InventoryView openView;
    // The view of the inventory itself once something asked for it.
    private volatile @Nullable InventoryView ownView;
    // Views another one replaced.
    private final ConcurrentLinkedDeque<InventoryView> leaving = new ConcurrentLinkedDeque<>();
    // Window id of the menu a plugin asked to close.
    private volatile int closingWindow;
    private volatile long closingTick;

    /** Records the menu Rust opened or closed for this player. */
    public void viewChanged(@Nullable InventoryView view) {
        InventoryView old = openView;
        openView = view;
        if (old == null || old == view) {
            return;
        }
        leaving.add(old);
        while (leaving.size() > LEAVING_LIMIT) {
            leaving.poll();
        }
        stopViewing(old);
    }

    // Takes this player off the viewers of a plugin menu.
    private void stopViewing(InventoryView view) {
        if (MenuViews.base(view.getTopInventory()) instanceof MenuTop inv && inv.menu() != null && !shows(inv)) {
            inv.menu().closed(id);
        }
    }

    /** Tells whether the newest view of this player shows an inventory. */
    public boolean shows(Inventory inventory) {
        InventoryView view = openView;
        return view != null && MenuViews.base(view.getTopInventory()) == inventory;
    }

    /** Returns the view of the menu Rust has open. */
    public InventoryView shownView() {
        MenuViews.State state = online ? MenuViews.state(id) : null;
        if (state == null || state.window() == 0) {
            return getOpenInventory();
        }
        InventoryView newest = openView;
        if (newest instanceof MagnetiteInventoryView v && v.binds(state)) {
            return v;
        }
        for (InventoryView old : leaving) {
            if (old instanceof MagnetiteInventoryView v && v.binds(state)) {
                return v;
            }
        }
        if (newest instanceof MagnetiteInventoryView v && v.pending(server.getCurrentTick())) {
            return worldView(state);
        }
        return getOpenInventory();
    }

    /** Forgets a view whose menu Rust closed. */
    public void viewClosed(InventoryView view) {
        if (view instanceof MenuViews.Linked run && run.backing() != null) {
            run.backing().closed();
        }
        leaving.remove(view);
        lidClosed(view);
        closingWindow = 0;
        InventoryView newest = openView;
        if (newest == view
                || !(newest instanceof MagnetiteInventoryView v && v.pending(server.getCurrentTick()))) {
            openView = null;
            leaving.clear();
            if (newest != null) {
                stopViewing(newest);
            }
        }
        stopViewing(view);
    }

    @Override
    public InventoryView getOpenInventory() {
        InventoryView view = openView;
        MenuViews.State state = online
                ? MenuViews.state(id) : null;
        if (state == null) {
            return view != null ? view : inventoryView();
        }
        MagnetiteInventoryView known = view instanceof MagnetiteInventoryView v ? v : null;
        if (state.window() == 0) {
            // A view whose open is still queued shows as open.
            if (known != null && known.pending(server.getCurrentTick())) {
                return known;
            }
            return inventoryView();
        }
        if (known != null && known.binds(state)) {
            return known;
        }
        if (state.window() == closingWindow && server.getCurrentTick() - closingTick <= 1) {
            return known != null ? known : inventoryView();
        }
        if (known != null && known.pending(server.getCurrentTick())) {
            return known;
        }
        // A menu Rust opened without an open event seen by Java gets its typed view here.
        MenuViews.Linked made = worldView(state);
        openView = made;
        return made;
    }

    private MenuViews.Linked worldView(MenuViews.State state) {
        Component title = state.title().isEmpty() ? Component.empty() : Text.fromJson(state.title());
        MenuViews.Linked made = MenuViews.world(this, state.code(), title, null, state);
        made.bind(state.window());
        return made;
    }

    /** Returns the view of the inventory itself. */
    public InventoryView inventoryView() {
        InventoryView view = ownView;
        if (view == null) {
            view = MenuViews.own(this);
            ownView = view;
        }
        return view;
    }

    /** Records a built view whose menu Rust opens next. */
    public void expectView(MagnetiteInventoryView view) {
        viewChanged(view);
    }

    /** The view whose open is still queued when it shows a menu of this code. */
    public @Nullable MagnetiteInventoryView pendingView(int code) {
        if (openView instanceof MenuViews.Linked linked && linked.code() == code
                && linked.pending(server.getCurrentTick())) {
            return linked;
        }
        return null;
    }

    /** Closes the open menu when the validator of its built view fails. */
    public void tickMenu() {
        if (openView instanceof MenuViews.Linked run && run.backing() != null) {
            run.backing().tick();
        }
        if (openView instanceof MenuViews.Linked linked && linked.validator() != null
                && !linked.pending(server.getCurrentTick()) && !linked.stillValid()) {
            closeInventory(InventoryCloseEvent.Reason.CANT_USE);
        }
    }

    @Override
    public @Nullable InventoryView openInventory(Inventory inventory) {
        MenuViews.Linked placed = MenuViews.placed(this, inventory);
        if (placed != null) {
            placed.openFor(this);
            return placed.refused() ? null : placed;
        }
        if (!(MenuViews.base(inventory) instanceof MenuTop top)) {
            throw new UnsupportedOperationException("Inventories of " + inventory.getClass().getName() + " cannot be opened");
        }
        return open(new MagnetiteInventoryView(this, inventory, getInventory(), top.title()), top);
    }

    @Override
    public void openInventory(InventoryView view) {
        Preconditions.checkArgument(this.equals(view.getPlayer()),
                "InventoryView must belong to the opening player");
        if (view instanceof MenuViews.Linked linked) {
            if (linked.built()) {
                linked.openFor(this);
                return;
            }
        }
        if (MenuViews.base(view.getTopInventory()) instanceof MenuTop top) {
            open(view, top);
            return;
        }
        throw new UnsupportedOperationException("This view has no inventory that can be opened");
    }

    private @Nullable InventoryView open(InventoryView view, MenuTop top) {
        int code = PluginMenu.windowCode(top.getType(), top.getSize());
        return openPluginView(view, top, code) ? view : null;
    }

    /** Opens a view over a plugin menu as a menu code after the open event. */
    public boolean openPluginView(InventoryView view, MenuTop plugin, int code) {
        // The menu the player looks at closes before the next one asks.
        MenuViews.State shown = online ? MenuViews.state(id) : null;
        if (shown != null && shown.window() != 0) {
            closeInventory(InventoryCloseEvent.Reason.OPEN_NEW, false);
        }
        InventoryOpenEvent event = new InventoryOpenEvent(view);
        MagnetiteInventory.viewed(view, () -> server.getPluginManager().callEvent(event));
        if (event.isCancelled()) {
            return false;
        }
        Component title = event.titleOverride() != null ? event.titleOverride() : view.title();
        viewChanged(view);
        if (view instanceof MagnetiteInventoryView v) {
            // Rust echoes the token with the menu.
            v.queuedAt(server.getCurrentTick());
            Native.playerMenu(id, 10, new Wire.Writer().i32(v.token()).toBytes());
        }
        plugin.openFor(id, Text.toJson(title), code);
        return true;
    }

    @Override
    public void closeInventory() {
        closeInventory(InventoryCloseEvent.Reason.PLUGIN);
    }

    @Override
    public void closeInventory(InventoryCloseEvent.Reason reason) {
        closeInventory(reason, true);
    }

    /** Closes the open menu. */
    public void closeInventory(InventoryCloseEvent.Reason reason, boolean tell) {
        MenuViews.State state = online ? MenuViews.state(id) : null;
        if (state != null) {
            closingWindow = state.window();
            closingTick = server.getCurrentTick();
        }
        viewChanged(null);
        Native.playerMenu(id, 1, new Wire.Writer().i32(CloseReasons.code(reason)).i32(tell ? 0 : 1).toBytes());
    }

    @Override
    public Scoreboard getScoreboard() {
        Scoreboard current = scoreboard;
        return current != null ? current : server.getScoreboardManager().getMainScoreboard();
    }

    @Override
    public synchronized void setScoreboard(Scoreboard scoreboard) {
        Objects.requireNonNull(scoreboard, "Scoreboard cannot be null");
        Scoreboard old = getScoreboard();
        this.scoreboard = scoreboard;
        if (!joined || !online || old == scoreboard) {
            return;
        }
        if (old instanceof MagnetiteScoreboard board) {
            board.hide(id, true);
        }
        if (scoreboard instanceof MagnetiteScoreboard board) {
            board.show(id);
        }
    }

    @Override
    public @Nullable WorldBorder getWorldBorder() {
        return ownBorder.border();
    }

    @Override
    public void setWorldBorder(@Nullable WorldBorder border) {
        ownBorder.show(this, border);
    }

    // Metadata

    @Override
    public void setMetadata(String metadataKey, MetadataValue newMetadataValue) {
        metadata.setMetadata(this, metadataKey, newMetadataValue);
    }

    @Override
    public List<MetadataValue> getMetadata(String metadataKey) {
        return metadata.getMetadata(this, metadataKey);
    }

    @Override
    public boolean hasMetadata(String metadataKey) {
        return metadata.hasMetadata(this, metadataKey);
    }

    @Override
    public void removeMetadata(String metadataKey, Plugin owningPlugin) {
        metadata.removeMetadata(this, metadataKey, owningPlugin);
    }

    // Permissions

    @Override
    public boolean isOp() {
        int level = online ? Native.opLevel(id) : Abi.UNSUPPORTED;
        if (level < 0) {
            return accounts.isOp(uuid);
        }
        boolean op = level > 0;
        int now = op ? 1 : 0;
        int before = seenOp;
        // Rust may change operators itself.
        if (before != now && ServerThread.isCurrent()) {
            seenOp = now;
            if (before >= 0) {
                PermissibleBase current = perm;
                if (current != null) {
                    current.recalculatePermissions();
                }
            }
        }
        return op;
    }

    /** Reads the operator level and recalculates permissions when Rust changed it. Server thread only. */
    public void refreshOp() {
        isOp();
    }

    @Override
    public void setOp(boolean value) {
        boolean was = isOp();
        int level = server instanceof MagnetiteServer magnetite
                ? magnetite.config().integer("op-permission-level", 4) : 4;
        if (!online || Native.setOpLevel(id, value ? level : 0) != 0) {
            accounts.setOp(uuid, value);
        }
        if (was != value) {
            seenOp = value ? 1 : 0;
            permissible().recalculatePermissions();
        }
    }

    @Override
    public boolean isPermissionSet(String name) {
        return permissible().isPermissionSet(name);
    }

    @Override
    public boolean isPermissionSet(Permission perm) {
        return permissible().isPermissionSet(perm);
    }

    @Override
    public boolean hasPermission(String name) {
        return permissible().hasPermission(name);
    }

    @Override
    public boolean hasPermission(Permission perm) {
        return permissible().hasPermission(perm);
    }

    @Override
    public PermissionAttachment addAttachment(Plugin plugin, String name, boolean value) {
        return permissible().addAttachment(plugin, name, value);
    }

    @Override
    public PermissionAttachment addAttachment(Plugin plugin) {
        return permissible().addAttachment(plugin);
    }

    @Override
    public @Nullable PermissionAttachment addAttachment(Plugin plugin, String name, boolean value, int ticks) {
        return permissible().addAttachment(plugin, name, value, ticks);
    }

    @Override
    public @Nullable PermissionAttachment addAttachment(Plugin plugin, int ticks) {
        return permissible().addAttachment(plugin, ticks);
    }

    @Override
    public void removeAttachment(PermissionAttachment attachment) {
        permissible().removeAttachment(attachment);
    }

    /** Recalculates the permissions and asks Rust to send the command tree again. */
    @Override
    public void recalculatePermissions() {
        PermissibleBase current = perm;
        if (current != null) {
            current.recalculatePermissions();
            updateCommands();
        }
    }

    @Override
    public Set<PermissionAttachmentInfo> getEffectivePermissions() {
        return permissible().getEffectivePermissions();
    }

    @Override
    public CombatTracker getCombatTracker() {
        return new PlayerCombat(this);
    }

    @Override
    public PlayerPostEffects postEffects() {
        return new PlayerEffects(this);
    }

    /** Bungee chat entry points. */
    private final class PlayerSpigot extends Player.Spigot {

        @Override
        public InetSocketAddress getRawAddress() {
            return getAddress();
        }

        @Override
        public void respawn() {
            if (online && getHealth() <= 0) {
                PlayerHost.action(id, PlayerHost.ACT_RESPAWN, new byte[0]);
            }
        }

        @Override
        public Set<Player> getHiddenPlayers() {
            Set<Player> out = new LinkedHashSet<>();
            List<Integer> hidden = Visibility.hidden(MagnetitePlayer.this);
            for (Player player : server.getOnlinePlayers()) {
                if (hidden.contains(player.getEntityId())) {
                    out.add(player);
                }
            }
            return out;
        }

        @Override
        public void sendMessage(BaseComponent component) {
            sendMessage(new BaseComponent[] {component});
        }

        @Override
        public void sendMessage(BaseComponent... components) {
            if (online && components.length > 0) {
                Native.sendMessage(id, BungeeText.toJson(components));
            }
        }

        @Override
        public void sendMessage(ChatMessageType position, BaseComponent component) {
            sendMessage(position, new BaseComponent[] {component});
        }

        @Override
        public void sendMessage(ChatMessageType position, BaseComponent... components) {
            if (position != ChatMessageType.ACTION_BAR) {
                sendMessage(components);
            } else if (online && components.length > 0) {
                Native.sendUi(id, Abi.UI_ACTION_BAR, BungeeText.toJson(components));
            }
        }

        @Override
        public void sendMessage(ChatMessageType position, @Nullable UUID sender, BaseComponent component) {
            sendMessage(position, component);
        }

        @Override
        public void sendMessage(ChatMessageType position, @Nullable UUID sender, BaseComponent... components) {
            sendMessage(position, components);
        }

        @Override
        public int getPing() {
            return MagnetitePlayer.this.getPing();
        }
    }

    // Effects, attributes, damage and tags

    @Override
    public boolean addPotionEffect(PotionEffect effect) {
        return EntityState.addEffect(id, effect);
    }

    @Override
    @SuppressWarnings("removal")
    public boolean addPotionEffect(PotionEffect effect, boolean force) {
        return EntityState.addEffect(id, effect);
    }

    @Override
    public boolean addPotionEffects(Collection<PotionEffect> effects) {
        return EntityState.addEffects(id, effects);
    }

    @Override
    public void removePotionEffect(PotionEffectType type) {
        EntityState.removeEffect(id, type);
    }

    @Override
    public boolean clearActivePotionEffects() {
        return EntityState.clearEffects(id);
    }

    @Override
    public Collection<PotionEffect> getActivePotionEffects() {
        return EntityState.effects(id);
    }

    @Override
    public boolean hasPotionEffect(PotionEffectType type) {
        return EntityState.effect(id, type) != null;
    }

    @Override
    public @Nullable PotionEffect getPotionEffect(PotionEffectType type) {
        return EntityState.effect(id, type);
    }

    @Override
    public @Nullable AttributeInstance getAttribute(Attribute attribute) {
        return EntityState.attribute(id, attribute);
    }

    @Override
    public void damage(double amount) {
        EntityState.damage(id, amount, (Entity) null);
    }

    @Override
    public void damage(double amount, @Nullable Entity source) {
        EntityState.damage(id, amount, source);
    }

    @Override
    public void damage(double amount, DamageSource source) {
        EntityState.damage(id, amount, source);
    }

    @Override
    public void setVelocity(Vector velocity) {
        EntityState.velocity(id, velocity);
    }

    @Override
    public Set<String> getScoreboardTags() {
        return EntityState.tags(id);
    }

    @Override
    public boolean addScoreboardTag(String tag) {
        return EntityState.addTag(id, tag);
    }

    @Override
    public boolean removeScoreboardTag(String tag) {
        return EntityState.removeTag(id, tag);
    }

    // Persistent data, recipe book and advancements

    @Override
    public CraftPersistentDataContainer getPersistentDataContainer() {
        CraftPersistentDataContainer pdc = persistentData;
        if (pdc == null) {
            synchronized (this) {
                pdc = persistentData;
                if (pdc == null) {
                    pdc = PlayerData.container(id);
                    persistentData = pdc;
                }
            }
        }
        return pdc;
    }

    @Override
    public int discoverRecipes(Collection<NamespacedKey> recipes) {
        return Math.max(0, PlayerData.recipes(id, true, recipes));
    }

    @Override
    public int undiscoverRecipes(Collection<NamespacedKey> recipes) {
        return Math.max(0, PlayerData.recipes(id, false, recipes));
    }

    @Override
    public boolean discoverRecipe(NamespacedKey recipe) {
        return PlayerData.recipes(id, true, List.of(recipe)) != 0;
    }

    @Override
    public boolean undiscoverRecipe(NamespacedKey recipe) {
        return PlayerData.recipes(id, false, List.of(recipe)) != 0;
    }

    @Override
    public boolean hasDiscoveredRecipe(NamespacedKey recipe) {
        return PlayerData.discovered(id).contains(recipe);
    }

    @Override
    public Set<NamespacedKey> getDiscoveredRecipes() {
        return PlayerData.discovered(id);
    }

    @Override
    public AdvancementProgress getAdvancementProgress(
            Advancement advancement) {
        return new MagnetiteAdvancementProgress(id, advancement);
    }

    /** Sends a signed message. */
    @Override
    public void sendMessage(SignedMessage message,
            ChatType.Bound boundChatType) {
        if (SignedArguments.send(message, boundChatType, id)) {
            return;
        }
        Component content = message.unsignedContent() != null ? message.unsignedContent()
                : Component.text(message.message());
        if (message.isSystem()) {
            sendMessage(content);
        } else {
            sendMessage(content, boundChatType);
        }
    }

    // Serialization and identity

    @Override
    public Map<String, Object> serialize() {
        return Map.of("name", name);
    }

    @Override
    public boolean equals(Object obj) {
        if (this == obj) {
            return true;
        }
        if (!(obj instanceof OfflinePlayer other)) {
            return false;
        }
        if (obj instanceof MagnetitePlayer player && player.id != id) {
            return false;
        }
        return uuid.equals(other.getUniqueId());
    }

    @Override
    public int hashCode() {
        return uuid.hashCode();
    }

    @Override
    public String toString() {
        return "CraftPlayer{name=" + name + ", uuid=" + getUniqueId() + "}";
    }
}
