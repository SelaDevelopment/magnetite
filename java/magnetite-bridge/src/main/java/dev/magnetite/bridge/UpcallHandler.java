package dev.magnetite.bridge;

import java.lang.foreign.MemorySegment;
import java.net.InetAddress;
import java.util.List;
import java.util.UUID;
import org.jspecify.annotations.Nullable;

/** Receives every upcall after the raw arguments are decoded. Runs on the Server thread, except pre login. */
public interface UpcallHandler {

    /** Runs sync tasks of one tick. */
    void runTasks(long tick);

    /** A player spawned. */
    void playerJoin(int id);

    /** A player left. */
    void playerQuit(int id);

    /** A batch of moves. */
    void playerMoves(int count, MemorySegment ids, MemorySegment moves, MemorySegment cancelled);

    /** A chat line. */
    int playerChat(int id, String message);

    /** A command line. */
    int playerCommand(int id, String command);

    /** Disables plugins before the JVM goes away. */
    void shutdown();

    /** Lists the plugin command labels and aliases a player may see. */
    String commandList(int id);

    /** Answers a completion request. */
    List<String> tabComplete(int id, String buffer);

    /** Runs a console line. */
    int consoleCommand(String line);

    /** Fires the async pre login event. Runs on a Rust login thread, not the Server thread. */
    @Nullable String preLogin(UUID uuid, String name, InetAddress address);

    /** Fires the login event before the player spawns. */
    @Nullable String login(int id);

    /** An incoming custom payload. */
    void pluginMessage(int id, String channel, byte[] data);

    /** A game event from Rust. The payload layout depends on the kind, see the ABI document. */
    byte[] event(int kind, byte[] payload);
}
