package dev.magnetite.bridge.server;

import com.mojang.brigadier.arguments.StringArgumentType;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import io.papermc.paper.datapack.Datapack;
import io.papermc.paper.datapack.DatapackManager;
import io.papermc.paper.datapack.DatapackSource;
import java.util.ArrayList;
import java.util.Collection;
import java.util.Collections;
import java.util.HashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import net.kyori.adventure.key.Key;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.event.HoverEvent;
import net.kyori.adventure.text.format.NamedTextColor;
import net.kyori.adventure.text.serializer.gson.GsonComponentSerializer;
import org.bukkit.FeatureFlag;
import org.jspecify.annotations.Nullable;

/** The Paper data pack manager, where toggling a pack reloads the packs on the next tick. */
public final class MagnetiteDatapackManager implements DatapackManager {

    private static final int LIST = 0;
    private static final int SET_ENABLED = 1;
    private static final int REFRESH = 2;

    private static final DatapackSource[] SOURCES = {
        DatapackSource.DEFAULT, DatapackSource.BUILT_IN, DatapackSource.FEATURE, DatapackSource.WORLD,
        DatapackSource.SERVER,
    };
    private static final Datapack.Compatibility[] COMPATIBILITY = Datapack.Compatibility.values();

    /** The packs and the enabled order as of one listing. */
    private record Listing(List<Datapack> all, List<Datapack> enabled) {
    }

    /** Creates the manager. */
    public MagnetiteDatapackManager() {
    }

    private static Wire.Reader call(Wire.Writer w) {
        HostCall.Result r = HostCall.call(HostCall.DATAPACK, 0, w.toBytes());
        if (!r.ok()) {
            throw new IllegalStateException("Data packs can only be read and changed on the main thread");
        }
        return r.reader();
    }

    private static Component json(String text) {
        try {
            return GsonComponentSerializer.gson().deserialize(text);
        } catch (RuntimeException e) {
            return Component.empty();
        }
    }

    private Listing list() {
        Wire.Reader in = call(new Wire.Writer().i32(LIST));
        int n = in.i32();
        List<Pack> all = new ArrayList<>(n);
        for (int i = 0; i < n; i++) {
            String id = in.text();
            Component title = json(in.text());
            Component description = json(in.text());
            int source = in.i32();
            boolean required = in.i32() != 0;
            int compatibility = in.i32();
            int features = in.i32();
            Set<FeatureFlag> flags = new LinkedHashSet<>();
            for (int f = 0; f < features; f++) {
                Key key = Key.key(in.text());
                FeatureFlag flag = FeatureFlag.ALL_FLAGS.value(key);
                if (flag != null) {
                    flags.add(flag);
                }
            }
            boolean on = in.i32() != 0;
            all.add(new Pack(this, id, title, description, required,
                    COMPATIBILITY[Math.clamp(compatibility, 0, COMPATIBILITY.length - 1)],
                    Collections.unmodifiableSet(flags), SOURCES[Math.clamp(source, 0, SOURCES.length - 1)], on));
        }
        Map<String, Pack> byId = new HashMap<>();
        for (Pack p : all) {
            byId.put(p.name, p);
        }
        int m = in.i32();
        List<Datapack> enabled = new ArrayList<>(m);
        for (int i = 0; i < m; i++) {
            Pack p = byId.get(in.text());
            if (p != null) {
                enabled.add(p);
            }
        }
        return new Listing(List.copyOf(all), List.copyOf(enabled));
    }

    @Override
    public void refreshPacks() {
        call(new Wire.Writer().i32(REFRESH));
    }

    @Override
    public @Nullable Datapack getPack(String name) {
        for (Datapack p : list().all()) {
            if (p.getName().equals(name)) {
                return p;
            }
        }
        return null;
    }

    @Override
    public Collection<Datapack> getPacks() {
        return list().all();
    }

    @Override
    public Collection<Datapack> getEnabledPacks() {
        return list().enabled();
    }

    // Like PaperDatapack setEnabled, an unknown pack is an error and no change is no reload.
    private void setEnabled(String name, boolean enabled) {
        HostCall.Result r = HostCall.call(HostCall.DATAPACK, 0,
                new Wire.Writer().i32(SET_ENABLED).text(name).i32(enabled ? 1 : 0).toBytes());
        if (!r.ok()) {
            if (r.code() == -1) {
                throw new IllegalStateException("Cannot toggle state of pack that doesn't exist: " + name);
            }
            throw new IllegalStateException("Data packs can only be changed on the main thread");
        }
    }

    /** One pack of a listing, like PaperDatapack. */
    private static final class Pack implements Datapack {
        private final MagnetiteDatapackManager owner;
        private final String name;
        private final Component title;
        private final Component description;
        private final boolean required;
        private final Compatibility compatibility;
        private final Set<FeatureFlag> features;
        private final DatapackSource source;
        private final boolean enabled;

        Pack(MagnetiteDatapackManager owner, String name, Component title, Component description, boolean required,
                Compatibility compatibility, Set<FeatureFlag> features, DatapackSource source, boolean enabled) {
            this.owner = owner;
            this.name = name;
            this.title = title;
            this.description = description;
            this.required = required;
            this.compatibility = compatibility;
            this.features = features;
            this.source = source;
            this.enabled = enabled;
        }

        @Override
        public String getName() {
            return name;
        }

        @Override
        public Component getTitle() {
            return title;
        }

        @Override
        public Component getDescription() {
            return description;
        }

        @Override
        public boolean isRequired() {
            return required;
        }

        @Override
        public Compatibility getCompatibility() {
            return compatibility;
        }

        @Override
        public Set<FeatureFlag> getRequiredFeatures() {
            return features;
        }

        @Override
        public DatapackSource getSource() {
            return source;
        }

        @Override
        public boolean isEnabled() {
            return enabled;
        }

        @Override
        public void setEnabled(boolean enabled) {
            owner.setEnabled(name, enabled);
        }

        // Like PackLocationInfo createChatLink, the decorated id with a hover title.
        @Override
        public Component computeDisplayName() {
            Component id = Component.text(name);
            Component decorated = source == DatapackSource.DEFAULT ? id
                    : Component.translatable("pack.nameAndSource", NamedTextColor.GRAY, id,
                            Component.translatable("pack.source." + sourceKey(source)));
            return Component.translatable("chat.square_brackets", decorated)
                    .color(enabled ? NamedTextColor.GREEN : NamedTextColor.RED)
                    .insertion(StringArgumentType.escapeIfRequired(name))
                    .hoverEvent(HoverEvent.showText(
                            Component.empty().append(title).append(Component.text("\n")).append(description)));
        }

        private static String sourceKey(DatapackSource source) {
            return source == DatapackSource.BUILT_IN ? "builtin" : source.toString();
        }

        @Override
        public String toString() {
            return "Datapack{name=" + name + ", enabled=" + enabled + "}";
        }
    }
}
