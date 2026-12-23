package dev.magnetite.bridge.vanilla;

import com.destroystokyo.paper.profile.PlayerProfile;
import com.google.common.net.InetAddresses;
import io.papermc.paper.ban.BanListType;
import java.lang.reflect.Field;
import java.net.InetAddress;
import java.util.AbstractMap;
import java.util.ArrayList;
import java.util.Collection;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.UUID;
import java.util.function.Consumer;
import java.util.function.Function;
import java.util.function.Supplier;
import net.minecraft.server.notifications.EmptyNotificationService;
import net.minecraft.server.notifications.NotificationService;
import net.minecraft.server.permissions.LevelBasedPermissionSet;
import net.minecraft.server.players.IpBanList;
import net.minecraft.server.players.IpBanListEntry;
import net.minecraft.server.players.NameAndId;
import net.minecraft.server.players.PlayerList;
import net.minecraft.server.players.ServerOpList;
import net.minecraft.server.players.ServerOpListEntry;
import net.minecraft.server.players.StoredUserEntry;
import net.minecraft.server.players.StoredUserList;
import net.minecraft.server.players.UserBanList;
import net.minecraft.server.players.UserBanListEntry;
import net.minecraft.server.players.UserWhiteList;
import net.minecraft.server.players.UserWhiteListEntry;
import org.bukkit.BanEntry;
import org.bukkit.BanList;
import org.bukkit.Bukkit;
import org.bukkit.OfflinePlayer;
import org.jspecify.annotations.Nullable;

/** Minecraft's lists of operators, allowed players and bans with the entries Rust keeps. */
final class AccountLists {

    private static final NotificationService NOBODY = new EmptyNotificationService();

    private AccountLists() {
    }

    /** Where the entries of a list come from and where changes go. */
    record Source<V>(Supplier<Collection<V>> all, Function<V, String> key, Consumer<V> add, Consumer<String> remove) {
    }

    /** The entries of a list by key. */
    private static final class Entries<V> extends AbstractMap<String, V> {

        private final Source<V> source;

        Entries(Source<V> source) {
            this.source = source;
        }

        @Override
        public Set<Entry<String, V>> entrySet() {
            Map<String, V> out = new LinkedHashMap<>();
            source.all.get().forEach(entry -> out.put(source.key.apply(entry), entry));
            return Collections.unmodifiableMap(out).entrySet();
        }

        @Override
        public @Nullable V put(String key, V entry) {
            V old = get(key);
            source.add.accept(entry);
            return old;
        }

        @Override
        public @Nullable V remove(Object key) {
            V old = get(key);
            if (old != null) {
                source.remove.accept((String) key);
            }
            return old;
        }

        @Override
        public void clear() {
            List.copyOf(keySet()).forEach(this::remove);
        }
    }

    // Puts the entries of a source behind a list.
    private static <K, V extends StoredUserEntry<K>, L extends StoredUserList<K, V>> L over(L list, Source<V> source) {
        try {
            Field map = StoredUserList.class.getDeclaredField("map");
            map.setAccessible(true);
            map.set(list, new Entries<>(source));
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException(e);
        }
        return list;
    }

    private static UUID id(String key) {
        return UUID.fromString(key);
    }

    private static NameAndId who(UUID id, @Nullable String name) {
        return new NameAndId(id, name == null ? "" : name);
    }

    private static <V> Collection<V> each(Collection<OfflinePlayer> accounts, Function<NameAndId, V> entry) {
        List<V> out = new ArrayList<>(accounts.size());
        accounts.forEach(account -> out.add(entry.apply(who(account.getUniqueId(), account.getName()))));
        return out;
    }

    private static String account(StoredUserEntry<NameAndId> entry) {
        return entry.getUser().id().toString();
    }

    /** Returns the operators. */
    static ServerOpList operators(LevelBasedPermissionSet permissions) {
        return operators(new Source<>(
                () -> each(Bukkit.getOperators(), who -> new ServerOpListEntry(who, permissions, true)),
                AccountLists::account, entry -> Bukkit.getOfflinePlayer(entry.getUser().id()).setOp(true),
                key -> Bukkit.getOfflinePlayer(id(key)).setOp(false)));
    }

    /** Returns operators from a source. */
    static ServerOpList operators(Source<ServerOpListEntry> source) {
        return over(new ServerOpList(PlayerList.OPLIST_FILE, NOBODY) {
            @Override
            public void save() {
                // Rust writes the file.
            }

            @Override
            public void load() {
                // Every question reads the entries of Rust.
            }
        }, source);
    }

    /** Returns the players a whitelist lets in. */
    static UserWhiteList allowed() {
        return over(new UserWhiteList(PlayerList.WHITELIST_FILE, NOBODY) {
            @Override
            public void save() {
                // Rust writes the file.
            }

            @Override
            public void load() {
                Bukkit.reloadWhitelist();
            }
        }, new Source<>(() -> each(Bukkit.getWhitelistedPlayers(), UserWhiteListEntry::new), AccountLists::account,
                entry -> Bukkit.getOfflinePlayer(entry.getUser().id()).setWhitelisted(true),
                key -> Bukkit.getOfflinePlayer(id(key)).setWhitelisted(false)));
    }

    /** Returns the banned players. */
    static UserBanList bans() {
        return over(new UserBanList(PlayerList.USERBANLIST_FILE, NOBODY) {
            @Override
            public void save() {
                // Rust writes the file.
            }

            @Override
            public void load() {
                // Every question reads the entries of Rust.
            }
        }, new Source<>(AccountLists::bannedPlayers, AccountLists::account, entry -> {
            NameAndId who = entry.getUser();
            players().addBan(Bukkit.createProfile(who.id(), who.name().isEmpty() ? null : who.name()),
                    entry.getReason(), entry.getExpires(), entry.getSource());
        }, key -> players().pardon(Bukkit.createProfile(id(key)))));
    }

    private static BanList<PlayerProfile> players() {
        return Bukkit.getBanList(BanListType.PROFILE);
    }

    private static Collection<UserBanListEntry> bannedPlayers() {
        List<UserBanListEntry> out = new ArrayList<>();
        Set<BanEntry<PlayerProfile>> entries = players().getEntries();
        for (BanEntry<PlayerProfile> ban : entries) {
            PlayerProfile profile = ban.getBanTarget();
            out.add(new UserBanListEntry(who(profile.getId(), profile.getName()), ban.getCreated(), ban.getSource(),
                    ban.getExpiration(), ban.getReason()));
        }
        return out;
    }

    /** Returns the banned addresses. */
    static IpBanList addressBans() {
        return over(new IpBanList(PlayerList.IPBANLIST_FILE, NOBODY) {
            @Override
            public void save() {
                // Rust writes the file.
            }

            @Override
            public void load() {
                // Every question reads the entries of Rust.
            }
        }, new Source<>(AccountLists::bannedAddresses, StoredUserEntry::getUser,
                entry -> addresses().addBan(InetAddresses.forString(entry.getUser()), entry.getReason(),
                        entry.getExpires(), entry.getSource()),
                key -> addresses().pardon(InetAddresses.forString(key))));
    }

    private static BanList<InetAddress> addresses() {
        return Bukkit.getBanList(BanListType.IP);
    }

    private static Collection<IpBanListEntry> bannedAddresses() {
        List<IpBanListEntry> out = new ArrayList<>();
        Set<BanEntry<InetAddress>> entries = addresses().getEntries();
        for (BanEntry<InetAddress> ban : entries) {
            out.add(new IpBanListEntry(ban.getBanTarget().getHostAddress(), ban.getCreated(), ban.getSource(),
                    ban.getExpiration(), ban.getReason()));
        }
        return out;
    }
}
