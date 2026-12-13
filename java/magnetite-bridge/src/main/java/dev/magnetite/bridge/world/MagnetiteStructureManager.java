package dev.magnetite.bridge.world;

import com.google.common.base.Preconditions;
import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.nbt.NbtFiles;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.file.Files;
import java.util.ArrayList;
import java.util.Collections;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import org.bukkit.NamespacedKey;
import org.bukkit.structure.Structure;
import org.bukkit.structure.StructureManager;
import org.jspecify.annotations.Nullable;

/** The structure manager like CraftStructureManager, handing out the same handle while cached. */
public final class MagnetiteStructureManager implements StructureManager {

    /** The one manager of the server. */
    public static final MagnetiteStructureManager INSTANCE = new MagnetiteStructureManager();

    // Structures handed out per key, so changes to one reach the cache and later lookups.
    private final Map<String, MagnetiteStructure> live = new HashMap<>();

    private MagnetiteStructureManager() {
    }

    // Like createAndValidateMinecraftStructureKey.
    private static String key(NamespacedKey key) {
        Preconditions.checkArgument(key != null, "NamespacedKey structureKey cannot be null");
        Preconditions.checkArgument(!key.getKey().contains("//"), "Resource key for Structures can not contain \"//\"");
        return key.toString();
    }

    private static MagnetiteStructure own(Structure structure) {
        Preconditions.checkArgument(structure != null, "Structure cannot be null");
        if (!(structure instanceof MagnetiteStructure s)) {
            throw new IllegalArgumentException("Structure must be made by the structure manager");
        }
        return s;
    }

    // The structure for a cached template, the one handed out before while the cache holds it.
    private synchronized @Nullable MagnetiteStructure cachedOrNull(String name) {
        MagnetiteStructure known = live.get(name);
        if (known != null) {
            if (StructureTemplates.cached().contains(name)) {
                return known;
            }
            known.bind(null);
            live.remove(name);
            return null;
        }
        StructureTemplates.Info info = StructureTemplates.load(name, true, true);
        if (info == null) {
            return null;
        }
        MagnetiteStructure fresh = new MagnetiteStructure(info);
        fresh.bind(name);
        live.put(name, fresh);
        return fresh;
    }

    @Override
    public Map<NamespacedKey, Structure> getStructures() {
        Map<NamespacedKey, Structure> out = new LinkedHashMap<>();
        for (String name : StructureTemplates.cached()) {
            NamespacedKey key = NamespacedKey.fromString(name);
            MagnetiteStructure s = key == null ? null : cachedOrNull(name);
            if (s != null) {
                out.put(key, s);
            }
        }
        return Collections.unmodifiableMap(out);
    }

    @Override
    public @Nullable Structure getStructure(NamespacedKey structureKey) {
        Preconditions.checkArgument(structureKey != null, "NamespacedKey structureKey cannot be null");
        return cachedOrNull(structureKey.toString());
    }

    @Override
    public synchronized @Nullable Structure registerStructure(NamespacedKey structureKey, Structure structure) {
        MagnetiteStructure s = own(structure);
        String name = key(structureKey);
        Structure previous = cachedOrNull(name);
        StructureTemplates.register(name, s.encoded());
        if (previous instanceof MagnetiteStructure p && p != s) {
            p.bind(null);
        }
        s.bind(name);
        live.put(name, s);
        return previous;
    }

    @Override
    public synchronized @Nullable Structure unregisterStructure(NamespacedKey structureKey) {
        String name = key(structureKey);
        MagnetiteStructure previous = cachedOrNull(name);
        StructureTemplates.unregister(name);
        if (previous != null) {
            previous.bind(null);
        }
        live.remove(name);
        return previous;
    }

    @Override
    public synchronized @Nullable Structure loadStructure(NamespacedKey structureKey, boolean register) {
        String name = key(structureKey);
        MagnetiteStructure cached = cachedOrNull(name);
        if (cached != null) {
            return cached;
        }
        StructureTemplates.Info info = StructureTemplates.load(name, register, false);
        if (info == null) {
            return null;
        }
        MagnetiteStructure s = new MagnetiteStructure(info);
        if (register) {
            s.bind(name);
            live.put(name, s);
        }
        return s;
    }

    @Override
    public @Nullable Structure loadStructure(NamespacedKey structureKey) {
        return loadStructure(structureKey, true);
    }

    @Override
    public void saveStructure(NamespacedKey structureKey) {
        StructureTemplates.save(key(structureKey));
    }

    @Override
    public void saveStructure(NamespacedKey structureKey, Structure structure) throws IOException {
        Preconditions.checkArgument(structureKey != null, "NamespacedKey structureKey cannot be null");
        Preconditions.checkArgument(structure != null, "Structure cannot be null");
        File file = getStructureFile(structureKey);
        File parent = file.getParentFile();
        if (parent != null) {
            Files.createDirectories(parent.toPath());
        }
        saveStructure(file, structure);
    }

    @Override
    public void deleteStructure(NamespacedKey structureKey) throws IOException {
        deleteStructure(structureKey, true);
    }

    @Override
    public void deleteStructure(NamespacedKey structureKey, boolean unregister) throws IOException {
        Preconditions.checkArgument(structureKey != null, "NamespacedKey structureKey cannot be null");
        String name = structureKey.toString();
        if (unregister) {
            synchronized (this) {
                StructureTemplates.unregister(name);
                MagnetiteStructure previous = live.remove(name);
                if (previous != null) {
                    previous.bind(null);
                }
            }
        }
        Files.deleteIfExists(new File(StructureTemplates.file(name)).toPath());
    }

    @Override
    public File getStructureFile(NamespacedKey structureKey) {
        return new File(StructureTemplates.file(key(structureKey)));
    }

    @Override
    public Structure loadStructure(File file) throws IOException {
        Preconditions.checkArgument(file != null, "File cannot be null");
        return loadStructure(new FileInputStream(file));
    }

    @Override
    public Structure loadStructure(InputStream inputStream) throws IOException {
        Preconditions.checkArgument(inputStream != null, "inputStream cannot be null");
        byte[] nbt = NbtFiles.readCompressed(inputStream);
        return new MagnetiteStructure(StructureTemplates.info(nbt));
    }

    @Override
    public void saveStructure(File file, Structure structure) throws IOException {
        Preconditions.checkArgument(file != null, "file cannot be null");
        Preconditions.checkArgument(structure != null, "structure cannot be null");
        saveStructure(new FileOutputStream(file), structure);
    }

    @Override
    public void saveStructure(OutputStream outputStream, Structure structure) throws IOException {
        Preconditions.checkArgument(outputStream != null, "outputStream cannot be null");
        Preconditions.checkArgument(structure != null, "structure cannot be null");
        NbtFiles.writeCompressed(own(structure).encoded(), outputStream);
    }

    @Override
    public Structure createStructure() {
        Map<String, Object> empty = Nbt.compound();
        empty.put("size", new ArrayList<>(List.of(0, 0, 0)));
        return new MagnetiteStructure(StructureTemplates.info(Nbt.encode(empty)));
    }

    @Override
    public Structure copy(Structure structure) {
        return new MagnetiteStructure(StructureTemplates.info(own(structure).encoded()));
    }
}
