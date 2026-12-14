package dev.magnetite.bridge.entity;

import com.destroystokyo.paper.profile.PlayerProfile;
import com.destroystokyo.paper.profile.ProfileProperty;
import dev.magnetite.bridge.base.AbstractPlayerProfile;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Collection;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.Set;
import java.util.UUID;
import java.util.concurrent.CompletableFuture;
import org.bukkit.Bukkit;
import org.bukkit.configuration.serialization.SerializableAs;
import org.bukkit.profile.PlayerTextures;
import org.jspecify.annotations.Nullable;

/** A game profile, names resolved by the Rust name cache. */
@SerializableAs("PlayerProfile")
@SuppressWarnings({"deprecation", "removal"})
public class MagnetitePlayerProfile extends AbstractPlayerProfile {

    private volatile @Nullable UUID id;
    private volatile @Nullable String name;
    private final Map<String, ProfileProperty> properties = new LinkedHashMap<>();

    /** Creates a profile. */
    public MagnetitePlayerProfile(@Nullable UUID id, @Nullable String name) {
        this(id, name, true);
    }

    /** Creates a profile that may lack id and name when from saved data. */
    protected MagnetitePlayerProfile(@Nullable UUID id, @Nullable String name, boolean check) {
        if (check && id == null && name == null) {
            throw new IllegalArgumentException("Name and ID cannot both be null");
        }
        this.id = id;
        this.name = name;
    }

    /** Creates a profile from saved data with properties, a later one replacing an earlier. */
    protected MagnetitePlayerProfile(@Nullable UUID id, @Nullable String name,
            Collection<ProfileProperty> properties) {
        this(id, name, false);
        for (ProfileProperty property : properties) {
            this.properties.put(property.getName(), property);
        }
    }

    /** Creates a profile of the class the server hands plugins, CraftPlayerProfile if authlib. */
    public static MagnetitePlayerProfile of(@Nullable UUID id, @Nullable String name) {
        if (id == null && name == null) {
            throw new IllegalArgumentException("Name and ID cannot both be null");
        }
        return create(id, name);
    }

    /** Creates a profile from saved data such as a head profile, or null when it holds nothing. */
    public static @Nullable MagnetitePlayerProfile ofData(@Nullable UUID id, @Nullable String name,
            Collection<ProfileProperty> properties) {
        if (id == null && name == null && properties.isEmpty()) {
            return null;
        }
        MagnetitePlayerProfile profile = create(id, name);
        profile.setProperties(properties);
        return profile;
    }

    private static MagnetitePlayerProfile create(@Nullable UUID id, @Nullable String name) {
        return Authlib.present() ? AuthlibProfiles.create(id, name) : new MagnetitePlayerProfile(id, name, false);
    }

    @Override
    public @Nullable UUID getId() {
        return id;
    }

    @Override
    public @Nullable UUID getUniqueId() {
        return id;
    }

    @Override
    public @Nullable UUID setId(@Nullable UUID uuid) {
        UUID previous = id;
        id = uuid;
        return previous;
    }

    @Override
    public @Nullable String getName() {
        return name;
    }

    @Override
    public @Nullable String setName(@Nullable String newName) {
        String previous = name;
        name = newName;
        return previous;
    }

    @Override
    public PlayerTextures getTextures() {
        return new MagnetitePlayerTextures(this);
    }

    @Override
    public void setTextures(@Nullable PlayerTextures textures) {
        MagnetitePlayerTextures own = new MagnetitePlayerTextures(this);
        if (textures == null) {
            own.clear();
        } else {
            own.copyFrom(textures);
        }
    }

    /** Returns a property by name, or null. */
    synchronized @Nullable ProfileProperty property(String name) {
        return properties.get(name);
    }

    @Override
    public synchronized Set<ProfileProperty> getProperties() {
        return new LinkedHashSet<>(properties.values());
    }

    @Override
    public synchronized boolean hasProperty(@Nullable String property) {
        return properties.containsKey(property);
    }

    @Override
    public synchronized void setProperty(ProfileProperty property) {
        properties.put(property.getName(), property);
    }

    @Override
    public synchronized void setProperties(Collection<ProfileProperty> newProperties) {
        for (ProfileProperty property : newProperties) {
            properties.put(property.getName(), property);
        }
    }

    @Override
    public synchronized boolean removeProperty(@Nullable String property) {
        return properties.remove(property) != null;
    }

    @Override
    public synchronized void clearProperties() {
        properties.clear();
    }

    @Override
    public boolean isComplete() {
        return id != null && name != null;
    }

    // Paper proxy online mode, which decides whether names have real accounts.
    private static boolean proxyOnlineMode() {
        return Bukkit.getServer() == null || Bukkit.getServer().getServerConfig().isProxyOnlineMode();
    }

    @Override
    public boolean completeFromCache() {
        return completeFromCache(false, proxyOnlineMode());
    }

    @Override
    public boolean completeFromCache(boolean onlineMode) {
        return completeFromCache(false, onlineMode);
    }

    // A name gets its account from the name cache, offline mode the offline UUID.
    @Override
    public boolean completeFromCache(boolean lookupUUID, boolean onlineMode) {
        String currentName = name;
        if (id == null && currentName != null) {
            NameCache.Account found;
            if (!onlineMode) {
                byte[] seed = ("OfflinePlayer:" + currentName).getBytes(StandardCharsets.UTF_8);
                found = new NameCache.Account(UUID.nameUUIDFromBytes(seed), currentName);
            } else if (lookupUUID) {
                found = NameCache.lookup(currentName);
            } else {
                found = NameCache.cached(currentName);
            }
            if (found == null && !NameCache.available()) {
                UUID seen = Bukkit.getPlayerUniqueId(currentName);
                found = seen == null ? null : new NameCache.Account(seen, currentName);
            }
            if (found != null) {
                id = found.id();
                name = found.name();
            }
        }
        UUID currentId = id;
        if (name == null && currentId != null) {
            String known = NameCache.nameOf(currentId);
            if (known == null) {
                known = Bukkit.getOfflinePlayer(currentId).getName();
            }
            if (known != null) {
                name = known;
            }
        }
        return isComplete();
    }

    @Override
    public boolean complete(boolean textures) {
        return complete(textures, proxyOnlineMode());
    }

    // The session server fills in signed textures and the account is cached.
    @Override
    public boolean complete(boolean textures, boolean onlineMode) {
        if (isComplete() && (!textures || hasProperty("textures"))) {
            return true;
        }
        boolean fromCache = completeFromCache(true, onlineMode);
        UUID currentId = id;
        if (onlineMode && currentId != null && (!fromCache || textures && !hasProperty("textures"))) {
            NameCache.Fetched fetched = NameCache.fetch(currentId);
            if (fetched != null) {
                synchronized (this) {
                    properties.clear();
                    for (ProfileProperty property : fetched.properties()) {
                        properties.put(property.getName(), property);
                    }
                }
                if (name == null) {
                    name = fetched.name();
                }
            }
        }
        return isComplete() && (!onlineMode || !textures || hasProperty("textures"));
    }

    @Override
    public CompletableFuture<PlayerProfile> update() {
        // A copy completes off the calling thread, since a lookup may block.
        return CompletableFuture.supplyAsync(() -> {
            PlayerProfile copy = clone();
            copy.complete(true);
            return copy;
        }, NameCache.EXECUTOR);
    }

    @Override
    public synchronized PlayerProfile clone() {
        MagnetitePlayerProfile copy = create(id, name);
        copy.properties.putAll(properties);
        return copy;
    }

    @Override
    public synchronized Map<String, Object> serialize() {
        Map<String, Object> out = new LinkedHashMap<>();
        UUID currentId = id;
        String currentName = name;
        if (currentId != null) {
            out.put("uniqueId", currentId.toString());
        }
        if (currentName != null) {
            out.put("name", currentName);
        }
        if (!properties.isEmpty()) {
            List<Map<String, Object>> saved = new ArrayList<>();
            for (ProfileProperty property : properties.values()) {
                Map<String, Object> entry = new LinkedHashMap<>();
                entry.put("name", property.getName());
                entry.put("value", property.getValue());
                if (property.getSignature() != null) {
                    entry.put("signature", property.getSignature());
                }
                saved.add(entry);
            }
            out.put("properties", saved);
        }
        return out;
    }

    /** Reads a profile from a configuration file. */
    public static MagnetitePlayerProfile deserialize(Map<String, Object> saved) {
        UUID id = saved.get("uniqueId") instanceof String s ? UUID.fromString(s) : null;
        MagnetitePlayerProfile profile = create(id, saved.get("name") instanceof String s ? s : null);
        if (saved.get("properties") instanceof List<?> list) {
            for (Object o : list) {
                if (o instanceof Map<?, ?> p && p.get("name") instanceof String key
                        && p.get("value") instanceof String value) {
                    String signature = p.get("signature") instanceof String s ? s : null;
                    profile.setProperty(new ProfileProperty(key, value, signature));
                }
            }
        }
        return profile;
    }

    @Override
    public boolean equals(Object obj) {
        return obj instanceof MagnetitePlayerProfile other && Objects.equals(id, other.id)
                && Objects.equals(name, other.name);
    }

    @Override
    public int hashCode() {
        return Objects.hash(id, name);
    }

    @Override
    public String toString() {
        return "MagnetitePlayerProfile{id=" + id + ", name=" + name + "}";
    }
}
