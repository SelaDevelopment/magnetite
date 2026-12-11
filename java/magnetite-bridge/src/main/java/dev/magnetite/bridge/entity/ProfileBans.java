package dev.magnetite.bridge.entity;

import com.destroystokyo.paper.profile.PlayerProfile;
import dev.magnetite.bridge.Abi;
import java.time.Duration;
import java.time.Instant;
import java.util.Date;
import java.util.UUID;
import org.bukkit.BanEntry;
import org.bukkit.ban.ProfileBanList;
import org.jspecify.annotations.Nullable;

/** The banned players list. Targets are profiles, keyed by UUID in Rust. */
@SuppressWarnings({"deprecation", "removal"})
final class ProfileBans extends AccountBans<PlayerProfile> implements ProfileBanList {

    ProfileBans(OfflinePlayerStore store) {
        super(store, Abi.LIST_BANNED_PLAYERS);
    }

    private @Nullable UUID uuidOf(org.bukkit.profile.PlayerProfile profile) {
        UUID id = profile.getUniqueId();
        String name = profile.getName();
        return id != null ? id : name == null ? null : store.uuidOf(name);
    }

    private static PlayerProfile paper(org.bukkit.profile.PlayerProfile profile) {
        return profile instanceof PlayerProfile paper ? paper
                : new MagnetitePlayerProfile(profile.getUniqueId(), profile.getName());
    }

    @Override
    String key(PlayerProfile target) {
        UUID id = uuidOf(target);
        if (id == null) {
            throw new IllegalArgumentException("The profile of " + target.getName() + " has no UUID");
        }
        return id.toString();
    }

    // A name target goes through the name cache like the Paper getProfile, which may block.
    @Override
    @Nullable String key(String target) {
        UUID id = OfflinePlayerStore.parseUuid(target);
        if (id == null) {
            NameCache.Account found = store.resolve(target);
            id = found == null ? null : found.id();
        }
        return id == null ? null : id.toString();
    }

    @Override
    @Nullable PlayerProfile parse(String target) {
        UUID id = OfflinePlayerStore.parseUuid(target);
        if (id != null) {
            return new MagnetitePlayerProfile(id, store.nameOf(id));
        }
        NameCache.Account found = store.resolve(target);
        return found == null ? null : new MagnetitePlayerProfile(found.id(), found.name());
    }

    @Override
    @Nullable PlayerProfile target(String[] record) {
        UUID id = OfflinePlayerStore.parseUuid(record[OfflinePlayerStore.TARGET]);
        String name = record[OfflinePlayerStore.NAME];
        return id == null ? null : new MagnetitePlayerProfile(id, name.isEmpty() ? null : name);
    }

    @Override
    @Nullable String name(PlayerProfile target) {
        String name = target.getName();
        UUID id = uuidOf(target);
        return name != null ? name : id == null ? null : store.nameOf(id);
    }

    @Override
    String display(String[] record) {
        String name = record[OfflinePlayerStore.NAME];
        return name.isEmpty() ? record[OfflinePlayerStore.TARGET] : name;
    }

    @Override
    @SuppressWarnings("unchecked")
    public <E extends BanEntry<? super PlayerProfile>> E addBan(org.bukkit.profile.PlayerProfile target,
            @Nullable String reason, @Nullable Date expires, @Nullable String source) {
        return (E) addBan(paper(target), reason, expires, source);
    }

    @Override
    @SuppressWarnings("unchecked")
    public <E extends BanEntry<? super PlayerProfile>> E addBan(org.bukkit.profile.PlayerProfile target,
            @Nullable String reason, @Nullable Instant expires, @Nullable String source) {
        return (E) addBan(paper(target), reason, expires, source);
    }

    @Override
    @SuppressWarnings("unchecked")
    public <E extends BanEntry<? super PlayerProfile>> E addBan(org.bukkit.profile.PlayerProfile target,
            @Nullable String reason, @Nullable Duration duration, @Nullable String source) {
        return (E) addBan(paper(target), reason, duration, source);
    }

    @Override
    @SuppressWarnings("unchecked")
    public <E extends BanEntry<? super PlayerProfile>> @Nullable E getBanEntry(org.bukkit.profile.PlayerProfile target) {
        return (E) getBanEntry(paper(target));
    }

    @Override
    public boolean isBanned(org.bukkit.profile.PlayerProfile target) {
        return isBanned(paper(target));
    }

    @Override
    public void pardon(org.bukkit.profile.PlayerProfile target) {
        pardon(paper(target));
    }
}
