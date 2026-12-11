package dev.magnetite.bridge.entity;

import com.destroystokyo.paper.ClientOption;
import com.destroystokyo.paper.SkinParts;
import java.util.IdentityHashMap;
import java.util.Map;
import org.bukkit.inventory.MainHand;
import org.jspecify.annotations.Nullable;

/** Client options as Paper names them, built from the raw numbers the client sent. */
public final class ClientOptions {

    private ClientOptions() {
    }

    /** The skin layers of a raw mask, cape first. */
    public static SkinParts skinParts(int raw) {
        return new Parts(raw & 0x7F);
    }

    /** The chat visibility of a client id, full for unknown ids like Paper. */
    public static ClientOption.ChatVisibility chat(int id) {
        return switch (id) {
            case 1 -> ClientOption.ChatVisibility.SYSTEM;
            case 2 -> ClientOption.ChatVisibility.HIDDEN;
            default -> ClientOption.ChatVisibility.FULL;
        };
    }

    /** The particle setting of a client id, 0 all, 1 decreased and 2 minimal. */
    public static ClientOption.ParticleVisibility particles(int id) {
        return switch (id) {
            case 1 -> ClientOption.ParticleVisibility.DECREASED;
            case 2 -> ClientOption.ParticleVisibility.MINIMAL;
            default -> ClientOption.ParticleVisibility.ALL;
        };
    }

    /** The main hand of a client id, 0 left and 1 right. */
    public static MainHand hand(int id) {
        return id == 0 ? MainHand.LEFT : MainHand.RIGHT;
    }

    /** Every option of one client information packet, by key, for the options change event. */
    public static Map<ClientOption<?>, Object> all(String locale, int view, int chat, boolean colors, int skin,
            int hand, boolean filtering, boolean listings, int particles) {
        Map<ClientOption<?>, Object> map = new IdentityHashMap<>();
        map.put(ClientOption.LOCALE, locale);
        map.put(ClientOption.VIEW_DISTANCE, view);
        map.put(ClientOption.CHAT_VISIBILITY, chat(chat));
        map.put(ClientOption.CHAT_COLORS_ENABLED, colors);
        map.put(ClientOption.SKIN_PARTS, skinParts(skin));
        map.put(ClientOption.MAIN_HAND, hand(hand));
        map.put(ClientOption.TEXT_FILTERING_ENABLED, filtering);
        map.put(ClientOption.ALLOW_SERVER_LISTINGS, listings);
        map.put(ClientOption.PARTICLE_VISIBILITY, particles(particles));
        return map;
    }

    /** Reads one option from the raw text Rust keeps per info kind, null before any options. */
    @SuppressWarnings("unchecked")
    public static <T> @Nullable T read(ClientOption<T> option, java.util.function.IntFunction<@Nullable String> raw) {
        Object value;
        if (option == ClientOption.LOCALE) {
            value = raw.apply(dev.magnetite.bridge.Abi.INFO_LOCALE);
        } else if (option == ClientOption.VIEW_DISTANCE) {
            value = number(raw.apply(dev.magnetite.bridge.Abi.INFO_VIEW_DISTANCE));
        } else if (option == ClientOption.CHAT_VISIBILITY) {
            Integer n = number(raw.apply(dev.magnetite.bridge.Abi.INFO_CHAT_VISIBILITY));
            value = n == null ? null : chat(n);
        } else if (option == ClientOption.CHAT_COLORS_ENABLED) {
            value = flag(raw.apply(dev.magnetite.bridge.Abi.INFO_CHAT_COLORS));
        } else if (option == ClientOption.SKIN_PARTS) {
            Integer n = number(raw.apply(dev.magnetite.bridge.Abi.INFO_SKIN_PARTS));
            value = n == null ? null : skinParts(n);
        } else if (option == ClientOption.MAIN_HAND) {
            Integer n = number(raw.apply(dev.magnetite.bridge.Abi.INFO_MAIN_HAND));
            value = n == null ? null : hand(n);
        } else if (option == ClientOption.TEXT_FILTERING_ENABLED) {
            value = flag(raw.apply(dev.magnetite.bridge.Abi.INFO_TEXT_FILTERING));
        } else if (option == ClientOption.ALLOW_SERVER_LISTINGS) {
            value = flag(raw.apply(dev.magnetite.bridge.Abi.INFO_ALLOW_LISTINGS));
        } else if (option == ClientOption.PARTICLE_VISIBILITY) {
            Integer n = number(raw.apply(dev.magnetite.bridge.Abi.INFO_PARTICLES));
            value = n == null ? null : particles(n);
        } else {
            throw new IllegalArgumentException("Unknown client option " + option);
        }
        return (T) value;
    }

    private static @Nullable Integer number(@Nullable String s) {
        if (s == null || s.isEmpty()) {
            return null;
        }
        try {
            return Integer.parseInt(s);
        } catch (NumberFormatException e) {
            return null;
        }
    }

    private static @Nullable Boolean flag(@Nullable String s) {
        Integer n = number(s);
        return n == null ? null : n != 0;
    }

    /** Every skin layer shown, as a mutable set for the API bridge. */
    public static SkinParts.Mutable allParts() {
        return new MutableParts(0x7F);
    }

    private static boolean bit(int raw, int bit) {
        return (raw & bit) != 0;
    }

    // Skin layers over the raw mask, like PaperSkinParts.
    private record Parts(int raw) implements SkinParts {
        @Override
        public boolean hasCapeEnabled() {
            return bit(raw, 1);
        }

        @Override
        public boolean hasJacketEnabled() {
            return bit(raw, 2);
        }

        @Override
        public boolean hasLeftSleeveEnabled() {
            return bit(raw, 4);
        }

        @Override
        public boolean hasRightSleeveEnabled() {
            return bit(raw, 8);
        }

        @Override
        public boolean hasLeftPantsEnabled() {
            return bit(raw, 16);
        }

        @Override
        public boolean hasRightPantsEnabled() {
            return bit(raw, 32);
        }

        @Override
        public boolean hasHatsEnabled() {
            return bit(raw, 64);
        }

        @Override
        public int getRaw() {
            return raw;
        }

        @Override
        public SkinParts.Mutable mutableCopy() {
            return new MutableParts(raw);
        }
    }

    // Skin layers a plugin may change, like PaperSkinParts.Mutable.
    private static final class MutableParts implements SkinParts.Mutable {
        private int raw;

        MutableParts(int raw) {
            this.raw = raw;
        }

        private void set(int bit, boolean on) {
            raw = on ? raw | bit : raw & ~bit;
        }

        @Override
        public boolean hasCapeEnabled() {
            return bit(raw, 1);
        }

        @Override
        public boolean hasJacketEnabled() {
            return bit(raw, 2);
        }

        @Override
        public boolean hasLeftSleeveEnabled() {
            return bit(raw, 4);
        }

        @Override
        public boolean hasRightSleeveEnabled() {
            return bit(raw, 8);
        }

        @Override
        public boolean hasLeftPantsEnabled() {
            return bit(raw, 16);
        }

        @Override
        public boolean hasRightPantsEnabled() {
            return bit(raw, 32);
        }

        @Override
        public boolean hasHatsEnabled() {
            return bit(raw, 64);
        }

        @Override
        public int getRaw() {
            return raw;
        }

        @Override
        public SkinParts.Mutable mutableCopy() {
            return new MutableParts(raw);
        }

        @Override
        public void setCapeEnabled(boolean enabled) {
            set(1, enabled);
        }

        @Override
        public void setJacketEnabled(boolean enabled) {
            set(2, enabled);
        }

        @Override
        public void setLeftSleeveEnabled(boolean enabled) {
            set(4, enabled);
        }

        @Override
        public void setRightSleeveEnabled(boolean enabled) {
            set(8, enabled);
        }

        @Override
        public void setLeftPantsEnabled(boolean enabled) {
            set(16, enabled);
        }

        @Override
        public void setRightPantsEnabled(boolean enabled) {
            set(32, enabled);
        }

        @Override
        public void setHatsEnabled(boolean enabled) {
            set(64, enabled);
        }

        @Override
        public SkinParts immutableCopy() {
            return new Parts(raw);
        }
    }
}
