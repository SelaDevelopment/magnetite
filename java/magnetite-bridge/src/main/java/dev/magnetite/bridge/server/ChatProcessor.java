package dev.magnetite.bridge.server;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Native;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.entity.MagnetitePlayer;
import io.papermc.paper.chat.ChatRenderer;
import io.papermc.paper.event.player.AsyncChatDecorateEvent;
import io.papermc.paper.event.player.AsyncChatEvent;
import io.papermc.paper.event.player.ChatEvent;
import java.time.Instant;
import java.util.ArrayList;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.logging.Level;
import net.kyori.adventure.audience.Audience;
import net.kyori.adventure.chat.SignedMessage;
import net.kyori.adventure.identity.Identity;
import net.kyori.adventure.text.Component;
import org.bukkit.entity.Player;
import org.bukkit.event.HandlerList;
import org.bukkit.event.player.AsyncPlayerChatEvent;
import org.bukkit.event.player.PlayerChatEvent;
import org.jspecify.annotations.Nullable;

/** Paper chat pipeline run per player on an async thread. */
@SuppressWarnings("deprecation")
final class ChatProcessor {

    private static final String DEFAULT_FORMAT = "<%1$s> %2$s";
    private static final int DELIVER = 1;
    private static final int RAW = 2;

    private final MagnetiteServer server;
    private final ExecutorService executor;
    private final Map<Integer, CompletableFuture<Void>> chains = new ConcurrentHashMap<>();
    private final AtomicInteger tickets = new AtomicInteger(1);

    ChatProcessor(MagnetiteServer server) {
        this.server = server;
        AtomicInteger counter = new AtomicInteger();
        this.executor = Executors.newCachedThreadPool(runnable -> {
            Thread t = new Thread(runnable, "Async Chat Thread - #" + counter.getAndIncrement());
            t.setDaemon(true);
            return t;
        });
    }

    /** A player message as Paper SignedMessage. */
    private record PlayerMessage(Identity identity, Instant timestamp, String message) implements SignedMessage {
        @Override
        public long salt() {
            return 0;
        }

        @Override
        public @Nullable Signature signature() {
            return null;
        }

        @Override
        public @Nullable Component unsignedContent() {
            return null;
        }
    }

    /** Queues a chat line. Returns the ticket Rust keeps. */
    int submit(MagnetitePlayer player, String message) {
        // A conversation takes the line instead.
        if (player.isConversing()) {
            player.acceptConversationInput(message);
            return 1;
        }
        boolean rust = HostCall.available();
        int ticket = rust ? nextTicket() : 1;
        int id = player.getEntityId();
        chains.compute(id, (key, previous) -> {
            CompletableFuture<Void> before = previous == null ? CompletableFuture.completedFuture(null) : previous;
            return before.handleAsync((v, t) -> {
                process(player, message, ticket, rust);
                return null;
            }, executor);
        });
        return ticket;
    }

    private int nextTicket() {
        while (true) {
            int t = tickets.incrementAndGet();
            if (t >= 2) {
                return t;
            }
            tickets.compareAndSet(t, 1);
        }
    }

    /** Forgets a player who left. */
    void quit(int id) {
        chains.remove(id);
    }

    /** Stops the chat threads. */
    void shutdown() {
        executor.shutdownNow();
    }

    private void process(MagnetitePlayer player, String text, int ticket, boolean rust) {
        try {
            Result result = run(player, text);
            if (rust) {
                deliver(ticket, player, result);
            } else {
                sendDirect(player, result);
            }
        } catch (Throwable t) {
            server.getLogger().log(Level.SEVERE, "Chat processing failed for " + player.getName(), t);
            if (rust) {
                HostCall.call(HostCall.CHAT_DELIVER, 0, new Wire.Writer().i32(ticket).i32(0).toBytes());
            }
        }
    }

    /** What the events decided about a chat line. */
    private record Result(boolean cancelled, ChatRenderer renderer, Component message, Component original,
            Set<Audience> viewers) {
    }

    private Result run(MagnetitePlayer player, String text) throws Exception {
        Component typed = Component.text(text);
        Component original = decorated(player, typed);
        String plain = original == typed ? text : Text.toLegacy(original);
        SignedMessage signed = new PlayerMessage(Identity.identity(player.getUniqueId()), Instant.now(), text);
        ChatRenderer renderer = ChatRenderer.defaultRenderer();
        Component message = original;
        Set<Audience> viewers = everyone();
        boolean cancelled = false;
        boolean legacyAsync = listens(AsyncPlayerChatEvent.getHandlerList());
        boolean legacySync = listens(PlayerChatEvent.getHandlerList());
        if (legacyAsync || legacySync) {
            Set<Player> recipients = new LinkedHashSet<>(server.players().online());
            AsyncPlayerChatEvent async = new AsyncPlayerChatEvent(true, player, plain, recipients);
            server.plugins().callEvent(async);
            String format = async.getFormat();
            String line = async.getMessage();
            Set<Player> targets = async.getRecipients();
            cancelled = async.isCancelled();
            if (legacySync) {
                PlayerChatEvent sync = new PlayerChatEvent(player, line, format, targets);
                sync.setCancelled(cancelled);
                onServerThread(() -> server.plugins().callEvent(sync));
                format = sync.getFormat();
                line = sync.getMessage();
                targets = sync.getRecipients();
                cancelled = sync.isCancelled();
            }
            renderer = legacyRenderer(format);
            // An untouched line stays the original.
            message = line.equals(plain) ? original : Text.fromLegacy(line);
            viewers = new LinkedHashSet<>(targets);
            viewers.add(server.getConsoleSender());
        }
        AsyncChatEvent event = new AsyncChatEvent(true, player, viewers, renderer, message, typed, signed);
        event.setCancelled(cancelled);
        server.plugins().callEvent(event);
        if (!listens(ChatEvent.getHandlerList())) {
            return new Result(event.isCancelled(), event.renderer(), event.message(), typed, event.viewers());
        }
        ChatEvent sync = new ChatEvent(player, event.viewers(), event.renderer(), event.message(), typed, signed);
        sync.setCancelled(event.isCancelled());
        onServerThread(() -> server.plugins().callEvent(sync));
        return new Result(sync.isCancelled(), sync.renderer(), sync.message(), typed, sync.viewers());
    }

    private Set<Audience> everyone() {
        Set<Audience> out = new LinkedHashSet<>(server.players().online());
        out.add(server.getConsoleSender());
        return out;
    }

    /** Returns a message after plugins decorated it. */
    Component decorated(@Nullable Player player, Component typed) {
        if (!listens(AsyncChatDecorateEvent.getHandlerList())) {
            return typed;
        }
        AsyncChatDecorateEvent event = new AsyncChatDecorateEvent(player, typed);
        server.plugins().callEventAnyThread(event);
        return event.isCancelled() || event.result().equals(typed) ? typed : event.result();
    }

    private static boolean listens(HandlerList handlers) {
        return handlers.getRegisteredListeners().length > 0;
    }

    private void onServerThread(Runnable work) throws Exception {
        server.onServerThread(() -> {
            work.run();
            return null;
        }).get(30, TimeUnit.SECONDS);
    }

    // Paper turns the default legacy format back into the default renderer.
    private static ChatRenderer legacyRenderer(String format) {
        if (DEFAULT_FORMAT.equals(format)) {
            return ChatRenderer.defaultRenderer();
        }
        return ChatRenderer.viewerUnaware((source, name, message) -> Text.fromLegacy(
                String.format(format, Text.toLegacy(name), Text.toLegacy(message))));
    }

    // The default renderer keeps the chat type and only a changed text goes unsigned.
    private void deliver(int ticket, MagnetitePlayer player, Result result) {
        Wire.Writer w = new Wire.Writer().i32(ticket);
        if (result.cancelled()) {
            HostCall.call(HostCall.CHAT_DELIVER, 0, w.i32(0).toBytes());
            return;
        }
        Component name = player.displayName();
        boolean plain = result.renderer() instanceof ChatRenderer.Default;
        boolean changed = !result.message().equals(result.original());
        String shared = plain && changed ? Text.toJson(result.message()) : "";
        List<MagnetitePlayer> targets = new ArrayList<>();
        for (Audience viewer : result.viewers()) {
            if (viewer instanceof MagnetitePlayer target) {
                targets.add(target);
            } else {
                viewer.sendMessage(result.renderer().render(player, name, result.message(), viewer));
            }
        }
        w.i32(DELIVER | (plain ? 0 : RAW)).text(Text.toJson(name)).i32(targets.size());
        for (MagnetitePlayer target : targets) {
            w.i32(target.getEntityId());
            w.text(plain ? shared : Text.toJson(result.renderer().render(player, name, result.message(), target)));
        }
        HostCall.Result r = HostCall.call(HostCall.CHAT_DELIVER, 0, w.toBytes());
        if (!r.ok()) {
            sendDirect(player, result);
        }
    }

    // Without the host call every viewer gets the rendered line as a system message.
    private void sendDirect(MagnetitePlayer player, Result result) {
        if (result.cancelled()) {
            return;
        }
        Component name = player.displayName();
        List<MagnetitePlayer> players = new ArrayList<>();
        for (Audience viewer : result.viewers()) {
            if (viewer instanceof MagnetitePlayer target) {
                players.add(target);
            } else {
                viewer.sendMessage(result.renderer().render(player, name, result.message(), viewer));
            }
        }
        if (result.renderer() instanceof ChatRenderer.ViewerUnaware unaware
                && players.containsAll(server.players().online())) {
            Native.broadcast(Text.toJson(unaware.render(player, name, result.message())));
            return;
        }
        for (MagnetitePlayer target : players) {
            target.sendMessage(result.renderer().render(player, name, result.message(), target));
        }
    }
}
