package dev.magnetite.bridge.world;

import dev.magnetite.bridge.registry.GameData;
import dev.magnetite.bridge.registry.Unimplemented;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;
import java.lang.reflect.ParameterizedType;
import java.lang.reflect.Proxy;
import java.lang.reflect.Type;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.EnumSet;
import java.util.HashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;
import org.bukkit.Axis;
import org.bukkit.Bukkit;
import org.bukkit.Instrument;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.Note;
import org.bukkit.block.BlockFace;
import org.bukkit.block.data.Bisected;
import org.bukkit.block.data.BlockData;
import org.bukkit.block.structure.Mirror;
import org.bukkit.block.structure.StructureRotation;
import org.jspecify.annotations.Nullable;

/** Block data with real properties. */
@SuppressWarnings({"deprecation", "removal", "unchecked", "rawtypes"})
public final class StateBlockData implements InvocationHandler {

    // Rotatable faces by rotation value.
    private static final BlockFace[] ROTATIONS = {BlockFace.SOUTH, BlockFace.SOUTH_SOUTH_WEST, BlockFace.SOUTH_WEST,
            BlockFace.WEST_SOUTH_WEST, BlockFace.WEST, BlockFace.WEST_NORTH_WEST, BlockFace.NORTH_WEST,
            BlockFace.NORTH_NORTH_WEST, BlockFace.NORTH, BlockFace.NORTH_NORTH_EAST, BlockFace.NORTH_EAST,
            BlockFace.EAST_NORTH_EAST, BlockFace.EAST, BlockFace.EAST_SOUTH_EAST, BlockFace.SOUTH_EAST,
            BlockFace.SOUTH_SOUTH_EAST};

    private static final Map<String, String> INSTRUMENTS = Map.ofEntries(Map.entry("harp", "piano"),
            Map.entry("basedrum", "bass_drum"), Map.entry("snare", "snare_drum"), Map.entry("hat", "sticks"),
            Map.entry("bass", "bass_guitar"), Map.entry("flute", "flute"), Map.entry("bell", "bell"),
            Map.entry("guitar", "guitar"), Map.entry("chime", "chime"), Map.entry("xylophone", "xylophone"),
            Map.entry("iron_xylophone", "iron_xylophone"), Map.entry("cow_bell", "cow_bell"),
            Map.entry("didgeridoo", "didgeridoo"), Map.entry("bit", "bit"), Map.entry("banjo", "banjo"),
            Map.entry("pling", "pling"));

    private final BlockStates.Info info;
    private volatile int state;
    // Properties the plugin set or named, bit per property position.
    private volatile long specified;

    private StateBlockData(BlockStates.Info info, int state, long specified) {
        this.info = info;
        this.state = state;
        this.specified = specified;
    }

    /** Creates the data of a state as the world reports it, every property specified. */
    public static @Nullable BlockData ofState(int state) {
        BlockStates.Info info = BlockStates.ofState(state);
        return info == null ? null : create(info, state, -1L);
    }

    /** Creates the default state of a block, no property specified. */
    public static BlockData ofMaterial(Material material) {
        BlockStates.Info info = material.isBlock() ? BlockStates.of(material) : null;
        if (info == null) {
            if (!GameData.get().hasBlocks() && material.isBlock()) {
                return MaterialBlockData.of(material);
            }
            throw new IllegalArgumentException(material + " is not a block");
        }
        return create(info, info.defaultState(), 0L);
    }

    /** Parses block data text such as minecraftoak_stairsfacing=east. */
    public static BlockData parse(String text) {
        String trimmed = text.trim();
        int open = trimmed.indexOf('[');
        String name = open < 0 ? trimmed : trimmed.substring(0, open);
        NamespacedKey key = NamespacedKey.fromString(name.toLowerCase(Locale.ROOT));
        BlockStates.Info info = key == null ? null : BlockStates.of(key);
        if (info == null) {
            throw new IllegalArgumentException("Could not parse data: " + text);
        }
        return parseProperties(info, open < 0 ? "" : trimmed.substring(open), text);
    }

    /** Parses a property list for a known block. */
    public static BlockData parse(Material material, String text) {
        String trimmed = text.trim();
        if (!trimmed.startsWith("[")) {
            BlockData full = parse(trimmed);
            if (full.getMaterial() != material) {
                throw new IllegalArgumentException("Data " + text + " is not of " + material);
            }
            return full;
        }
        BlockStates.Info info = BlockStates.of(material);
        if (info == null) {
            throw new IllegalArgumentException(material + " is not a block");
        }
        return parseProperties(info, trimmed, text);
    }

    private static BlockData parseProperties(BlockStates.Info info, String list, String whole) {
        int state = info.defaultState();
        long mask = 0;
        if (!list.isEmpty()) {
            if (!list.endsWith("]")) {
                throw new IllegalArgumentException("Could not parse data: " + whole);
            }
            String body = list.substring(1, list.length() - 1);
            for (String pair : body.isEmpty() ? new String[0] : body.split(",")) {
                int eq = pair.indexOf('=');
                if (eq < 0) {
                    throw new IllegalArgumentException("Could not parse data: " + whole);
                }
                String property = pair.substring(0, eq).trim();
                String value = pair.substring(eq + 1).trim();
                int p = info.property(property);
                if (p < 0) {
                    throw new IllegalArgumentException("Unknown property " + property + " in " + whole);
                }
                int v = indexOf(info.values(p), value);
                if (v < 0) {
                    throw new IllegalArgumentException("Unknown value " + value + " for " + property + " in " + whole);
                }
                state = info.with(state, p, v);
                mask |= 1L << p;
            }
        }
        return create(info, state, mask);
    }

    private static int indexOf(String[] values, String value) {
        for (int i = 0; i < values.length; i++) {
            if (values[i].equals(value)) {
                return i;
            }
        }
        return -1;
    }

    private static BlockData create(BlockStates.Info info, int state, long specified) {
        Material material = info.material();
        Class<? extends BlockData> shape = BlockData.class;
        if (material.isBlock()) {
            try {
                shape = material.asBlockType().getBlockDataClass();
            } catch (RuntimeException e) {
                shape = BlockData.class;
            }
        }
        Object proxy = Proxy.newProxyInstance(BlockData.class.getClassLoader(), new Class<?>[] {shape},
                new StateBlockData(info, state, specified));
        return (BlockData) proxy;
    }

    /** Returns the network state id of any block data. */
    public static int stateOf(BlockData data) {
        if (Proxy.isProxyClass(data.getClass()) && Proxy.getInvocationHandler(data) instanceof StateBlockData h) {
            return h.state;
        }
        return GameData.get().defaultState(data.getMaterial());
    }

    private static @Nullable StateBlockData handlerOf(Object data) {
        if (data != null && Proxy.isProxyClass(data.getClass())
                && Proxy.getInvocationHandler(data) instanceof StateBlockData h) {
            return h;
        }
        return null;
    }

    // Text

    private String asString(boolean hideUnspecified) {
        Map<String, String> sorted = new TreeMap<>();
        for (int p = 0; p < info.count(); p++) {
            if (hideUnspecified && (specified & (1L << p)) == 0) {
                continue;
            }
            sorted.put(info.name(p), info.values(p)[info.valueIndex(state, p)]);
        }
        StringBuilder out = new StringBuilder(info.key().toString());
        if (!sorted.isEmpty()) {
            out.append('[');
            boolean first = true;
            for (Map.Entry<String, String> e : sorted.entrySet()) {
                if (!first) {
                    out.append(',');
                }
                first = false;
                out.append(e.getKey()).append('=').append(e.getValue());
            }
            out.append(']');
        }
        return out.toString();
    }

    // Property access

    private int need(String property) {
        int p = info.property(property);
        if (p < 0) {
            throw new IllegalStateException(info.key() + " has no property " + property);
        }
        return p;
    }

    private String value(String property) {
        int p = need(property);
        return info.values(p)[info.valueIndex(state, p)];
    }

    private void set(String property, String value) {
        int p = need(property);
        int v = indexOf(info.values(p), value);
        if (v < 0) {
            throw new IllegalArgumentException("Value " + value + " is not allowed for " + property);
        }
        state = info.with(state, p, v);
        specified |= 1L << p;
    }

    private static Object toEnum(Class<?> type, String value) {
        String v = value;
        if (type == BlockFace.class) {
            return BlockFace.valueOf(v.toUpperCase(Locale.ROOT));
        }
        if (type == Axis.class) {
            return Axis.valueOf(v.toUpperCase(Locale.ROOT));
        }
        if (type == Bisected.Half.class) {
            v = v.equals("upper") ? "top" : v.equals("lower") ? "bottom" : v;
        } else if (type == Instrument.class) {
            v = INSTRUMENTS.getOrDefault(v, v);
        }
        return Enum.valueOf((Class<Enum>) type, v.toUpperCase(Locale.ROOT));
    }

    private String fromEnum(String property, Object e) {
        String v = ((Enum<?>) e).name().toLowerCase(Locale.ROOT);
        if (e instanceof Bisected.Half) {
            boolean upper = indexOf(info.values(need(property)), "upper") >= 0;
            return upper ? (v.equals("top") ? "upper" : "lower") : v;
        }
        if (e instanceof Instrument) {
            for (Map.Entry<String, String> entry : INSTRUMENTS.entrySet()) {
                if (entry.getValue().equals(v)) {
                    return entry.getKey();
                }
            }
        }
        return v;
    }

    private static String faceName(BlockFace face) {
        return face.name().toLowerCase(Locale.ROOT);
    }

    private boolean has(String property) {
        return info.property(property) >= 0;
    }

    private Set<BlockFace> multiFaces(boolean onlySet) {
        Set<BlockFace> out = EnumSet.noneOf(BlockFace.class);
        for (BlockFace face : new BlockFace[] {BlockFace.NORTH, BlockFace.EAST, BlockFace.SOUTH, BlockFace.WEST,
                BlockFace.UP, BlockFace.DOWN}) {
            String name = faceName(face);
            if (has(name) && (!onlySet || value(name).equals("true"))) {
                out.add(face);
            }
        }
        return out;
    }

    private Set<BlockFace> allValues(String property) {
        Set<BlockFace> out = EnumSet.noneOf(BlockFace.class);
        for (String v : info.values(need(property))) {
            out.add(BlockFace.valueOf(v.toUpperCase(Locale.ROOT)));
        }
        return out;
    }

    private int bound(String property, boolean max) {
        int best = max ? Integer.MIN_VALUE : Integer.MAX_VALUE;
        for (String v : info.values(need(property))) {
            int n = Integer.parseInt(v);
            best = max ? Math.max(best, n) : Math.min(best, n);
        }
        return best;
    }

    private @Nullable Object accessor(Method method, Object[] args) {
        String name = method.getName();
        Class<?>[] types = method.getParameterTypes();
        Class<?> returns = method.getReturnType();
        // Faces first, their names clash with the single property rules.
        if (types.length == 1 && types[0] == BlockFace.class) {
            String property = faceName((BlockFace) args[0]);
            switch (name) {
                case "hasFace" -> {
                    return has(property) && value(property).equals("true");
                }
                case "getFace", "getHeight" -> {
                    return toEnum(returns, value(property));
                }
                default -> {
                    // Falls to the generic rules.
                }
            }
        }
        if (types.length == 2 && types[0] == BlockFace.class) {
            String property = faceName((BlockFace) args[0]);
            if (name.equals("setFace") && types[1] == boolean.class) {
                set(property, args[1].toString());
                return null;
            }
            if (name.equals("setFace") || name.equals("setHeight")) {
                set(property, fromEnum(property, args[1]));
                return null;
            }
        }
        if (types.length == 0) {
            switch (name) {
                case "getFaces" -> {
                    return has("facing") ? allValues("facing") : multiFaces(true);
                }
                case "getAllowedFaces" -> {
                    return multiFaces(false);
                }
                case "getVerticalDirections" -> {
                    return allValues("vertical_direction");
                }
                case "getAxes" -> {
                    Set<Axis> axes = EnumSet.noneOf(Axis.class);
                    for (String v : info.values(need("axis"))) {
                        axes.add(Axis.valueOf(v.toUpperCase(Locale.ROOT)));
                    }
                    return axes;
                }
                case "getShapes" -> {
                    Set<Object> shapes = new LinkedHashSet<>();
                    for (String v : info.values(need("shape"))) {
                        shapes.add(Enum.valueOf((Class<Enum>) typeArgument(method), v.toUpperCase(Locale.ROOT)));
                    }
                    return shapes;
                }
                case "getRotation" -> {
                    return ROTATIONS[Integer.parseInt(value("rotation"))];
                }
                case "getNote" -> {
                    return new Note(Integer.parseInt(value("note")));
                }
                default -> {
                    // Falls to the generic rules.
                }
            }
            if (name.startsWith("is") && returns == boolean.class) {
                return value(BlockStates.snake(name.substring(2))).equals("true");
            }
            if (name.startsWith("has") && returns == boolean.class) {
                return value(BlockStates.snake(name)).equals("true");
            }
            if (name.startsWith("getMaximum")) {
                return bound(BlockStates.snake(name.substring(10)), true);
            }
            if (name.startsWith("getMinimum")) {
                return bound(BlockStates.snake(name.substring(10)), false);
            }
            if (name.startsWith("get")) {
                String v = value(BlockStates.snake(name.substring(3)));
                if (returns == int.class) {
                    return Integer.parseInt(v);
                }
                if (returns == boolean.class) {
                    return v.equals("true");
                }
                if (returns.isEnum() || returns == BlockFace.class || returns == Axis.class) {
                    return toEnum(returns, v);
                }
            }
        } else if (types.length == 1 && name.startsWith("set")) {
            String property = BlockStates.snake(name.substring(3));
            Class<?> type = types[0];
            if (name.equals("setRotation")) {
                int at = Arrays.asList(ROTATIONS).indexOf(args[0]);
                if (at < 0) {
                    throw new IllegalArgumentException("Illegal rotation " + args[0]);
                }
                set("rotation", Integer.toString(at));
            } else if (name.equals("setNote")) {
                set("note", Integer.toString(((Note) args[0]).getId()));
            } else if (type == boolean.class) {
                set(property, args[0].toString());
            } else if (type == int.class) {
                int v = (Integer) args[0];
                int p = need(property);
                if (indexOf(info.values(p), Integer.toString(v)) < 0) {
                    throw new IllegalArgumentException(property + " must be between " + bound(property, false)
                            + " and " + bound(property, true));
                }
                set(property, Integer.toString(v));
            } else {
                set(property, fromEnum(property, args[0]));
            }
            return null;
        }
        throw Unimplemented.of("BlockData." + name);
    }

    private static Class<?> typeArgument(Method method) {
        Type t = method.getGenericReturnType();
        if (t instanceof ParameterizedType p
                && p.getActualTypeArguments()[0] instanceof Class<?> c) {
            return c;
        }
        throw Unimplemented.of("BlockData." + method.getName());
    }

    // Dispatch

    @Override
    public @Nullable Object invoke(Object proxy, Method method, Object @Nullable [] args) throws Throwable {
        Object[] a = args == null ? new Object[0] : args;
        String name = method.getName();
        switch (name) {
            case "getMaterial", "getPlacementMaterial" -> {
                return info.material();
            }
            case "getAsString" -> {
                return asString(a.length == 1 && (Boolean) a[0]);
            }
            case "clone" -> {
                return create(info, state, specified);
            }
            case "hashCode" -> {
                return state;
            }
            case "toString" -> {
                return "StateBlockData{" + asString(false) + "}";
            }
            case "equals" -> {
                StateBlockData other = handlerOf(a[0]);
                return other != null && other.state == state;
            }
            case "matches" -> {
                StateBlockData other = handlerOf(a[0]);
                if (other == null || other.info != info) {
                    return false;
                }
                // The filter is the argument, its named properties must equal ours.
                for (int p = 0; p < info.count(); p++) {
                    if ((other.specified & (1L << p)) != 0 && other.info.valueIndex(other.state, p)
                            != info.valueIndex(state, p)) {
                        return false;
                    }
                }
                return true;
            }
            case "merge" -> {
                StateBlockData other = handlerOf(a[0]);
                if (other == null || other.info != info) {
                    throw new IllegalArgumentException("Can only merge data of the same block");
                }
                int merged = state;
                long mask = specified;
                for (int p = 0; p < info.count(); p++) {
                    if ((other.specified & (1L << p)) != 0) {
                        merged = info.with(merged, p, other.info.valueIndex(other.state, p));
                        mask |= 1L << p;
                    }
                }
                return create(info, merged, mask);
            }
            case "copyTo" -> {
                StateBlockData other = handlerOf(a[0]);
                if (other == null || other.info != info) {
                    throw new IllegalArgumentException("Can only copy to data of the same block");
                }
                other.state = state;
                other.specified = specified;
                return null;
            }
            case "rotate" -> {
                int steps = switch ((StructureRotation) a[0]) {
                    case CLOCKWISE_90 -> 1;
                    case CLOCKWISE_180 -> 2;
                    case COUNTERCLOCKWISE_90 -> 3;
                    default -> 0;
                };
                transform(steps, 0);
                return null;
            }
            case "mirror" -> {
                int mirror = switch ((Mirror) a[0]) {
                    case LEFT_RIGHT -> 1;
                    case FRONT_BACK -> 2;
                    default -> 0;
                };
                transform(0, mirror);
                return null;
            }
            case "createBlockState" -> {
                return MagnetiteBlockState.detached(
                        (MagnetiteWorld) Bukkit.getWorlds().get(0), (BlockData) proxy);
            }
            case "getSoundGroup" -> {
                return BlockSounds.of(state);
            }
            case "getCollisionShape" -> {
                return BlockSounds.shape(state);
            }
            case "isSupported", "isFaceSturdy" -> {
                return true;
            }
            case "isOccluding" -> {
                return info.material().isOccluding();
            }
            case "isReplaceable" -> {
                return (GameData.get().blockFlags(info.key()) & GameData.REPLACEABLE) != 0;
            }
            case "getLightEmission" -> {
                return Math.max(0, GameData.get().blockFact(GameData.get().blockIndex(info.key()), 4));
            }
            default -> {
                // Property accessors below.
            }
        }
        if (isBlockDataMethod(method)) {
            if (method.isDefault()) {
                return InvocationHandler.invokeDefault(proxy, method, a);
            }
            throw Unimplemented.of("BlockData." + name);
        }
        return accessor(method, a);
    }

    private static final String[] HORIZONTAL = {"north", "east", "south", "west"};

    private static String turn(String face, int steps) {
        int i = Arrays.asList(HORIZONTAL).indexOf(face);
        return i < 0 ? face : HORIZONTAL[(i + steps) % 4];
    }

    // Flips a face for a mirror, 1 swaps north and south, 2 swaps east and west.
    private static String flip(String face, int mirror) {
        if (mirror == 1) {
            return face.equals("north") ? "south" : face.equals("south") ? "north" : face;
        }
        if (mirror == 2) {
            return face.equals("east") ? "west" : face.equals("west") ? "east" : face;
        }
        return face;
    }

    private static String railShape(String shape, int steps, int mirror) {
        String s = shape;
        for (int i = 0; i < steps; i++) {
            s = switch (s) {
                case "north_south" -> "east_west";
                case "east_west" -> "north_south";
                case "ascending_east" -> "ascending_south";
                case "ascending_south" -> "ascending_west";
                case "ascending_west" -> "ascending_north";
                case "ascending_north" -> "ascending_east";
                case "south_east" -> "south_west";
                case "south_west" -> "north_west";
                case "north_west" -> "north_east";
                case "north_east" -> "south_east";
                default -> s;
            };
        }
        if (mirror == 1) {
            s = switch (s) {
                case "ascending_north" -> "ascending_south";
                case "ascending_south" -> "ascending_north";
                case "south_east" -> "north_east";
                case "north_east" -> "south_east";
                case "south_west" -> "north_west";
                case "north_west" -> "south_west";
                default -> s;
            };
        } else if (mirror == 2) {
            s = switch (s) {
                case "ascending_east" -> "ascending_west";
                case "ascending_west" -> "ascending_east";
                case "south_east" -> "south_west";
                case "south_west" -> "south_east";
                case "north_east" -> "north_west";
                case "north_west" -> "north_east";
                default -> s;
            };
        }
        return s;
    }

    private void put(String property, String value) {
        int p = info.property(property);
        if (p < 0) {
            return;
        }
        int v = indexOf(info.values(p), value);
        if (v >= 0) {
            state = info.with(state, p, v);
        }
    }

    // Applies the vanilla property transforms for a rotation in quarter turns or a mirror.
    private void transform(int steps, int mirror) {
        if (has("facing")) {
            String facing = value("facing");
            String next = flip(turn(facing, steps), mirror);
            if (has("shape") && mirror != 0 && !next.equals(facing)) {
                String shape = value("shape");
                put("shape", shape.contains("left") ? shape.replace("left", "right")
                        : shape.replace("right", "left"));
            }
            put("facing", next);
            if (has("hinge") && mirror != 0) {
                put("hinge", value("hinge").equals("left") ? "right" : "left");
            }
        }
        if (has("axis") && steps % 2 == 1) {
            String axis = value("axis");
            put("axis", axis.equals("x") ? "z" : axis.equals("z") ? "x" : axis);
        }
        if (has("rotation")) {
            int r = Integer.parseInt(value("rotation"));
            r = (r + 4 * steps) % 16;
            if (mirror != 0) {
                int base = r > 8 ? r - 16 : r;
                r = mirror == 2 ? (16 - base) % 16 : (8 - base + 16) % 16;
            }
            put("rotation", Integer.toString(r));
        }
        if (has("north") && has("east") && has("south") && has("west")) {
            String[] old = new String[4];
            for (int i = 0; i < 4; i++) {
                old[i] = value(HORIZONTAL[i]);
            }
            for (int i = 0; i < 4; i++) {
                String to = flip(turn(HORIZONTAL[i], steps), mirror);
                put(to, old[i]);
            }
        }
        if (has("shape") && !has("facing")) {
            put("shape", railShape(value("shape"), steps, mirror));
        }
    }

    private static boolean isBlockDataMethod(Method method) {
        try {
            BlockData.class.getMethod(method.getName(), method.getParameterTypes());
            return true;
        } catch (NoSuchMethodException e) {
            return false;
        }
    }

    /** Lists every state of a block. */
    public static List<BlockData> allStates(Material material) {
        BlockStates.Info info = BlockStates.of(material);
        List<BlockData> out = new ArrayList<>();
        if (info == null) {
            return out;
        }
        int first = info.firstState();
        int count = GameData.get().blockFact(GameData.get().blockIndex(info.key()), 1);
        for (int i = 0; i < Math.max(count, 1); i++) {
            out.add(create(info, first + i, -1L));
        }
        return out;
    }

    /** Lists the property names and values of a state, for diagnostics. */
    public static Map<String, String> properties(int state) {
        Map<String, String> out = new HashMap<>();
        BlockStates.Info info = BlockStates.ofState(state);
        if (info != null) {
            for (int p = 0; p < info.count(); p++) {
                out.put(info.name(p), info.values(p)[info.valueIndex(state, p)]);
            }
        }
        return out;
    }
}
