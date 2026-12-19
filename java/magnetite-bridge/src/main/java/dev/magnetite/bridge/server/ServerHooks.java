package dev.magnetite.bridge.server;

import com.destroystokyo.paper.event.brigadier.AsyncPlayerSendSuggestionsEvent;
import com.destroystokyo.paper.event.server.GS4QueryEvent;
import com.destroystokyo.paper.event.server.GS4QueryEvent.QueryResponse;
import com.destroystokyo.paper.event.server.WhitelistToggleEvent;
import com.mojang.brigadier.context.StringRange;
import com.mojang.brigadier.suggestion.Suggestion;
import com.mojang.brigadier.suggestion.Suggestions;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.command.ComponentMessages;
import dev.magnetite.bridge.command.SourceStack;
import dev.magnetite.bridge.entity.MagnetitePlayerProfile;
import io.papermc.paper.event.packet.ClientTickEndEvent;
import io.papermc.paper.event.packet.UncheckedSignChangeEvent;
import io.papermc.paper.event.player.AsyncChatCommandDecorateEvent;
import io.papermc.paper.event.server.WhitelistStateUpdateEvent;
import io.papermc.paper.event.server.WhitelistStateUpdateEvent.WhitelistStatus;
import io.papermc.paper.math.BlockPosition;
import io.papermc.paper.math.Position;
import java.net.InetAddress;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collection;
import java.util.List;
import java.util.Objects;
import java.util.Set;
import java.util.UUID;
import java.util.stream.Collectors;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.TextComponent;
import net.kyori.adventure.text.format.NamedTextColor;
import org.bukkit.block.sign.Side;
import org.bukkit.command.CommandSender;
import org.bukkit.entity.Player;
import org.bukkit.event.command.UnknownCommandEvent;
import org.bukkit.plugin.Plugin;
import org.jspecify.annotations.Nullable;

/** Hook events of the query port, the whitelist and what players type. */
public final class ServerHooks {

    static final int QUERY = 321;
    private static final int SOFTWARE = 27;
    private static final int CHANNELS = 29;
    static final int WHITELIST_TOGGLE = 322;
    static final int WHITELIST_STATE = 323;
    static final int UNKNOWN_COMMAND = 324;
    static final int CLIENT_TICK_END = 325;
    static final int UNCHECKED_SIGN = 326;
    static final int SUGGESTIONS = 327;
    static final int DECORATE = 328;

    // Events that run on network threads.
    static final Set<Integer> NETWORK = Set.of(QUERY);

    private static final int CONSOLE = -1;
    private static final int CHANGED = 2;

    private ServerHooks() {
    }

    static void add() {
        Hooks.on(QUERY, "QUERY", ServerHooks::query, GS4QueryEvent::getHandlerList);
        Hooks.on(WHITELIST_TOGGLE, "WHITELIST_TOGGLE", in -> {
            Hooks.call(in, new WhitelistToggleEvent(in.flag()));
            return Hooks.NONE;
        }, WhitelistToggleEvent::getHandlerList);
        Hooks.on(WHITELIST_STATE, "WHITELIST_STATE", ServerHooks::whitelistState,
                WhitelistStateUpdateEvent::getHandlerList);
        Hooks.on(UNKNOWN_COMMAND, "UNKNOWN_COMMAND", ServerHooks::unknownCommand, UnknownCommandEvent::getHandlerList);
        Hooks.on(CLIENT_TICK_END, "CLIENT_TICK_END", in -> {
            Player player = in.player(in.i32());
            if (player != null) {
                Hooks.call(in, new ClientTickEndEvent(player));
            }
            return Hooks.NONE;
        }, ClientTickEndEvent::getHandlerList);
        Hooks.on(UNCHECKED_SIGN, "UNCHECKED_SIGN", ServerHooks::uncheckedSign,
                UncheckedSignChangeEvent::getHandlerList);
        Hooks.on(SUGGESTIONS, "SUGGESTIONS", ServerHooks::suggestions,
                AsyncPlayerSendSuggestionsEvent::getHandlerList);
        Hooks.on(DECORATE, "DECORATE", ServerHooks::decorate, AsyncChatCommandDecorateEvent::getHandlerList);
    }

    /** The sender of an id. Null when nobody typed the change. */
    static @Nullable CommandSender sender(EventIn in, int id) {
        return id == CONSOLE ? in.server.getConsoleSender() : in.player(id);
    }

    // Kind, address and status. Result the status to send.
    private static byte[] query(EventIn in) {
        GS4QueryEvent.QueryType type = in.flag() ? GS4QueryEvent.QueryType.FULL : GS4QueryEvent.QueryType.BASIC;
        InetAddress from = InetAddress.ofLiteral(in.text());
        QueryResponse.Builder status = QueryResponse.builder().motd(in.text()).gameVersion(in.text()).map(in.text())
                .currentPlayers(in.i32()).maxPlayers(in.i32()).hostname(in.text()).port(in.i32())
                .serverVersion(in.server.getName() + " on " + in.server.getBukkitVersion());
        int n = in.i32();
        List<String> names = new ArrayList<>(n);
        for (int i = 0; i < n; i++) {
            names.add(in.text());
        }
        List<QueryResponse.PluginInformation> plugins = new ArrayList<>();
        for (Plugin plugin : in.server.plugins().getPlugins()) {
            plugins.add(QueryResponse.PluginInformation.of(plugin.getPluginMeta().getName(),
                    plugin.getPluginMeta().getVersion()));
        }
        QueryResponse chosen = Hooks.call(in, new GS4QueryEvent(type, from,
                status.players(names).plugins(plugins).build())).getResponse();
        Collection<String> players = chosen.getPlayers();
        Wire.Writer w = new Wire.Writer().i32(1).text(plain(chosen.getMotd())).text(plain(chosen.getGameVersion()))
                .text(plain(chosen.getMap())).i32(chosen.getCurrentPlayers()).i32(chosen.getMaxPlayers())
                .text(plain(chosen.getHostname())).i32(chosen.getPort()).text(software(chosen)).i32(players.size());
        for (String name : players) {
            w.text(name);
        }
        return w.toBytes();
    }

    /** Tells the query port the server version and its plugins. */
    static void announceSoftware(MagnetiteServer server) {
        String plugins = Arrays.stream(server.plugins().getPlugins())
                .map(p -> p.getPluginMeta().getName() + " " + p.getPluginMeta().getVersion())
                .collect(Collectors.joining("; "));
        String version = server.getName() + " on " + server.getBukkitVersion();
        HostCall.call(HostCall.SERVER, 0, new Wire.Writer().i32(SOFTWARE)
                .text(plugins.isEmpty() ? version : version + ": " + plugins).toBytes());
    }

    /** Tells clients from now on which plugin channels the server hears. */
    static void announceChannels(String names) {
        if (HostCall.available()) {
            HostCall.call(HostCall.SERVER, 0, new Wire.Writer().i32(CHANNELS).text(names).toBytes());
        }
    }

    private static String plain(@Nullable String text) {
        return text == null ? "" : text;
    }

    // The server version and its plugins on one line.
    private static String software(QueryResponse status) {
        String plugins = status.getPlugins().stream().map(p -> p.getName() + " " + p.getVersion())
                .collect(Collectors.joining("; "));
        String version = plain(status.getServerVersion());
        return plugins.isEmpty() ? version : version + ": " + plugins;
    }

    private static byte[] whitelistState(EventIn in) {
        String name = in.text();
        UUID id = new UUID(in.i64(), in.i64());
        WhitelistStateUpdateEvent event = new WhitelistStateUpdateEvent(MagnetitePlayerProfile.of(id, name),
                in.flag() ? WhitelistStatus.ADDED : WhitelistStatus.REMOVED);
        return EventIn.result(Hooks.call(in, event).isCancelled()).toBytes();
    }

    // Sender, line and the two usual messages. Result the message to show.
    private static byte[] unknownCommand(EventIn in) {
        CommandSender sender = sender(in, in.i32());
        String line = in.text();
        TextComponent.Builder message = Component.text().color(NamedTextColor.RED);
        message.append(Text.fromJson(in.text()));
        String place = in.text();
        if (!place.isEmpty()) {
            message.append(Component.newline()).append(Text.fromJson(place));
        }
        Component usual = message.build();
        if (sender == null) {
            return EventIn.result(false).toBytes();
        }
        Component shown = unknownCommand(SourceStack.of(sender), line, usual);
        if (usual.equals(shown)) {
            return EventIn.result(false).toBytes();
        }
        return EventIn.result(false, CHANGED).text(shown == null ? "" : Text.toJson(shown)).toBytes();
    }

    /** Asks listeners which message a line that does not parse gets. */
    public static @Nullable Component unknownCommand(SourceStack source, String line, Component usual) {
        UnknownCommandEvent event = new UnknownCommandEvent(source, line, usual);
        event.callEvent();
        return event.message();
    }

    private static byte[] uncheckedSign(EventIn in) {
        Player player = in.player(in.i32());
        BlockPosition at = Position.block(in.i32(), in.i32(), in.i32());
        Side side = in.flag() ? Side.FRONT : Side.BACK;
        List<Component> lines = new ArrayList<>();
        for (int i = 0; i < 4; i++) {
            lines.add(Component.text(in.text()));
        }
        if (player == null) {
            return EventIn.result(false).toBytes();
        }
        UncheckedSignChangeEvent event = new UncheckedSignChangeEvent(player, at, side, lines);
        return EventIn.result(Hooks.call(in, event).isCancelled()).toBytes();
    }

    // Player, typed line, range and entries. Result the suggestions to send.
    private static byte[] suggestions(EventIn in) {
        Player player = in.player(in.i32());
        String typed = in.text();
        int start = in.i32();
        StringRange range = StringRange.between(start, start + in.i32());
        int n = in.i32();
        List<Suggestion> entries = new ArrayList<>(n);
        for (int i = 0; i < n; i++) {
            String text = in.text();
            String tip = in.text();
            entries.add(new Suggestion(range, text,
                    tip.isEmpty() ? null : new ComponentMessages.ComponentMessage(Text.fromJson(tip))));
        }
        if (player == null) {
            return EventIn.result(false).toBytes();
        }
        Suggestions given = new Suggestions(range, entries);
        AsyncPlayerSendSuggestionsEvent event = new AsyncPlayerSendSuggestionsEvent(player, given, typed);
        Hooks.call(in, event);
        Suggestions chosen = event.getSuggestions();
        if (event.isCancelled() || chosen.equals(given)) {
            return EventIn.result(event.isCancelled()).toBytes();
        }
        Wire.Writer w = EventIn.result(false, CHANGED).i32(chosen.getRange().getStart())
                .i32(chosen.getRange().getLength()).i32(chosen.getList().size());
        for (Suggestion s : chosen.getList()) {
            w.text(s.getText()).text(s.getTooltip() == null ? ""
                    : Text.toJson(ComponentMessages.component(s.getTooltip())));
        }
        return w.toBytes();
    }

    // Sender and the message of a chat command. Result the message to send.
    private static byte[] decorate(EventIn in) {
        Player player = in.player(in.i32());
        Component message = Text.fromJson(in.text());
        AsyncChatCommandDecorateEvent event = new AsyncChatCommandDecorateEvent(player, message);
        in.server.plugins().callEventAnyThread(event);
        if (event.isCancelled() || Objects.equals(event.result(), message)) {
            return EventIn.result(false).toBytes();
        }
        return EventIn.result(false, CHANGED).text(Text.toJson(event.result())).toBytes();
    }
}
