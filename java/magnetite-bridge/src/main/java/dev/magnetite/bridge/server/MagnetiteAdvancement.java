package dev.magnetite.bridge.server;

import dev.magnetite.bridge.Native;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.entity.PlayerData;
import io.papermc.paper.advancement.AdvancementDisplay;
import java.util.ArrayList;
import java.util.Collection;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.event.HoverEvent;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.advancement.Advancement;
import org.bukkit.advancement.AdvancementRequirement;
import org.bukkit.advancement.AdvancementRequirements;
import org.bukkit.inventory.ItemStack;
import org.jspecify.annotations.Nullable;

/** An advancement of the loaded data packs, read from Rust on first use and relisted on reload. */
public final class MagnetiteAdvancement implements Advancement {

    private static final Object LOCK = new Object();
    private static long generation = Long.MIN_VALUE;
    private static long checkedTick = Long.MIN_VALUE;
    private static Map<NamespacedKey, MagnetiteAdvancement> all = Map.of();

    private final NamespacedKey key;
    private volatile @Nullable Definition definition;

    /** What the data pack says about an advancement. */
    private record Definition(String parent, List<String> criteria, List<List<String>> requirements,
            @Nullable AdvancementDisplay display) {
    }

    private MagnetiteAdvancement(NamespacedKey key) {
        this.key = key;
    }

    // Lists the advancements again at most once per tick, keeping objects while nothing changed.
    private static Map<NamespacedKey, MagnetiteAdvancement> all() {
        synchronized (LOCK) {
            long tick = Native.currentTick();
            if (tick == checkedTick && !all.isEmpty()) {
                return all;
            }
            checkedTick = tick;
            Map.Entry<Long, List<String>> listed = PlayerData.advancements();
            if (listed.getKey() == generation && !all.isEmpty()) {
                return all;
            }
            Map<NamespacedKey, MagnetiteAdvancement> fresh = new LinkedHashMap<>();
            for (String id : listed.getValue()) {
                NamespacedKey k = NamespacedKey.fromString(id);
                if (k != null) {
                    MagnetiteAdvancement old = all.get(k);
                    fresh.put(k, old != null && listed.getKey() == generation ? old : new MagnetiteAdvancement(k));
                }
            }
            generation = listed.getKey();
            all = fresh;
            return fresh;
        }
    }

    /** Finds an advancement, or null when no data pack has it. */
    public static @Nullable Advancement get(NamespacedKey key) {
        return all().get(key);
    }

    /** Lists every advancement in key order. */
    public static List<Advancement> list() {
        return new ArrayList<>(all().values());
    }

    private Definition definition() {
        Definition d = definition;
        if (d != null) {
            return d;
        }
        Wire.Reader in = PlayerData.advancementInfo(key.toString());
        if (in == null) {
            d = new Definition("", List.of(), List.of(), null);
        } else {
            String parent = in.text();
            int n = in.i32();
            List<String> criteria = new ArrayList<>(n);
            for (int i = 0; i < n; i++) {
                criteria.add(in.text());
            }
            int groups = in.i32();
            List<List<String>> requirements = new ArrayList<>(groups);
            for (int i = 0; i < groups; i++) {
                int size = in.i32();
                List<String> group = new ArrayList<>(size);
                for (int j = 0; j < size; j++) {
                    group.add(in.text());
                }
                requirements.add(List.copyOf(group));
            }
            AdvancementDisplay display = in.i32() == 0 ? null : readDisplay(in);
            d = new Definition(parent, List.copyOf(criteria), List.copyOf(requirements), display);
        }
        definition = d;
        return d;
    }

    private static AdvancementDisplay readDisplay(Wire.Reader in) {
        Component title = Text.fromJson(in.text());
        Component description = Text.fromJson(in.text());
        String icon = in.text();
        int frame = in.i32();
        int flags = in.i32();
        in.i64();
        in.i64();
        String background = in.hasMore() ? in.text() : "";
        Material material = Material.matchMaterial(icon);
        return new Display(switch (frame) {
            case 1 -> AdvancementDisplay.Frame.CHALLENGE;
            case 2 -> AdvancementDisplay.Frame.GOAL;
            default -> AdvancementDisplay.Frame.TASK;
        }, title, description, material == null ? ItemStack.empty() : new ItemStack(material), flags,
                background.isEmpty() ? null : NamespacedKey.fromString(background));
    }

    /** The display of an advancement, with flags 1 toast, 2 chat announcement and 4 hidden. */
    private record Display(AdvancementDisplay.Frame frame, Component title, Component description, ItemStack iconStack, int flags,
            @Nullable NamespacedKey backgroundPath) implements AdvancementDisplay {

        @Override
        public ItemStack icon() {
            return iconStack.clone();
        }

        @Override
        public boolean doesShowToast() {
            return (flags & 1) != 0;
        }

        @Override
        public boolean doesAnnounceToChat() {
            return (flags & 2) != 0;
        }

        @Override
        public boolean isHidden() {
            return (flags & 4) != 0;
        }

        // Vanilla chat shows the title in square brackets with the description on hover.
        @Override
        public Component displayName() {
            Component hover = title.color(frame.color()).append(Component.newline()).append(description);
            return Component.text("[").append(title).append(Component.text("]")).color(frame.color())
                    .hoverEvent(HoverEvent.showText(hover));
        }
    }

    @Override
    public NamespacedKey getKey() {
        return key;
    }

    @Override
    public Collection<String> getCriteria() {
        return definition().criteria();
    }

    @Override
    public AdvancementRequirements getRequirements() {
        List<AdvancementRequirement> out = new ArrayList<>();
        for (List<String> group : definition().requirements()) {
            out.add(new AdvancementRequirement() {
                @Override
                public List<String> getRequiredCriteria() {
                    return group;
                }

                @Override
                public boolean isStrict() {
                    return group.size() == 1;
                }
            });
        }
        List<AdvancementRequirement> list = List.copyOf(out);
        return () -> list;
    }

    @Override
    public @Nullable AdvancementDisplay getDisplay() {
        return definition().display();
    }

    @Override
    public Component displayName() {
        AdvancementDisplay display = getDisplay();
        return display != null ? display.displayName() : Component.text(key.toString());
    }

    @Override
    public @Nullable Advancement getParent() {
        String parent = definition().parent();
        NamespacedKey k = parent.isEmpty() ? null : NamespacedKey.fromString(parent);
        return k == null ? null : get(k);
    }

    @Override
    public Collection<Advancement> getChildren() {
        List<Advancement> out = new ArrayList<>();
        String self = key.toString();
        for (MagnetiteAdvancement a : all().values()) {
            if (a.definition().parent().equals(self)) {
                out.add(a);
            }
        }
        return List.copyOf(out);
    }

    @Override
    public Advancement getRoot() {
        Advancement at = this;
        for (int depth = 0; depth < 1024; depth++) {
            Advancement parent = at.getParent();
            if (parent == null) {
                break;
            }
            at = parent;
        }
        return at;
    }

    @Override
    public boolean equals(Object obj) {
        return obj instanceof MagnetiteAdvancement other && other.key.equals(key);
    }

    @Override
    public int hashCode() {
        return key.hashCode();
    }

    @Override
    public String toString() {
        return "MagnetiteAdvancement{" + key + "}";
    }
}
