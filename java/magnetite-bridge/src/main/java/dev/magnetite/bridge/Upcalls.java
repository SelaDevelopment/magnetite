package dev.magnetite.bridge;

import static java.lang.foreign.ValueLayout.JAVA_BYTE;
import static java.lang.foreign.ValueLayout.JAVA_LONG;

import dev.magnetite.bridge.net.PlayerChannels;
import dev.magnetite.bridge.server.GameEvent;
import java.lang.foreign.MemorySegment;
import java.net.InetAddress;
import java.net.UnknownHostException;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.Set;
import java.util.UUID;
import java.util.concurrent.ConcurrentHashMap;
import java.util.logging.Level;
import java.util.logging.Logger;
import org.jspecify.annotations.Nullable;

/** Targets of the upcall stubs. */
final class Upcalls {

    private static final Logger LOGGER = Logger.getLogger("Magnetite");

    // Answers too large for the caller buffer, kept for the retry under the buffer rule.
    private static final Map<String, Answer> PENDING = new ConcurrentHashMap<>();

    private static volatile @Nullable UpcallHandler handler;
    private static volatile boolean warnedThread;

    private Upcalls() {
    }

    /** An answer waiting for a retry. */
    private record Answer(String input, byte[] bytes) {
    }

    static void install(UpcallHandler target) {
        handler = target;
    }

    static void runTasks(long tick) {
        try {
            handler("up_run_tasks").runTasks(tick);
        } catch (Throwable t) {
            report("up_run_tasks", t);
        }
    }

    static void playerJoin(int id) {
        try {
            handler("up_player_join").playerJoin(id);
        } catch (Throwable t) {
            report("up_player_join", t);
        }
    }

    static void playerQuit(int id) {
        try {
            PENDING.keySet().removeIf(k -> k.endsWith("#" + id));
            handler("up_player_quit").playerQuit(id);
        } catch (Throwable t) {
            report("up_player_quit", t);
        }
    }

    @SuppressWarnings("restricted")
    static void playerMoves(int count, MemorySegment ids, MemorySegment moves, MemorySegment cancelled) {
        try {
            if (count <= 0) {
                return;
            }
            handler("up_player_moves").playerMoves(count,
                    ids.reinterpret(4L * count),
                    moves.reinterpret(8L * NativeTable.MOVE_STRIDE * count),
                    cancelled.reinterpret(count));
        } catch (Throwable t) {
            report("up_player_moves", t);
        }
    }

    static int playerChat(int id, MemorySegment text, int length) {
        try {
            return handler("up_player_chat").playerChat(id, utf8(text, length));
        } catch (Throwable t) {
            report("up_player_chat", t);
            return 0;
        }
    }

    static int playerCommand(int id, MemorySegment text, int length) {
        try {
            return handler("up_player_command").playerCommand(id, utf8(text, length));
        } catch (Throwable t) {
            report("up_player_command", t);
            return 0;
        }
    }

    static void shutdown() {
        try {
            handler("up_shutdown").shutdown();
        } catch (Throwable t) {
            report("up_shutdown", t);
        }
    }

    static void noop() {
        // Benchmark upcall, does nothing.
    }

    static int commands(int id, MemorySegment out, int capacity) {
        try {
            String key = "commands#" + id;
            byte[] bytes = cached(key, "");
            if (bytes == null) {
                String labels = handler("up_commands").commandList(id);
                bytes = labels.getBytes(StandardCharsets.UTF_8);
            }
            return answer(key, "", bytes, out, capacity);
        } catch (Throwable t) {
            report("up_commands", t);
            return 0;
        }
    }

    static int tabComplete(int id, MemorySegment text, int length, MemorySegment out, int capacity) {
        try {
            String buffer = utf8(text, length);
            String key = "tab#" + id;
            byte[] bytes = cached(key, buffer);
            if (bytes == null) {
                List<String> completions = handler("up_tab_complete").tabComplete(id, buffer);
                bytes = String.join("\n", completions).getBytes(StandardCharsets.UTF_8);
            }
            return answer(key, buffer, bytes, out, capacity);
        } catch (Throwable t) {
            report("up_tab_complete", t);
            return 0;
        }
    }

    static int consoleCommand(MemorySegment text, int length) {
        try {
            return handler("up_console_command").consoleCommand(utf8(text, length));
        } catch (Throwable t) {
            report("up_console_command", t);
            return 0;
        }
    }

    // Runs on a Rust login thread, never on the Server thread.
    @SuppressWarnings("restricted")
    static int playerPreLogin(MemorySegment uuid, MemorySegment name, int nameLength, MemorySegment address,
            int addressLength, MemorySegment out, int capacity) {
        try {
            MemorySegment bits = uuid.reinterpret(16);
            UUID id = new UUID(bits.getAtIndex(JAVA_LONG, 0), bits.getAtIndex(JAVA_LONG, 1));
            String player = utf8(name, nameLength);
            String key = "prelogin#" + id;
            byte[] reason = cached(key, player);
            if (reason == null) {
                UpcallHandler h = handler;
                if (h == null) {
                    return 0;
                }
                String json = h.preLogin(id, player, inet(address, addressLength));
                if (json == null) {
                    return 0;
                }
                reason = json.getBytes(StandardCharsets.UTF_8);
            }
            return answer(key, player, reason, out, capacity) + 1;
        } catch (Throwable t) {
            report("up_player_pre_login", t);
            return 0;
        }
    }

    static int playerLogin(int id, MemorySegment out, int capacity) {
        try {
            String key = "login#" + id;
            byte[] reason = cached(key, "");
            if (reason == null) {
                String json = handler("up_player_login").login(id);
                if (json == null) {
                    return 0;
                }
                reason = json.getBytes(StandardCharsets.UTF_8);
            }
            return answer(key, "", reason, out, capacity) + 1;
        } catch (Throwable t) {
            report("up_player_login", t);
            return 0;
        }
    }

    @SuppressWarnings("restricted")
    static void pluginMessage(int id, MemorySegment channel, int channelLength, MemorySegment data, int length) {
        try {
            byte[] payload = length <= 0 ? new byte[0] : data.reinterpret(length).toArray(JAVA_BYTE);
            handler("up_plugin_message").pluginMessage(id, utf8(channel, channelLength), payload);
        } catch (Throwable t) {
            report("up_plugin_message", t);
        }
    }

    // A result longer than the buffer, kept for the retry that follows at once on the same thread.
    private record KeptEvent(int kind, byte[] payload, byte[] result) {
    }

    private static final ThreadLocal<@Nullable KeptEvent> KEPT_EVENT = new ThreadLocal<>();

    // Events of clients that have not joined, which network workers fire.
    private static final Set<Integer> NETWORK_EVENTS = Set.of(GameEvent.SERVER_PING.id(), GameEvent.CONFIGURE.id(),
            GameEvent.CONFIGURE_ANSWER.id());

    // A long result is kept for the retry of Rust, so listeners never run twice.
    @SuppressWarnings("restricted")
    static int event(int kind, MemorySegment in, int length, MemorySegment out, int capacity) {
        try {
            byte[] payload = length <= 0 ? new byte[0] : in.reinterpret(length).toArray(JAVA_BYTE);
            KeptEvent kept = KEPT_EVENT.get();
            KEPT_EVENT.remove();
            byte[] bytes = kept != null && kept.kind() == kind && Arrays.equals(kept.payload(), payload)
                    ? kept.result() : handler("up_event", NETWORK_EVENTS.contains(kind)).event(kind, payload);
            int n = Math.min(bytes.length, Math.max(capacity, 0));
            if (n > 0) {
                MemorySegment.copy(bytes, 0, out.reinterpret(capacity), JAVA_BYTE, 0, n);
            }
            if (bytes.length > capacity) {
                KEPT_EVENT.set(new KeptEvent(kind, payload, bytes));
            }
            return bytes.length;
        } catch (Throwable t) {
            report("up_event", t);
            return 0;
        }
    }

    // Runs on a Rust network thread. Listeners run later on the channel event loop.
    @SuppressWarnings("restricted")
    static int channelOpen(long connection, MemorySegment remote, int remoteLength, MemorySegment local,
            int localLength) {
        try {
            byte[] from = remoteLength <= 0 ? new byte[0] : remote.reinterpret(remoteLength).toArray(JAVA_BYTE);
            byte[] to = localLength <= 0 ? new byte[0] : local.reinterpret(localLength).toArray(JAVA_BYTE);
            return PlayerChannels.open(connection, PlayerChannels.address(from), PlayerChannels.address(to)) ? 1 : 0;
        } catch (Throwable t) {
            report("up_channel_open", t);
            return 0;
        }
    }

    // Runs on a Rust network thread and only queues the frames.
    @SuppressWarnings("restricted")
    static void channelFrames(long connection, int direction, MemorySegment data, int length) {
        try {
            if (length > 0) {
                PlayerChannels.frames(connection, direction, data.reinterpret(length));
            }
        } catch (Throwable t) {
            report("up_channel_frames", t);
        }
    }

    static void channelEvent(long connection, int kind, long value) {
        try {
            PlayerChannels.event(connection, kind, value);
        } catch (Throwable t) {
            report("up_channel_event", t);
        }
    }

    private static UpcallHandler handler(String name) {
        return handler(name, false);
    }

    private static UpcallHandler handler(String name, boolean anyThread) {
        if (!anyThread && !warnedThread && !ServerThread.isCurrent()) {
            warnedThread = true;
            LOGGER.severe(name + " ran on " + Thread.currentThread().getName() + " instead of the Server thread");
        }
        UpcallHandler h = handler;
        if (h == null) {
            throw new IllegalStateException(name + " called before the bridge finished init");
        }
        return h;
    }

    private static byte @Nullable [] cached(String key, String input) {
        Answer answer = PENDING.remove(key);
        return answer != null && Objects.equals(answer.input(), input) ? answer.bytes() : null;
    }

    // Writes what fits and returns the full length, keeping the rest for the retry.
    @SuppressWarnings("restricted")
    private static int answer(String key, String input, byte[] bytes, MemorySegment out, int capacity) {
        int n = Math.min(bytes.length, Math.max(capacity, 0));
        if (n > 0) {
            MemorySegment.copy(bytes, 0, out.reinterpret(capacity), JAVA_BYTE, 0, n);
        }
        if (bytes.length > capacity) {
            PENDING.put(key, new Answer(input, bytes));
        }
        return bytes.length;
    }

    @SuppressWarnings("restricted")
    private static InetAddress inet(MemorySegment address, int length) {
        if (length != 4 && length != 16) {
            return InetAddress.getLoopbackAddress();
        }
        try {
            return InetAddress.getByAddress(address.reinterpret(length).toArray(JAVA_BYTE));
        } catch (UnknownHostException e) {
            return InetAddress.getLoopbackAddress();
        }
    }

    @SuppressWarnings("restricted")
    private static String utf8(MemorySegment text, int length) {
        if (length <= 0) {
            return "";
        }
        return new String(text.reinterpret(length).toArray(JAVA_BYTE), StandardCharsets.UTF_8);
    }

    private static void report(String name, Throwable t) {
        try {
            LOGGER.log(Level.SEVERE, "Unhandled exception in " + name, t);
        } catch (Throwable nested) {
            t.printStackTrace();
        }
    }
}
