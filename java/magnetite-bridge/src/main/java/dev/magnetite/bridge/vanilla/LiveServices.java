package dev.magnetite.bridge.vanilla;

import com.mojang.authlib.GameProfileRepository;
import com.mojang.authlib.minecraft.SessionService;
import com.mojang.authlib.services.MinecraftServicesDiscoveryService;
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

/** The account services plugins ask the server object for. Made when the first plugin asks. */
public final class LiveServices {

    private static final Services SERVICES = create();

    private LiveServices() {
    }

    /** Returns the services. */
    public static Services get() {
        return SERVICES;
    }

    private static Services create() {
        MinecraftServicesDiscoveryService access = MinecraftServicesDiscoveryService.create(
                Proxy.NO_PROXY, SharedConstants.getCurrentVersion().id());
        SessionService sessions = access.createMinecraftSessionService();
        GameProfileRepository profiles = access.createProfileRepository();
        Names names = new Names(profiles);
        return new Services(sessions, access.getServicesKeySet(), profiles, names,
                new ProfileResolver.Cached(sessions, names));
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
