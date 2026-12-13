package dev.magnetite.bridge.world;

import dev.magnetite.bridge.Abi;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.ServerThread;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.server.MagnetiteServer;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ExecutionException;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.TimeoutException;
import org.bukkit.Bukkit;
import org.jspecify.annotations.Nullable;

/** The host calls of op 138, the structure templates behind the structure manager. */
public final class StructureTemplates {

    private static final int LOAD = 0;
    private static final int CACHED = 1;
    private static final int REGISTER = 2;
    private static final int UNREGISTER = 3;
    private static final int FILE = 4;
    private static final int SAVE = 5;
    private static final int INFO = 6;
    private static final int FILL = 7;
    private static final int PLACE = 8;
    private static final int PROCESS = 9;

    private StructureTemplates() {
    }

    /** One block of a palette. */
    record BlockInfo(int x, int y, int z, int state, byte @Nullable [] nbt) {
    }

    /** One entity of a template. */
    record EntityInfo(double[] pos, int[] blockPos, byte[] nbt) {
    }

    /** A template as vanilla keeps it. */
    record Info(byte[] nbt, int[] size, List<List<BlockInfo>> palettes, List<EntityInfo> entities) {

        static Info read(Wire.Reader in) {
            byte[] nbt = in.bytes();
            int[] size = {in.i32(), in.i32(), in.i32()};
            int n = in.i32();
            List<List<BlockInfo>> palettes = new ArrayList<>(n);
            for (int p = 0; p < n; p++) {
                int count = in.i32();
                List<BlockInfo> blocks = new ArrayList<>(count);
                for (int i = 0; i < count; i++) {
                    int x = in.i32();
                    int y = in.i32();
                    int z = in.i32();
                    int state = in.i32();
                    byte[] data = in.bytes();
                    blocks.add(new BlockInfo(x, y, z, state, data.length == 0 ? null : data));
                }
                palettes.add(List.copyOf(blocks));
            }
            int e = in.i32();
            List<EntityInfo> entities = new ArrayList<>(e);
            for (int i = 0; i < e; i++) {
                double[] pos = {dbl(in), dbl(in), dbl(in)};
                int[] block = {in.i32(), in.i32(), in.i32()};
                entities.add(new EntityInfo(pos, block, in.bytes()));
            }
            return new Info(nbt, size, List.copyOf(palettes), List.copyOf(entities));
        }
    }

    /** The blocks and entities a placement makes, after palette, integrity, rotation and mirror. */
    record Processed(List<BlockInfo> blocks, List<byte[]> entities) {
    }

    /** How a plugin wants a template placed, the random parts already drawn. */
    record Request(int x, int y, int z, byte[] nbt, int palette, byte[] keep, int rotation, int mirror,
            boolean entities, long seed) {

        Wire.Writer write(Wire.Writer w) {
            return w.i32(x).i32(y).i32(z).bytes(nbt).i32(palette).bytes(keep).i32(rotation).i32(mirror)
                    .i32(entities ? 1 : 0).i64(seed);
        }
    }

    private static double dbl(Wire.Reader in) {
        return Double.longBitsToDouble(in.i64());
    }

    /** Makes a host call that needs the main window. */
    public static HostCall.Result onServerThread(int op, int world, byte[] input) {
        HostCall.Result r = HostCall.call(op, world, input);
        if (r.code() != Abi.NOT_NOW || ServerThread.isCurrent()) {
            return r;
        }
        try {
            CompletableFuture<HostCall.Result> hop = ((MagnetiteServer) Bukkit.getServer())
                    .onServerThread(() -> HostCall.call(op, world, input));
            return hop.get(1, TimeUnit.SECONDS);
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
        } catch (ExecutionException | TimeoutException | RuntimeException e) {
            // Keeps the first answer below.
        }
        return r;
    }

    /** Loads a template through the cache, then the generated folder, then the data packs. */
    static @Nullable Info load(String name, boolean register, boolean onlyCached) {
        HostCall.Result r = HostCall.call(HostCall.TEMPLATE, 0, new Wire.Writer().i32(LOAD).text(name)
                .i32(register ? 1 : 0).i32(onlyCached ? 1 : 0).toBytes());
        if (!r.ok()) {
            return null;
        }
        Wire.Reader in = r.reader();
        return in.i32() == 0 ? null : info(in.bytes());
    }

    /** Lists the templates of the cache. */
    static List<String> cached() {
        HostCall.Result r = HostCall.call(HostCall.TEMPLATE, 0, new Wire.Writer().i32(CACHED).toBytes());
        List<String> out = new ArrayList<>();
        if (r.ok()) {
            Wire.Reader in = r.reader();
            int n = in.i32();
            for (int i = 0; i < n; i++) {
                out.add(in.text());
            }
        }
        return out;
    }

    /** Puts a template into the cache. */
    static void register(String name, byte[] nbt) {
        check(HostCall.call(HostCall.TEMPLATE, 0, new Wire.Writer().i32(REGISTER).text(name).bytes(nbt).toBytes()),
                "register " + name);
    }

    /** Drops a template from the cache. */
    static void unregister(String name) {
        HostCall.call(HostCall.TEMPLATE, 0, new Wire.Writer().i32(UNREGISTER).text(name).toBytes());
    }

    /** Returns the file of a template in the generated folder of the main world. */
    static String file(String name) {
        HostCall.Result r = onServerThread(HostCall.TEMPLATE, 0, new Wire.Writer().i32(FILE).text(name).toBytes());
        check(r, "find the file of " + name);
        return r.reader().text();
    }

    /** Writes a cached template into the generated folder. */
    static boolean save(String name) {
        HostCall.Result r = onServerThread(HostCall.TEMPLATE, 0, new Wire.Writer().i32(SAVE).text(name).toBytes());
        return r.ok() && r.reader().i32() != 0;
    }

    /** Reads a template compound the way vanilla loads it. */
    static Info info(byte[] nbt) {
        HostCall.Result r = HostCall.call(HostCall.TEMPLATE, 0, new Wire.Writer().i32(INFO).bytes(nbt).toBytes());
        check(r, "read a structure");
        return Info.read(r.reader());
    }

    /** Copies a box of a world into a template, like fillFromWorld. */
    static Info fill(MagnetiteWorld world, int[] origin, int[] size, boolean entities, String author) {
        HostCall.Result r = onServerThread(HostCall.TEMPLATE, world.rustId(), new Wire.Writer().i32(FILL)
                .i32(origin[0]).i32(origin[1]).i32(origin[2]).i32(size[0]).i32(size[1]).i32(size[2])
                .i32(entities ? 1 : 0).text(author).toBytes());
        check(r, "fill a structure");
        return Info.read(r.reader());
    }

    /** Places a template into a world with vanilla setBlock effects. */
    static boolean place(MagnetiteWorld world, Request request) {
        HostCall.Result r = onServerThread(HostCall.TEMPLATE, world.rustId(),
                request.write(new Wire.Writer().i32(PLACE)).toBytes());
        check(r, "place a structure");
        return r.reader().i32() != 0;
    }

    /** Works out what a placement would make, without changing a world. */
    static Processed process(Request request) {
        HostCall.Result r = HostCall.call(HostCall.TEMPLATE, 0, request.write(new Wire.Writer().i32(PROCESS)).toBytes());
        check(r, "process a structure");
        Wire.Reader in = r.reader();
        int n = in.i32();
        List<BlockInfo> blocks = new ArrayList<>(n);
        for (int i = 0; i < n; i++) {
            int x = in.i32();
            int y = in.i32();
            int z = in.i32();
            int state = in.i32();
            byte[] data = in.bytes();
            blocks.add(new BlockInfo(x, y, z, state, data.length == 0 ? null : data));
        }
        int e = in.i32();
        List<byte[]> entities = new ArrayList<>(e);
        for (int i = 0; i < e; i++) {
            entities.add(in.bytes());
        }
        return new Processed(blocks, entities);
    }

    private static void check(HostCall.Result r, String what) {
        if (r.code() == Abi.NOT_NOW) {
            throw new IllegalStateException("Cannot " + what + " outside the server thread");
        }
        if (!r.ok()) {
            throw new IllegalArgumentException("Could not " + what + ", code " + r.code());
        }
    }
}
