package dev.magnetite.bridge.entity;

import com.destroystokyo.paper.profile.PlayerProfile;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.base.AbstractOfflinePlayer;
import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.persistence.MagnetitePersistentDataContainer;
import io.papermc.paper.ban.BanListType;
import io.papermc.paper.persistence.PersistentDataContainerView;
import java.time.Duration;
import java.time.Instant;
import java.util.Date;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.UUID;
import org.bukkit.BanEntry;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.OfflinePlayer;
import org.bukkit.Server;
import org.bukkit.Statistic;
import org.bukkit.World;
import org.bukkit.ban.ProfileBanList;
import org.bukkit.entity.EntityType;
import org.bukkit.entity.Player;
import org.jspecify.annotations.Nullable;

/** An account that may be offline. Online state and names come from the server and the store. */
@SuppressWarnings({"deprecation", "removal"})
public final class MagnetiteOfflinePlayer extends AbstractOfflinePlayer {

    private final Server server;
    private final OfflinePlayerStore store;
    private final UUID uuid;

    MagnetiteOfflinePlayer(Server server, OfflinePlayerStore store, UUID uuid) {
        this.server = server;
        this.store = store;
        this.uuid = uuid;
    }

    @Override
    public UUID getUniqueId() {
        return uuid;
    }

    @Override
    public @Nullable String getName() {
        Player online = server.getPlayer(uuid);
        if (online != null) {
            return online.getName();
        }
        OfflinePlayerStore.Known known = store.known(uuid);
        return known == null ? null : known.name;
    }

    @Override
    public boolean isOnline() {
        return server.getPlayer(uuid) != null;
    }

    @Override
    public boolean isConnected() {
        return isOnline();
    }

    @Override
    public @Nullable Player getPlayer() {
        return server.getPlayer(uuid);
    }

    @Override
    public boolean hasPlayedBefore() {
        OfflinePlayerStore.Known known = store.known(uuid);
        return known != null && known.played;
    }

    @Override
    public long getFirstPlayed() {
        OfflinePlayerStore.Known known = store.known(uuid);
        return known == null ? 0 : known.firstPlayed;
    }

    @Override
    public long getLastPlayed() {
        OfflinePlayerStore.Known known = store.known(uuid);
        return known == null ? 0 : known.lastPlayed;
    }

    @Override
    public long getLastLogin() {
        OfflinePlayerStore.Known known = store.known(uuid);
        return known == null ? 0 : known.lastLogin;
    }

    @Override
    public long getLastSeen() {
        if (isOnline()) {
            return System.currentTimeMillis();
        }
        OfflinePlayerStore.Known known = store.known(uuid);
        return known == null ? 0 : known.lastSeen;
    }

    @Override
    public boolean isOp() {
        return store.isOp(uuid);
    }

    @Override
    public void setOp(boolean value) {
        Player online = server.getPlayer(uuid);
        if (online != null) {
            online.setOp(value);
        } else {
            store.setOp(uuid, value);
        }
    }

    @Override
    public boolean isWhitelisted() {
        return store.isWhitelisted(uuid);
    }

    @Override
    public void setWhitelisted(boolean value) {
        store.setWhitelisted(uuid, value);
    }

    @Override
    public boolean isBanned() {
        return store.isBanned(uuid);
    }

    @Override
    public PlayerProfile getPlayerProfile() {
        return MagnetitePlayerProfile.of(uuid, getName());
    }

    @Override
    public @Nullable Location getLocation() {
        Player online = server.getPlayer(uuid);
        return online == null ? null : online.getLocation();
    }

    // The saved respawn point and death spot, two records after the call.
    private @Nullable Location[] spots() {
        Location[] out = new Location[2];
        HostCall.Result r = HostCall.call(
                HostCall.OFFLINE_PLAYER, 0, request(2).toBytes());
        if (!r.ok()) {
            return out;
        }
        Wire.Reader in = r.reader();
        for (int i = 0; i < 2; i++) {
            if (in.i32() == 0) {
                continue;
            }
            World w = server.getWorld(NamespacedKey.fromString(in.text()));
            int x = in.i32();
            int y = in.i32();
            int z = in.i32();
            float yaw = 0;
            if (i == 0) {
                yaw = (float) Double.longBitsToDouble(in.i64());
                in.i32();
            }
            if (w != null) {
                out[i] = new Location(w, x, y, z, yaw, 0);
            }
        }
        return out;
    }

    private Wire.Writer request(int op) {
        return new Wire.Writer().i32(op).i64(uuid.getMostSignificantBits())
                .i64(uuid.getLeastSignificantBits());
    }

    @Override
    public @Nullable Location getRespawnLocation(boolean loadLocationAndValidate) {
        Player online = getPlayer();
        if (online != null) {
            return online.getRespawnLocation(loadLocationAndValidate);
        }
        Location at = spots()[0];
        return at == null ? null : at.add(0.5, 0.1, 0.5);
    }

    @Override
    public @Nullable Location getLastDeathLocation() {
        Player online = getPlayer();
        return online != null ? online.getLastDeathLocation() : spots()[1];
    }

    @Override
    public PersistentDataContainerView getPersistentDataContainer() {
        Player online = getPlayer();
        if (online != null) {
            return online.getPersistentDataContainer();
        }
        // Like Paper, an offline player shows the persistent data saved in its player file.
        MagnetitePersistentDataContainer pdc =
                new MagnetitePersistentDataContainer();
        HostCall.Result r = HostCall.call(
                HostCall.OFFLINE_PLAYER, 0, request(0).toBytes());
        if (r.ok()) {
            byte[] bytes = r.reader().bytes();
            if (bytes.length > 0) {
                pdc.copyFrom(MagnetitePersistentDataContainer.fromNbt(
                        Nbt.decodeCompound(bytes)));
            }
        }
        return pdc;
    }

    // Statistics, online players count live and offline players in their stats file.

    private Statistics.Target target() {
        Player online = getPlayer();
        return new Statistics.Target(online != null ? online.getEntityId() : -1, uuid);
    }

    @Override
    public int getStatistic(Statistic statistic) {
        return Statistics.get(target(), statistic, null, null);
    }

    @Override
    public int getStatistic(Statistic statistic, Material material) {
        return Statistics.get(target(), statistic, material, null);
    }

    @Override
    public int getStatistic(Statistic statistic, EntityType entityType) {
        return Statistics.get(target(), statistic, null, entityType);
    }

    @Override
    public void setStatistic(Statistic statistic, int newValue) {
        Statistics.set(target(), statistic, null, null, newValue);
    }

    @Override
    public void setStatistic(Statistic statistic, Material material, int newValue) {
        Statistics.set(target(), statistic, material, null, newValue);
    }

    @Override
    public void setStatistic(Statistic statistic, EntityType entityType, int newValue) {
        Statistics.set(target(), statistic, null, entityType, newValue);
    }

    @Override
    public void incrementStatistic(Statistic statistic) {
        Statistics.add(target(), statistic, null, null, 1);
    }

    @Override
    public void incrementStatistic(Statistic statistic, int amount) {
        Statistics.add(target(), statistic, null, null, amount);
    }

    @Override
    public void incrementStatistic(Statistic statistic, Material material) {
        Statistics.add(target(), statistic, material, null, 1);
    }

    @Override
    public void incrementStatistic(Statistic statistic, Material material, int amount) {
        Statistics.add(target(), statistic, material, null, amount);
    }

    @Override
    public void incrementStatistic(Statistic statistic, EntityType entityType) {
        Statistics.add(target(), statistic, null, entityType, 1);
    }

    @Override
    public void incrementStatistic(Statistic statistic, EntityType entityType,
            int amount) {
        Statistics.add(target(), statistic, null, entityType, amount);
    }

    @Override
    public void decrementStatistic(Statistic statistic) {
        Statistics.take(target(), statistic, null, null, 1);
    }

    @Override
    public void decrementStatistic(Statistic statistic, int amount) {
        Statistics.take(target(), statistic, null, null, amount);
    }

    @Override
    public void decrementStatistic(Statistic statistic, Material material) {
        Statistics.take(target(), statistic, material, null, 1);
    }

    @Override
    public void decrementStatistic(Statistic statistic, Material material, int amount) {
        Statistics.take(target(), statistic, material, null, amount);
    }

    @Override
    public void decrementStatistic(Statistic statistic, EntityType entityType) {
        Statistics.take(target(), statistic, null, entityType, 1);
    }

    @Override
    public void decrementStatistic(Statistic statistic, EntityType entityType,
            int amount) {
        Statistics.take(target(), statistic, null, entityType, amount);
    }

    // Bans like CraftOfflinePlayer, without a kick.

    @SuppressWarnings("unchecked")
    private <E extends BanEntry<? super PlayerProfile>> @Nullable E profileBan(@Nullable String reason,
            @Nullable Date expires, @Nullable String source) {
        ProfileBanList list = server.getBanList(BanListType.PROFILE);
        return (E) list.addBan(getPlayerProfile(), reason, expires, source);
    }

    @Override
    public <E extends BanEntry<? super PlayerProfile>> @Nullable E ban(@Nullable String reason,
            @Nullable Date expires, @Nullable String source) {
        return profileBan(reason, expires, source);
    }

    @Override
    public <E extends BanEntry<? super PlayerProfile>> @Nullable E ban(@Nullable String reason,
            @Nullable Instant expires, @Nullable String source) {
        return profileBan(reason, expires == null ? null : Date.from(expires), source);
    }

    @Override
    public <E extends BanEntry<? super PlayerProfile>> @Nullable E ban(@Nullable String reason,
            @Nullable Duration duration, @Nullable String source) {
        return profileBan(reason, duration == null ? null
                : Date.from(Instant.now().plus(duration)), source);
    }

    @Override
    public Map<String, Object> serialize() {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("UUID", uuid.toString());
        return out;
    }

    @Override
    public boolean equals(Object obj) {
        return obj instanceof OfflinePlayer other && uuid.equals(other.getUniqueId());
    }

    @Override
    public int hashCode() {
        return uuid.hashCode();
    }

    @Override
    public String toString() {
        return "MagnetiteOfflinePlayer{name=" + getName() + ", uuid=" + uuid + "}";
    }
}
