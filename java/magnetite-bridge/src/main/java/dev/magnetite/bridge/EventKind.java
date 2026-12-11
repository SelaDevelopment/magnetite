package dev.magnetite.bridge;

import com.destroystokyo.paper.event.server.AsyncTabCompleteEvent;
import org.bukkit.event.Event;
import org.bukkit.event.HandlerList;
import org.bukkit.event.player.AsyncPlayerChatEvent;
import org.bukkit.event.player.AsyncPlayerPreLoginEvent;
import org.bukkit.event.player.PlayerCommandPreprocessEvent;
import org.bukkit.event.player.PlayerJoinEvent;
import org.bukkit.event.player.PlayerLoginEvent;
import org.bukkit.event.player.PlayerMoveEvent;
import org.bukkit.event.player.PlayerQuitEvent;
import org.jspecify.annotations.Nullable;

/** Event kinds that have a flag byte in the table, in flag index order. */
@SuppressWarnings({"deprecation", "removal"})
public enum EventKind {
    /** Player join. */
    JOIN(PlayerJoinEvent.class),
    /** Player quit. */
    QUIT(PlayerQuitEvent.class),
    /** Player move. */
    MOVE(PlayerMoveEvent.class),
    /** Player chat. */
    CHAT(AsyncPlayerChatEvent.class),
    /** Player command. */
    COMMAND(PlayerCommandPreprocessEvent.class),
    /** Async pre login, version 2. */
    PRE_LOGIN(AsyncPlayerPreLoginEvent.class),
    /** Login before spawn, version 2. */
    LOGIN(PlayerLoginEvent.class),
    /** Tab completion, version 2. Plugin tab completers also set it. */
    TAB_COMPLETE(AsyncTabCompleteEvent.class),
    /** Incoming plugin messages, version 2. Registered incoming channels set it. */
    PLUGIN_MESSAGE(Event.class);

    /** Number of kinds a version 1 table carries. */
    public static final int V1_KINDS = 5;

    private final Class<? extends Event> eventClass;

    EventKind(Class<? extends Event> eventClass) {
        this.eventClass = eventClass;
    }

    /** Returns the flag byte index. */
    public int index() {
        return ordinal();
    }

    /** Returns the Bukkit event fired for this kind. */
    public Class<? extends Event> eventClass() {
        return eventClass;
    }

    /** Returns the handler list of the event, or null for plugin messages, which have none. */
    public @Nullable HandlerList handlers() {
        return switch (this) {
            case JOIN -> PlayerJoinEvent.getHandlerList();
            case QUIT -> PlayerQuitEvent.getHandlerList();
            case MOVE -> PlayerMoveEvent.getHandlerList();
            case CHAT -> AsyncPlayerChatEvent.getHandlerList();
            case COMMAND -> PlayerCommandPreprocessEvent.getHandlerList();
            case PRE_LOGIN -> AsyncPlayerPreLoginEvent.getHandlerList();
            case LOGIN -> PlayerLoginEvent.getHandlerList();
            case TAB_COMPLETE -> AsyncTabCompleteEvent.getHandlerList();
            case PLUGIN_MESSAGE -> null;
        };
    }
}
