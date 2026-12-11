package dev.magnetite.bridge.generator;

import dev.magnetite.bridge.Native;
import dev.magnetite.bridge.Wire;
import io.papermc.paper.registry.RegistryAccess;
import io.papermc.paper.registry.RegistryKey;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.block.Biome;
import org.jspecify.annotations.Nullable;

/** Maps Bukkit biomes to the network ids Rust stores. Tests use their own mapping. */
interface BiomeMapper {

    /** The mapping of the running server, read from the Rust biome registry on first use. */
    BiomeMapper GAME = new BiomeMapper() {
        private volatile @Nullable Table table;

        private Table table() {
            Table t = table;
            if (t == null) {
                t = Table.read();
                table = t;
            }
            return t;
        }

        @Override
        public int id(Biome biome) {
            Integer id = table().ids.get(biome.getKey());
            return id == null ? -1 : id;
        }

        @Override
        public @Nullable Biome biome(int id) {
            List<NamespacedKey> keys = table().keys;
            if (id < 0 || id >= keys.size()) {
                return null;
            }
            Registry<Biome> registry = RegistryAccess.registryAccess().getRegistry(RegistryKey.BIOME);
            return registry.get(keys.get(id));
        }

        @Override
        public int count() {
            return table().keys.size();
        }
    };

    /** Returns the network id of a biome, minus one when Rust does not know it. */
    int id(Biome biome);

    /** Returns the biome of a network id, null when unknown. */
    @Nullable Biome biome(int id);

    /** Returns the number of biomes. */
    int count();

    /** Biome keys in network id order. */
    final class Table {
        final List<NamespacedKey> keys;
        final Map<NamespacedKey, Integer> ids = new HashMap<>();

        private Table(List<NamespacedKey> keys) {
            this.keys = keys;
            for (int i = 0; i < keys.size(); i++) {
                ids.put(keys.get(i), i);
            }
        }

        static Table read() {
            List<NamespacedKey> keys = new ArrayList<>();
            byte @Nullable [] snapshot = Native.registrySnapshot("minecraft:worldgen/biome");
            if (snapshot != null) {
                Wire.Reader r = new Wire.Reader(snapshot);
                while (r.hasMore()) {
                    NamespacedKey key = NamespacedKey.fromString(r.text());
                    int facts = r.i32();
                    for (int i = 0; i < facts; i++) {
                        r.i32();
                    }
                    keys.add(key != null ? key : NamespacedKey.minecraft("plains"));
                }
            }
            return new Table(List.copyOf(keys));
        }
    }
}
