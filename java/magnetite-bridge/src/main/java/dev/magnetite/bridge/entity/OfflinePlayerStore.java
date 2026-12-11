package dev.magnetite.bridge.entity;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import dev.magnetite.bridge.Abi;
import dev.magnetite.bridge.Native;
import dev.magnetite.bridge.Wire;
import java.io.File;
import java.io.IOException;
import java.io.Reader;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.time.ZoneId;
import java.time.ZonedDateTime;
import java.time.format.DateTimeFormatter;
import java.time.format.DateTimeParseException;
import java.util.ArrayList;
import java.util.Collection;
import java.util.Date;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.UUID;
import java.util.concurrent.ConcurrentHashMap;
import java.util.logging.Level;
import java.util.logging.Logger;
import org.bukkit.Server;
import org.bukkit.ban.IpBanList;
import org.bukkit.ban.ProfileBanList;
import org.jspecify.annotations.Nullable;

/** Players the server has seen plus the Rust account lists, ops and whitelist read once. */
public final class OfflinePlayerStore {

    /** Field of an account list record, the UUID or address. */
    static final int TARGET = 0;
    /** Field of an account list record, the player name. */
    static final int NAME = 1;
    /** Field of an account list record, the operator level. */
    static final int LEVEL = 2;
    /** Field of an account list record, who made the entry. */
    static final int SOURCE = 3;
    /** Field of an account list record, the ban reason. */
    static final int REASON = 4;
    /** Field of an account list record, when it was made. */
    static final int CREATED = 5;
    /** Field of an account list record, when it ends. */
    static final int EXPIRES = 6;

    // The vanilla json date format, forever when a ban never ends.
    private static final DateTimeFormatter DATES = DateTimeFormatter.ofPattern("yyyy-MM-dd HH:mm:ss Z", Locale.ROOT);
    private static final String FOREVER = "forever";

    /** What is known about one account. */
    static final class Known {
        final UUID uuid;
        volatile String name;
        volatile long firstPlayed;
        volatile long lastPlayed;
        volatile long lastLogin;
        volatile long lastSeen;
        volatile boolean played;
        volatile boolean returning;

        Known(UUID uuid, String name) {
            this.uuid = uuid;
            this.name = name;
        }
    }

    private final Server server;
    private final int opLevel;
    private final Map<UUID, Known> byUuid = new ConcurrentHashMap<>();
    private final Map<String, UUID> byName = new ConcurrentHashMap<>();
    private final Map<UUID, MagnetiteOfflinePlayer> wrappers = new ConcurrentHashMap<>();
    // Version 1 fallback lists by list id.
    private final Map<Integer, List<String[]>> local = new ConcurrentHashMap<>();

    /** Creates the store from the Rust name cache, reading ops and whitelist files as fallback. */
    public OfflinePlayerStore(Server server, File folder, Logger logger, int opLevel) {
        this.server = server;
        this.opLevel = opLevel;
        if (NameCache.available()) {
            List<NameCache.Account> cached = NameCache.entries();
            // The most recent entry comes last, so its name wins.
            for (int i = cached.size() - 1; i >= 0; i--) {
                NameCache.Account account = cached.get(i);
                remember(account.id(), account.name()).played = true;
            }
        } else {
            for (JsonObject entry : read(new File(folder, "usercache.json"), logger)) {
                UUID uuid = uuid(entry);
                String name = string(entry, "name");
                if (uuid != null && name != null) {
                    remember(uuid, name).played = true;
                }
            }
        }
        for (JsonObject entry : read(new File(folder, "ops.json"), logger)) {
            UUID uuid = uuid(entry);
            String name = string(entry, "name");
            if (uuid != null) {
                String level = string(entry, "level");
                localList(Abi.LIST_OPS).add(record(uuid.toString(), name, level == null ? "" : level, "", ""));
                if (name != null) {
                    remember(uuid, name);
                }
            }
        }
        for (JsonObject entry : read(new File(folder, "whitelist.json"), logger)) {
            UUID uuid = uuid(entry);
            if (uuid != null) {
                localList(Abi.LIST_WHITELIST).add(record(uuid.toString(), string(entry, "name"), "", "", ""));
            }
        }
    }

    private static List<JsonObject> read(File file, Logger logger) {
        List<JsonObject> out = new ArrayList<>();
        if (!file.isFile()) {
            return out;
        }
        try (Reader reader = Files.newBufferedReader(file.toPath(), StandardCharsets.UTF_8)) {
            JsonElement root = JsonParser.parseReader(reader);
            if (root instanceof JsonArray array) {
                for (JsonElement element : array) {
                    if (element instanceof JsonObject object) {
                        out.add(object);
                    }
                }
            }
        } catch (IOException | RuntimeException e) {
            logger.log(Level.WARNING, "Could not read " + file.getPath(), e);
        }
        return out;
    }

    private static @Nullable String string(JsonObject entry, String key) {
        JsonElement value = entry.get(key);
        return value != null && value.isJsonPrimitive() ? value.getAsString() : null;
    }

    private static @Nullable UUID uuid(JsonObject entry) {
        String raw = string(entry, "uuid");
        return raw == null ? null : parseUuid(raw);
    }

    static @Nullable UUID parseUuid(String raw) {
        try {
            return UUID.fromString(raw);
        } catch (IllegalArgumentException e) {
            return null;
        }
    }

    private Known remember(UUID uuid, String name) {
        Known known = byUuid.computeIfAbsent(uuid, id -> new Known(id, name));
        if (!known.name.equals(name)) {
            byName.remove(known.name.toLowerCase(Locale.ROOT), uuid);
            known.name = name;
        }
        byName.put(name.toLowerCase(Locale.ROOT), uuid);
        return known;
    }

    /** Records a join. */
    public void join(UUID uuid, String name) {
        long now = System.currentTimeMillis();
        Known known = remember(uuid, name);
        known.returning = known.played;
        known.played = true;
        if (known.firstPlayed == 0) {
            known.firstPlayed = now;
        }
        known.lastLogin = now;
        known.lastSeen = now;
    }

    /** Records a quit. */
    public void quit(UUID uuid) {
        Known known = byUuid.get(uuid);
        if (known != null) {
            long now = System.currentTimeMillis();
            known.lastPlayed = now;
            known.lastSeen = now;
        }
    }

    @Nullable Known known(UUID uuid) {
        return byUuid.get(uuid);
    }

    /** Looks up the account of a name among names seen and the Rust name cache, never waiting. */
    public @Nullable UUID uuidOf(String name) {
        UUID seen = byName.get(name.toLowerCase(Locale.ROOT));
        if (seen != null) {
            return seen;
        }
        NameCache.Account cached = NameCache.cached(name);
        if (cached == null) {
            return null;
        }
        remember(cached.id(), cached.name());
        return cached.id();
    }

    /** Resolves a name like Paper, where a miss asks the profile service and blocks. */
    public NameCache.@Nullable Account resolve(String name) {
        NameCache.Account found = NameCache.lookup(name);
        if (found != null) {
            remember(found.id(), found.name());
            return found;
        }
        if (NameCache.available()) {
            return null;
        }
        UUID seen = byName.get(name.toLowerCase(Locale.ROOT));
        if (seen == null) {
            return null;
        }
        String known = nameOf(seen);
        return new NameCache.Account(seen, known != null ? known : name);
    }

    /** Returns the last known name of an account, from names seen or the Rust name cache. */
    public @Nullable String nameOf(UUID uuid) {
        Known known = byUuid.get(uuid);
        return known != null ? known.name : NameCache.nameOf(uuid);
    }

    /** Returns the wrapper of an account, creating it on first use. */
    public MagnetiteOfflinePlayer get(UUID uuid, @Nullable String name) {
        if (name != null && !byUuid.containsKey(uuid)) {
            remember(uuid, name);
        }
        return wrappers.computeIfAbsent(uuid, id -> new MagnetiteOfflinePlayer(server, this, id));
    }

    /** Returns every account that played on this server. */
    public Collection<MagnetiteOfflinePlayer> all() {
        List<MagnetiteOfflinePlayer> out = new ArrayList<>();
        for (Known known : byUuid.values()) {
            if (known.played) {
                out.add(get(known.uuid, null));
            }
        }
        return out;
    }

    // Account lists

    private List<String[]> localList(int list) {
        return local.computeIfAbsent(list, k -> new ArrayList<>());
    }

    /** Builds a record of seven texts, where missing name, reason and source become empty. */
    static String[] record(String target, @Nullable String name, String level, @Nullable String source,
            @Nullable String reason) {
        return new String[] {target, name == null ? "" : name, level, source == null ? "" : source,
            reason == null ? "" : reason, formatDate(new Date()), FOREVER};
    }

    /** Formats a date like the vanilla json files, null for forever. */
    static String formatDate(@Nullable Date date) {
        return date == null ? FOREVER : DATES.format(ZonedDateTime.ofInstant(date.toInstant(), ZoneId.systemDefault()));
    }

    /** Parses a date of the vanilla json files, null for forever and unreadable text. */
    static @Nullable Date parseDate(String text) {
        if (text.isEmpty() || text.equalsIgnoreCase(FOREVER)) {
            return null;
        }
        try {
            return Date.from(ZonedDateTime.parse(text, DATES).toInstant());
        } catch (DateTimeParseException e) {
            return null;
        }
    }

    /** Returns the records of an account list, from Rust when the table has the slot. */
    public List<String[]> records(int list) {
        if (Native.abi2()) {
            return Wire.records(Native.accountList(list));
        }
        synchronized (local) {
            return new ArrayList<>(localList(list));
        }
    }

    /** Adds or removes one record matched by its first field, true when the list changed. */
    public boolean edit(int list, int op, String[] record) {
        if (Native.abi2()) {
            Wire.Writer out = new Wire.Writer();
            for (String field : record) {
                out.text(field);
            }
            return Native.accountListEdit(list, op, out.toBytes()) == 0;
        }
        synchronized (local) {
            List<String[]> entries = localList(list);
            boolean present = entries.removeIf(entry -> entry[TARGET].equalsIgnoreCase(record[TARGET]));
            if (op == Abi.LIST_ADD) {
                entries.add(record.clone());
                return !present;
            }
            return present;
        }
    }

    /** Finds the record of a target, or null when it is not listed. */
    public String @Nullable [] find(int list, String target) {
        for (String[] record : records(list)) {
            if (record[TARGET].equalsIgnoreCase(target)) {
                return record;
            }
        }
        return null;
    }

    private Set<UUID> uuids(int list) {
        Set<UUID> out = new LinkedHashSet<>();
        for (String[] record : records(list)) {
            UUID uuid = parseUuid(record[TARGET]);
            if (uuid != null) {
                out.add(uuid);
            }
        }
        return out;
    }

    /** Tells whether an account is an operator. */
    public boolean isOp(UUID uuid) {
        String[] record = find(Abi.LIST_OPS, uuid.toString());
        return record != null && !record[LEVEL].equals("0");
    }

    /** Grants or revokes operator status, true if it changed. */
    public boolean setOp(UUID uuid, boolean op) {
        String[] record = record(uuid.toString(), nameOf(uuid), Integer.toString(opLevel), "", "");
        return edit(Abi.LIST_OPS, op ? Abi.LIST_ADD : Abi.LIST_REMOVE, record);
    }

    /** Returns the UUIDs of the operators, read from the host each call. */
    public Set<UUID> operators() {
        return uuids(Abi.LIST_OPS);
    }

    /** Tells whether an account is whitelisted. */
    public boolean isWhitelisted(UUID uuid) {
        return find(Abi.LIST_WHITELIST, uuid.toString()) != null;
    }

    /** Adds or removes an account from the whitelist. */
    public void setWhitelisted(UUID uuid, boolean listed) {
        edit(Abi.LIST_WHITELIST, listed ? Abi.LIST_ADD : Abi.LIST_REMOVE,
                record(uuid.toString(), nameOf(uuid), "", "", ""));
    }

    /** Returns the UUIDs on the whitelist, read from the host each call. */
    public Set<UUID> whitelisted() {
        return uuids(Abi.LIST_WHITELIST);
    }

    /** Tells whether a ban record is still in force, false once it expired. */
    static boolean active(String[] record) {
        Date expires = parseDate(record[EXPIRES]);
        return expires == null || expires.after(new Date());
    }

    /** Tells whether an account is banned while a ban is in force. */
    public boolean isBanned(UUID uuid) {
        String[] record = find(Abi.LIST_BANNED_PLAYERS, uuid.toString());
        return record != null && active(record);
    }

    /** Returns the banned accounts whose ban is in force. */
    public Set<UUID> banned() {
        Set<UUID> out = new LinkedHashSet<>();
        for (String[] record : records(Abi.LIST_BANNED_PLAYERS)) {
            UUID uuid = parseUuid(record[TARGET]);
            if (uuid != null && active(record)) {
                out.add(uuid);
            }
        }
        return out;
    }

    /** Returns the banned players as a Bukkit ban list. */
    public ProfileBanList profileBans() {
        return new ProfileBans(this);
    }

    /** Returns the banned addresses as a Bukkit ban list. */
    public IpBanList addressBans() {
        return new AddressBans(this);
    }

    /** Returns the banned addresses whose ban is in force. */
    public Set<String> bannedAddresses() {
        Set<String> out = new LinkedHashSet<>();
        for (String[] record : records(Abi.LIST_BANNED_IPS)) {
            if (active(record)) {
                out.add(record[TARGET]);
            }
        }
        return out;
    }
}
