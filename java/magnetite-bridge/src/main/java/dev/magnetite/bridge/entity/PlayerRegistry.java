package dev.magnetite.bridge.entity;

import dev.magnetite.bridge.Native;
import dev.magnetite.bridge.net.PlayerChannel;
import dev.magnetite.bridge.net.PlayerChannels;
import java.util.ArrayList;
import java.util.Collection;
import java.util.Collections;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Optional;
import java.util.UUID;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.function.LongSupplier;
import org.bukkit.Server;
import org.bukkit.World;
import org.bukkit.entity.Player;
import org.jspecify.annotations.Nullable;

/** Online players by entity id. */
public final class PlayerRegistry {

    private final Server server;
    private final World world;
    private final LongSupplier tick;
    private final OfflinePlayerStore accounts;
    private final PlayerMetadataStore metadata;
    private final Map<Integer, MagnetitePlayer> byId = new ConcurrentHashMap<>();
    // Players whose login event ran before they joined.
    private final Map<Integer, MagnetitePlayer> waiting = new ConcurrentHashMap<>();
    // The channels of players by entity id.
    private final Map<Integer, Optional<PlayerChannel>> linked = new ConcurrentHashMap<>();
    private final Map<UUID, MagnetitePlayer> byUuid = new ConcurrentHashMap<>();
    private final List<MagnetitePlayer> ordered = new CopyOnWriteArrayList<>();
    private final Collection<MagnetitePlayer> view = Collections.unmodifiableList(ordered);
    private volatile @Nullable MagnetitePlayer left;
    // The player whose login event runs.
    private volatile int asking = -1;

    /** Creates an empty registry. */
    public PlayerRegistry(Server server, World world, LongSupplier tick, OfflinePlayerStore accounts,
            PlayerMetadataStore metadata) {
        this.server = server;
        this.world = world;
        this.tick = tick;
        this.accounts = accounts;
        this.metadata = metadata;
    }

    /** Returns the player for an id. */
    public @Nullable MagnetitePlayer getOrCreate(int id) {
        MagnetitePlayer known = byId.get(id);
        if (known != null) {
            return known;
        }
        MagnetitePlayer player = awaited(id);
        if (player == null || id == asking || Native.playerName(id) == null) {
            return player;
        }
        waiting.remove(id);
        UUID uuid = player.getUniqueId();
        MagnetitePlayer stale = byUuid.get(uuid);
        if (stale != null) {
            // Same account under a new entity id.
            remove(stale);
        }
        accounts.join(uuid, player.getName());
        link(player);
        linked.get(id).ifPresent(channel -> PlayerChannels.put(uuid, channel));
        player.startChannels();
        player.enter();
        byId.put(id, player);
        byUuid.put(uuid, player);
        ordered.add(player);
        return player;
    }

    /** Ties a player to the channel of its connection once. */
    public void link(MagnetitePlayer player) {
        Optional<PlayerChannel> known = linked.get(player.id());
        if (known == null || known.isEmpty()) {
            linked.put(player.id(), Optional.ofNullable(
                    PlayerChannels.bind(player, player.id())));
        }
    }

    private void unlink(MagnetitePlayer player) {
        Optional<PlayerChannel> channel = linked.remove(player.id());
        if (channel != null && channel.isPresent()) {
            PlayerChannels.unbind(player.getUniqueId(), channel.get());
        }
    }

    /** Returns the player of a login that nobody else finds before the join. */
    public @Nullable MagnetitePlayer awaited(int id) {
        MagnetitePlayer known = waiting.get(id);
        if (known != null) {
            return known;
        }
        String name = Native.playerName(id);
        UUID uuid = Native.playerUuid(id);
        if (name == null || uuid == null) {
            return null;
        }
        MagnetitePlayer player = new MagnetitePlayer(server, world, id, name, uuid, tick.getAsLong(), accounts, metadata);
        waiting.put(id, player);
        return player;
    }

    /** Keeps a player out of the lists while its login event runs. */
    public void ask(int id, Runnable event) {
        asking = id;
        try {
            event.run();
        } finally {
            asking = -1;
        }
    }

    /** Drops the player of a login that never joins. */
    public void forget(int id) {
        MagnetitePlayer player = waiting.remove(id);
        if (player != null) {
            unlink(player);
            player.invalidate();
        }
    }

    /** Returns a known player. One who logged in counts from the first call for the joining player. */
    public @Nullable MagnetitePlayer get(int id) {
        MagnetitePlayer known = byId.get(id);
        return known == null && waiting.containsKey(id) && Native.playerName(id) != null ? getOrCreate(id) : known;
    }

    /** Returns a known player or the one that left last. */
    public @Nullable MagnetitePlayer leaver(int id) {
        MagnetitePlayer gone = left;
        return gone != null && gone.id() == id ? gone : getOrCreate(id);
    }

    /** Returns a player by UUID. */
    public @Nullable MagnetitePlayer get(UUID uuid) {
        return byUuid.get(uuid);
    }

    /** Returns a player whose name matches. */
    public @Nullable MagnetitePlayer getExact(String name) {
        for (MagnetitePlayer player : ordered) {
            if (player.getName().equalsIgnoreCase(name)) {
                return player;
            }
        }
        return null;
    }

    /** Returns the closest player whose name starts with a prefix. */
    public @Nullable MagnetitePlayer getByPrefix(String name) {
        MagnetitePlayer found = getExact(name);
        if (found != null) {
            return found;
        }
        String lower = name.toLowerCase(Locale.ROOT);
        int best = Integer.MAX_VALUE;
        for (MagnetitePlayer player : ordered) {
            if (player.getName().toLowerCase(Locale.ROOT).startsWith(lower)) {
                int delta = Math.abs(player.getName().length() - lower.length());
                if (delta < best) {
                    found = player;
                    best = delta;
                }
            }
        }
        return found;
    }

    /** Returns every player whose name contains a partial name. */
    public List<Player> match(String partial) {
        List<Player> matches = new ArrayList<>();
        String lower = partial.toLowerCase(Locale.ROOT);
        for (MagnetitePlayer player : ordered) {
            String candidate = player.getName();
            if (candidate.equalsIgnoreCase(partial)) {
                return List.of(player);
            }
            if (candidate.toLowerCase(Locale.ROOT).contains(lower)) {
                matches.add(player);
            }
        }
        return matches;
    }

    /** Removes a player and invalidates it. */
    public void remove(MagnetitePlayer player) {
        unlink(player);
        byId.remove(player.id(), player);
        byUuid.remove(player.getUniqueId(), player);
        ordered.remove(player);
        player.invalidate();
        left = player;
    }

    /** Returns a live read only view in join order. */
    public Collection<MagnetitePlayer> online() {
        return view;
    }
}
