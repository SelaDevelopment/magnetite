package dev.magnetite.bridge.vanilla;

import dev.magnetite.bridge.entity.MagnetitePlayer;
import dev.magnetite.bridge.entity.PlayerHost;
import io.papermc.paper.adventure.PaperAdventure;
import java.lang.reflect.Field;
import java.net.InetSocketAddress;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Collection;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;
import java.util.function.Function;
import java.util.function.Predicate;
import net.minecraft.commands.CommandSourceStack;
import net.minecraft.network.Connection;
import net.minecraft.network.chat.ChatType;
import net.minecraft.network.chat.Component;
import net.minecraft.network.chat.OutgoingChatMessage;
import net.minecraft.network.chat.PlayerChatMessage;
import net.minecraft.network.protocol.Packet;
import net.minecraft.network.protocol.game.ClientboundEntityEventPacket;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.dedicated.DedicatedPlayerList;
import net.minecraft.server.dedicated.DedicatedServer;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.server.network.CommonListenerCookie;
import net.minecraft.server.players.NameAndId;
import net.minecraft.server.players.PlayerList;
import net.minecraft.stats.ServerStatsCounter;
import net.minecraft.util.datafix.DataFixers;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.storage.PlayerDataStorage;
import net.minecraft.world.scores.PlayerTeam;
import org.bukkit.Bukkit;
import org.bukkit.OfflinePlayer;
import org.bukkit.craftbukkit.CraftWorld;
import org.bukkit.craftbukkit.entity.CraftPlayer;
import org.jspecify.annotations.Nullable;
import org.spigotmc.SpigotConfig;

/** The players that are online now. */
public final class LivePlayerList extends DedicatedPlayerList {

    // The entity event of permission level zero.
    private static final int FIRST_LEVEL_EVENT = 24;

    private DedicatedServer owner;

    // Never runs.
    private LivePlayerList() {
        super(null, null, null);
        throw new IllegalStateException();
    }

    /** Makes the player list of a server. */
    public static LivePlayerList of(MinecraftServer server) {
        LivePlayerList made = Players.allocate(LivePlayerList.class);
        made.owner = (DedicatedServer) server;
        try {
            set(PlayerList.class, "server", made, server);
            set(PlayerList.class, "playerIo", made, files(server.server.getLevelDirectory(),
                    !SpigotConfig.disablePlayerDataSaving));
            set(PlayerList.class, "ops", made, AccountLists.operators(server.operatorUserPermissions()));
            set(PlayerList.class, "whitelist", made, AccountLists.allowed());
            set(PlayerList.class, "bans", made, AccountLists.bans());
            set(PlayerList.class, "ipBans", made, AccountLists.addressBans());
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException(e);
        }
        return made;
    }

    /** Returns what reads the player files of a world folder. */
    static PlayerDataStorage files(Path world, boolean saved) throws ReflectiveOperationException {
        PlayerDataStorage out = saved
                ? Players.allocate(PlayerDataStorage.class)
                : Players.allocate(ReadOnlyPlayerFiles.class);
        set(PlayerDataStorage.class, "playerDir", out, world.resolve("players").resolve("data").toFile());
        set(PlayerDataStorage.class, "fixerUpper", out, DataFixers.getDataFixer());
        return out;
    }

    private static void set(Class<?> type, String name, Object target, Object value)
            throws ReflectiveOperationException {
        Field field = type.getDeclaredField(name);
        field.setAccessible(true);
        field.set(target, value);
    }

    private static @Nullable ServerPlayer handle(org.bukkit.entity.@Nullable Player player) {
        return player instanceof CraftPlayer craft ? craft.getHandle() : null;
    }

    private static OfflinePlayer account(NameAndId who) {
        return Bukkit.getOfflinePlayer(who.id());
    }

    private static UnsupportedOperationException rust() {
        return new UnsupportedOperationException("Rust joins and removes players");
    }

    @Override
    public DedicatedServer getServer() {
        return owner;
    }

    // Players

    @Override
    public List<ServerPlayer> getPlayers() {
        Collection<? extends org.bukkit.entity.Player> online = Bukkit.getOnlinePlayers();
        List<ServerPlayer> out = new ArrayList<>(online.size());
        for (org.bukkit.entity.Player player : online) {
            out.add(((CraftPlayer) player).getHandle());
        }
        return out;
    }

    @Override
    public Map<UUID, ServerPlayer> getPlayersByUUID() {
        Map<UUID, ServerPlayer> out = new LinkedHashMap<>();
        getPlayers().forEach(player -> out.put(player.getUUID(), player));
        return out;
    }

    @Override
    public @Nullable ServerPlayer getPlayer(UUID id) {
        return handle(Bukkit.getPlayer(id));
    }

    @Override
    public @Nullable ServerPlayer getPlayer(String name) {
        return handle(Bukkit.getPlayerExact(name));
    }

    @Override
    public @Nullable ServerPlayer getPlayerByName(String name) {
        return getPlayer(name);
    }

    @Override
    public List<ServerPlayer> getPlayersWithAddress(String address) {
        List<ServerPlayer> out = new ArrayList<>();
        for (ServerPlayer player : getPlayers()) {
            if (player.getIpAddress().equals(address)) {
                out.add(player);
            }
        }
        return out;
    }

    @Override
    public String[] getPlayerNamesArray() {
        return Bukkit.getOnlinePlayers().stream().map(org.bukkit.entity.Player::getName).toArray(String[]::new);
    }

    @Override
    public int getPlayerCount() {
        return Bukkit.getOnlinePlayers().size();
    }

    @Override
    public int getMaxPlayers() {
        return Bukkit.getMaxPlayers();
    }

    @Override
    public ServerStatsCounter getPlayerStats(Player player) {
        return ((LivePlayer) player).getStats();
    }

    @Override
    public void sendPlayerPermissionLevel(ServerPlayer player) {
        int level = owner.getProfilePermissions(player.nameAndId()).level().id();
        player.connection.send(new ClientboundEntityEventPacket(player, (byte) (FIRST_LEVEL_EVENT + level)));
        player.getBukkitEntity().updateCommands();
    }

    // Packets and messages

    private void toEach(Predicate<ServerPlayer> wanted, Packet<?> packet) {
        for (ServerPlayer player : getPlayers()) {
            if (wanted.test(player)) {
                player.connection.send(packet);
            }
        }
    }

    @Override
    public void broadcastAll(Packet<?> packet) {
        toEach(player -> true, packet);
    }

    @Override
    public void broadcastAll(Packet<?> packet, ResourceKey<Level> dimension) {
        toEach(player -> player.level().dimension() == dimension, packet);
    }

    @Override
    public void broadcast(@Nullable Player except, double x, double y, double z, double range,
            ResourceKey<Level> dimension, Packet<?> packet) {
        toEach(player -> player != except && player.level().dimension() == dimension
                && player.distanceToSqr(x, y, z) < range * range, packet);
    }

    @Override
    public void broadcastSystemMessage(Component message, boolean overlay) {
        broadcastSystemMessage(message, player -> message, overlay);
    }

    @Override
    public void broadcastSystemMessage(Component message, Function<ServerPlayer, @Nullable Component> each,
            boolean overlay) {
        Bukkit.getConsoleSender().sendMessage(PaperAdventure.asAdventure(message));
        for (ServerPlayer player : getPlayers()) {
            Component own = each.apply(player);
            if (own != null) {
                player.sendSystemMessage(own, overlay);
            }
        }
    }

    private void toTeam(Player player, Component message, boolean inside) {
        PlayerTeam team = player.getTeam();
        for (ServerPlayer other : getPlayers()) {
            if (team == null || other != player && (other.getTeam() == team) == inside) {
                other.sendSystemMessage(message);
            }
        }
    }

    @Override
    public void broadcastSystemToTeam(Player player, Component message) {
        if (player.getTeam() != null) {
            toTeam(player, message, true);
        }
    }

    @Override
    public void broadcastSystemToAllExceptTeam(Player player, Component message) {
        toTeam(player, message, false);
    }

    @Override
    public void broadcastChatMessage(PlayerChatMessage message, CommandSourceStack sender, ChatType.Bound type) {
        broadcast(message, type);
    }

    @Override
    public void broadcastChatMessage(PlayerChatMessage message, ServerPlayer sender, ChatType.Bound type) {
        broadcast(message, type);
    }

    private void broadcast(PlayerChatMessage message, ChatType.Bound type) {
        Bukkit.getConsoleSender().sendMessage(PaperAdventure.asAdventure(type.decorate(message.decoratedContent())));
        OutgoingChatMessage sent = OutgoingChatMessage.create(message);
        getPlayers().forEach(player -> player.sendChatMessage(sent, false, type));
    }

    // Accounts

    @Override
    public void op(NameAndId who) {
        account(who).setOp(true);
    }

    @Override
    public void deop(NameAndId who) {
        account(who).setOp(false);
    }

    @Override
    public boolean isOp(NameAndId who) {
        return account(who).isOp();
    }

    @Override
    public boolean isWhiteListed(NameAndId who) {
        return !Bukkit.hasWhitelist() || isOp(who) || account(who).isWhitelisted();
    }

    @Override
    public boolean canBypassPlayerLimit(NameAndId who) {
        return isOp(who);
    }

    @Override
    public boolean isUsingWhitelist() {
        return Bukkit.hasWhitelist();
    }

    private static String[] names(Collection<OfflinePlayer> accounts) {
        return accounts.stream().map(account -> String.valueOf(account.getName())).toArray(String[]::new);
    }

    @Override
    public String[] getWhiteListNames() {
        return names(Bukkit.getWhitelistedPlayers());
    }

    @Override
    public String[] getOpNames() {
        return names(Bukkit.getOperators());
    }

    @Override
    public void reloadWhiteList() {
        Bukkit.reloadWhitelist();
    }

    // What Rust does

    @Override
    public void saveAll() {
        Bukkit.savePlayers();
    }

    @Override
    protected void save(ServerPlayer player) {
        player.getBukkitEntity().saveData();
    }

    @Override
    public void reloadResources() {
        Bukkit.reloadData();
    }

    @Override
    public void sendLevelInfo(ServerPlayer player, ServerLevel level) {
        ((MagnetitePlayer) player.getBukkitEntity()).resend(PlayerHost.RESEND_WORLD);
    }

    @Override
    public void sendAllPlayerInfo(ServerPlayer player) {
        ((MagnetitePlayer) player.getBukkitEntity()).resend(PlayerHost.RESEND_ITEMS);
    }

    @Override
    public void tick() {
        // Rust ticks the players.
    }

    @Override
    public void placeNewPlayer(Connection connection, ServerPlayer player, CommonListenerCookie cookie) {
        throw rust();
    }

    @Override
    public void remove(ServerPlayer player) {
        throw rust();
    }

    @Override
    public ServerPlayer respawn(ServerPlayer player, boolean keepEverything, Entity.RemovalReason reason) {
        player.getBukkitEntity().spigot().respawn();
        return player;
    }

    @Override
    public boolean disconnectAllPlayersWithProfile(UUID id) {
        ServerPlayer player = getPlayer(id);
        if (player != null) {
            player.connection.disconnect(DUPLICATE_LOGIN_DISCONNECT_MESSAGE);
        }
        return player != null;
    }

    @Override
    public int getViewDistance() {
        return Bukkit.getViewDistance();
    }

    @Override
    public int getSimulationDistance() {
        return Bukkit.getSimulationDistance();
    }

    @Override
    public void setViewDistance(int distance) {
        MinecraftServer.getServer().getAllLevels().forEach(level -> CraftWorld.of(level).setViewDistance(distance));
    }

    @Override
    public void setSimulationDistance(int distance) {
        MinecraftServer.getServer().getAllLevels().forEach(level -> CraftWorld.of(level).setSimulationDistance(distance));
    }

    /** Returns the address of a player as text. */
    static String address(CraftPlayer player) {
        InetSocketAddress address = player.getAddress();
        return address == null || address.getAddress() == null ? "<unknown>" : address.getAddress().getHostAddress();
    }
}
