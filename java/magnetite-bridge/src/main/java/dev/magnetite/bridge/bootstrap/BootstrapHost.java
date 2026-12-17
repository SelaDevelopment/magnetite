package dev.magnetite.bridge.bootstrap;

import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import io.papermc.paper.registry.RegistryKey;
import java.util.ArrayList;
import java.util.Collection;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/** The host calls bootstrappers need. */
final class BootstrapHost {

    private static final int BOOTSTRAP = 28;

    private static final int ENTRIES = 0;
    private static final int DEFINE = 1;
    private static final int LOAD = 2;
    private static final int TAG_LINES = 3;
    private static final int SET_TAGS = 4;
    private static final int CLEAR_PACKS = 5;
    private static final int ADD_PACK = 6;
    private static final int REMOVE_PACK = 7;
    private static final int USE_PACKS = 8;

    private static final int TAG = 1;
    private static final int REQUIRED = 2;

    /** One line of a tag file. */
    record Line(String id, boolean tag, boolean required) {
    }

    /** The members of one tag. */
    record Members(RegistryKey<?> registry, String tag, Collection<String> ids) {
    }

    /** A data pack of a plugin with its files under data. */
    record PackFiles(String id, String title, boolean required, boolean first, byte[] meta,
            Map<String, byte[]> files) {
    }

    private BootstrapHost() {
    }

    private static Wire.Writer ask(int op) {
        return new Wire.Writer().i32(BOOTSTRAP).i32(op);
    }

    private static Wire.Reader call(Wire.Writer out) {
        HostCall.Result r = HostCall.call(HostCall.SERVER, 0, out.toBytes());
        if (!r.ok()) {
            throw new IllegalStateException("The server refused the call of a bootstrapper");
        }
        return r.reader();
    }

    /** Reads the data of every entry of a registry in the order of the ids. */
    static Map<String, JsonObject> entries(RegistryKey<?> registry) {
        Wire.Reader in = call(ask(ENTRIES).text(registry.key().asString()));
        int count = in.i32();
        Map<String, JsonObject> out = new LinkedHashMap<>();
        for (int i = 0; i < count; i++) {
            String key = in.text();
            out.put(key, JsonParser.parseString(in.text()).getAsJsonObject());
        }
        return out;
    }

    private static void define(Wire.Writer out, String key) {
        String problem = call(out).text();
        if (!problem.isEmpty()) {
            throw new IllegalStateException("Cannot register " + key + ": " + problem);
        }
    }

    /** Adds an entry to a registry or replaces it. */
    static void define(RegistryKey<?> registry, String key, JsonObject data) {
        define(ask(DEFINE).text(registry.key().asString()).text(key).i32(0).text(data.toString()), key);
    }

    /** Adds an entry given as network data. */
    static void define(RegistryKey<?> registry, String key, byte[] data) {
        define(ask(DEFINE).text(registry.key().asString()).text(key).i32(1).bytes(data), key);
    }

    /** Loads the data packs now when that did not happen yet. */
    static void load() {
        call(ask(LOAD));
    }

    /** Reads the tags of a registry as the data packs write them. */
    static Map<String, List<Line>> tags(RegistryKey<?> registry) {
        Wire.Reader in = call(ask(TAG_LINES).text(registry.key().asString()));
        int count = in.i32();
        Map<String, List<Line>> out = new LinkedHashMap<>();
        for (int i = 0; i < count; i++) {
            String tag = in.text();
            int lines = in.i32();
            List<Line> read = new ArrayList<>(lines);
            for (int l = 0; l < lines; l++) {
                String id = in.text();
                int flags = in.i32();
                read.add(new Line(id, (flags & TAG) != 0, (flags & REQUIRED) != 0));
            }
            out.put(tag, read);
        }
        return out;
    }

    /** Replaces every tag plugins filled. */
    static void setTags(List<Members> tags) {
        Wire.Writer out = ask(SET_TAGS).i32(tags.size());
        for (Members tag : tags) {
            out.text(tag.registry().key().asString()).text(tag.tag()).i32(tag.ids().size());
            tag.ids().forEach(out::text);
        }
        call(out);
    }

    /** Forgets the data packs of plugins. */
    static void clearPacks() {
        call(ask(CLEAR_PACKS));
    }

    /** Adds a data pack and returns its compatibility. */
    static int addPack(PackFiles pack) {
        Wire.Writer out = ask(ADD_PACK).text(pack.id()).text(pack.title()).i32(pack.required() ? 1 : 0)
                .i32(pack.first() ? 1 : 0).bytes(pack.meta()).i32(pack.files().size());
        pack.files().forEach((path, data) -> out.text(path).bytes(data));
        return call(out).i32();
    }

    /** Takes a data pack out. */
    static void removePack(String id) {
        call(ask(REMOVE_PACK).text(id));
    }

    /** Lays the data packs of plugins over the data of the game. */
    static void usePacks() {
        call(ask(USE_PACKS));
    }
}
