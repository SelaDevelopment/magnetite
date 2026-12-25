package dev.magnetite.bridge.vanilla;

import com.google.common.base.Supplier;
import com.google.common.base.Suppliers;
import com.mojang.authlib.GameProfile;
import com.mojang.authlib.GameProfileRepository;
import com.mojang.authlib.ProfileLookupCallback;
import com.mojang.authlib.exceptions.AuthenticationException;
import com.mojang.authlib.exceptions.AuthenticationUnavailableException;
import com.mojang.authlib.minecraft.InsecurePublicKeyException;
import com.mojang.authlib.minecraft.MinecraftProfileTextures;
import com.mojang.authlib.minecraft.SessionService;
import com.mojang.authlib.properties.Property;
import com.mojang.authlib.services.MinecraftServicesDiscoveryService;
import com.mojang.authlib.services.ProfileResult;
import com.mojang.authlib.services.ServicesKeySet;
import java.net.InetAddress;
import java.net.Proxy;
import java.util.Optional;
import java.util.UUID;
import net.minecraft.SharedConstants;
import net.minecraft.server.Services;
import net.minecraft.server.players.NameAndId;
import net.minecraft.server.players.ProfileResolver;
import net.minecraft.server.players.UserNameToIdResolver;
import org.bukkit.Bukkit;
import org.bukkit.OfflinePlayer;
import org.jspecify.annotations.Nullable;

/** The account services plugins ask the server object for. Each one starts with its first call. */
public final class LiveServices {

    private LiveServices() {
    }

    /** Creates the services. */
    public static Services create() {
        Supplier<MinecraftServicesDiscoveryService> access = Suppliers.memoize(() ->
                MinecraftServicesDiscoveryService.create(Proxy.NO_PROXY, SharedConstants.getCurrentVersion().id()));
        SessionService sessions = new Sessions(Suppliers.memoize(() -> access.get().createMinecraftSessionService()));
        GameProfileRepository profiles = new Profiles(Suppliers.memoize(() -> access.get().createProfileRepository()));
        Names names = new Names(profiles);
        Supplier<ServicesKeySet> keys = Suppliers.memoize(() -> access.get().getServicesKeySet());
        return new Services(sessions, kind -> keys.get().keys(kind), profiles, names,
                new Accounts(Suppliers.memoize(() -> new ProfileResolver.Cached(sessions, names))));
    }

    /** Tells whether a session service is the one of the server. */
    static boolean isOwn(SessionService service) {
        return service instanceof Sessions;
    }

    /** The session service of Mojang. */
    private record Sessions(Supplier<SessionService> live) implements SessionService {

        @Override
        public void joinServer(UUID id, String token, String digest) throws AuthenticationException {
            live.get().joinServer(id, token, digest);
        }

        @Override
        public @Nullable ProfileResult hasJoinedServer(String name, String digest, @Nullable InetAddress address)
                throws AuthenticationUnavailableException {
            return live.get().hasJoinedServer(name, digest, address);
        }

        @Override
        public @Nullable Property getPackedTextures(GameProfile profile) {
            return live.get().getPackedTextures(profile);
        }

        @Override
        public MinecraftProfileTextures unpackTextures(Property packed) {
            return live.get().unpackTextures(packed);
        }

        @Override
        public @Nullable ProfileResult fetchProfile(UUID id, boolean signed) {
            return live.get().fetchProfile(id, signed);
        }

        @Override
        public String getSecurePropertyValue(Property property) throws InsecurePublicKeyException {
            return live.get().getSecurePropertyValue(property);
        }
    }

    /** The account names of Mojang. */
    private record Profiles(Supplier<GameProfileRepository> live) implements GameProfileRepository {

        @Override
        public void findProfilesByNames(String[] names, ProfileLookupCallback callback) {
            live.get().findProfilesByNames(names, callback);
        }

        @Override
        public Optional<com.mojang.authlib.services.response.NameAndId> findProfileByName(String name) {
            return live.get().findProfileByName(name);
        }
    }

    /** Finds whole profiles. */
    private record Accounts(Supplier<ProfileResolver> live) implements ProfileResolver {

        @Override
        public Optional<GameProfile> fetchByName(String name) {
            return live.get().fetchByName(name);
        }

        @Override
        public Optional<GameProfile> fetchById(UUID id) {
            return live.get().fetchById(id);
        }
    }

    /** Finds accounts by name and id. Rust keeps the known ones. */
    record Names(GameProfileRepository profiles) implements UserNameToIdResolver {

        @Override
        public Optional<NameAndId> get(String name) {
            if (name.isBlank()) {
                return Optional.empty();
            }
            OfflinePlayer known = Bukkit.getOfflinePlayerIfCached(name);
            if (known != null) {
                String spelled = known.getName();
                return Optional.of(new NameAndId(known.getUniqueId(), spelled == null ? name : spelled));
            }
            if (Bukkit.getOnlineMode()) {
                return profiles.findProfileByName(name).map(NameAndId::new);
            }
            return Optional.of(NameAndId.createOffline(name));
        }

        @Override
        public Optional<NameAndId> get(UUID id) {
            return Optional.ofNullable(Bukkit.getOfflinePlayer(id).getName()).map(name -> new NameAndId(id, name));
        }

        @Override
        public void add(NameAndId who) {
            // Rust adds everyone who joins.
        }

        @Override
        public void resolveOfflineUsers(boolean value) {
            // The online mode of the server decides.
        }

        @Override
        public void save() {
            // Rust saves the names.
        }
    }
}
