package dev.magnetite.extractor;

import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import com.google.gson.JsonPrimitive;
import com.mojang.datafixers.DSL.TypeReference;
import com.mojang.serialization.Dynamic;
import com.mojang.serialization.JsonOps;
import java.io.IOException;
import java.lang.classfile.ClassFile;
import java.lang.classfile.constantpool.PoolEntry;
import java.lang.classfile.constantpool.StringEntry;
import java.nio.file.Path;
import java.util.Map;
import java.util.NavigableMap;
import java.util.Set;
import java.util.TreeMap;
import java.util.TreeSet;
import java.util.regex.Pattern;
import java.util.zip.ZipEntry;
import java.util.zip.ZipFile;
import net.minecraft.SharedConstants;
import net.minecraft.util.datafix.DataFixers;
import net.minecraft.util.datafix.fixes.References;

/** Dumps the names items and blocks had in older versions. */
final class RenamesExtractor {

    // The first version where every block has its own name.
    private static final int FLATTENED = 1451;
    private static final String FIXES = "net/minecraft/util/datafix/";
    private static final Pattern NAME = Pattern.compile("(minecraft:)?[a-z][a-z0-9_]*");

    private final TypeReference type;
    private final int current = SharedConstants.getCurrentVersion().dataVersion().version();

    private RenamesExtractor(TypeReference type) {
        this.type = type;
    }

    /** Returns the renames of items and blocks. */
    static JsonObject renames() throws Exception {
        Set<String> names = names();
        JsonObject out = new JsonObject();
        out.add("minecraft:item", new RenamesExtractor(References.ITEM_NAME).all(names));
        out.add("minecraft:block", new RenamesExtractor(References.BLOCK_NAME).all(names));
        return out;
    }

    // Every name that the fixers mention.
    private static Set<String> names() throws Exception {
        Path jar = Path.of(DataFixers.class.getProtectionDomain().getCodeSource().getLocation().toURI());
        Set<String> names = new TreeSet<>();
        try (ZipFile zip = new ZipFile(jar.toFile())) {
            for (ZipEntry entry : (Iterable<ZipEntry>) zip.stream().map(ZipEntry.class::cast)::iterator) {
                if (entry.getName().startsWith(FIXES) && entry.getName().endsWith(".class")) {
                    collect(zip, entry, names);
                }
            }
        }
        return names;
    }

    private static void collect(ZipFile zip, ZipEntry entry, Set<String> names) throws IOException {
        byte[] bytes = zip.getInputStream(entry).readAllBytes();
        for (PoolEntry constant : ClassFile.of().parse(bytes).constantPool()) {
            if (constant instanceof StringEntry text && NAME.matcher(text.stringValue()).matches()) {
                String name = text.stringValue();
                names.add(name.startsWith("minecraft:") ? name : "minecraft:" + name);
            }
        }
    }

    private JsonObject all(Set<String> names) {
        JsonObject out = new JsonObject();
        for (String name : names) {
            // The first version each name starts to mean something else.
            NavigableMap<Integer, String> changes = new TreeMap<>();
            split(name, FLATTENED, today(name, FLATTENED), current, name, changes);
            JsonArray steps = new JsonArray();
            for (Map.Entry<Integer, String> change : changes.entrySet()) {
                JsonArray step = new JsonArray();
                step.add(change.getKey());
                step.add(change.getValue());
                steps.add(step);
            }
            if (!steps.isEmpty()) {
                out.add(name, steps);
            }
        }
        return out;
    }

    // The current name of a name that was saved in a version.
    private String today(String name, int version) {
        return DataFixers.getDataFixer()
                .update(type, new Dynamic<>(JsonOps.INSTANCE, new JsonPrimitive(name)), version, current)
                .asString(name);
    }

    private void split(String name, int low, String atLow, int high, String atHigh, Map<Integer, String> changes) {
        if (atLow.equals(atHigh)) {
            return;
        }
        if (high - low == 1) {
            changes.put(high, atLow);
            return;
        }
        int middle = (low + high) / 2;
        String atMiddle = today(name, middle);
        split(name, low, atLow, middle, atMiddle, changes);
        split(name, middle, atMiddle, high, atHigh, changes);
    }
}
