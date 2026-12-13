package dev.magnetite.bridge.command;

import com.destroystokyo.paper.profile.PlayerProfile;
import com.google.common.collect.Range;
import com.google.gson.JsonElement;
import com.google.gson.JsonParseException;
import com.google.gson.JsonParser;
import com.mojang.brigadier.StringReader;
import com.mojang.brigadier.arguments.ArgumentType;
import com.mojang.brigadier.context.CommandContext;
import com.mojang.brigadier.exceptions.CommandSyntaxException;
import com.mojang.brigadier.exceptions.Dynamic2CommandExceptionType;
import com.mojang.brigadier.exceptions.DynamicCommandExceptionType;
import com.mojang.brigadier.exceptions.SimpleCommandExceptionType;
import com.mojang.brigadier.suggestion.Suggestions;
import com.mojang.brigadier.suggestion.SuggestionsBuilder;
import io.papermc.paper.command.brigadier.CommandSourceStack;
import io.papermc.paper.command.brigadier.argument.AxisSet;
import io.papermc.paper.command.brigadier.argument.SignedMessageResolver;
import io.papermc.paper.command.brigadier.argument.position.ColumnBlockPosition;
import io.papermc.paper.command.brigadier.argument.position.ColumnFinePosition;
import io.papermc.paper.command.brigadier.argument.predicate.BlockInWorldPredicate;
import io.papermc.paper.command.brigadier.argument.predicate.ItemStackPredicate;
import io.papermc.paper.command.brigadier.argument.range.DoubleRangeProvider;
import io.papermc.paper.command.brigadier.argument.range.IntegerRangeProvider;
import io.papermc.paper.command.brigadier.argument.resolvers.AngleResolver;
import io.papermc.paper.command.brigadier.argument.resolvers.BlockPositionResolver;
import io.papermc.paper.command.brigadier.argument.resolvers.ColumnBlockPositionResolver;
import io.papermc.paper.command.brigadier.argument.resolvers.ColumnFinePositionResolver;
import io.papermc.paper.command.brigadier.argument.resolvers.FinePositionResolver;
import io.papermc.paper.command.brigadier.argument.resolvers.PlayerProfileListResolver;
import io.papermc.paper.command.brigadier.argument.resolvers.RotationResolver;
import io.papermc.paper.command.brigadier.argument.resolvers.selector.EntitySelectorArgumentResolver;
import io.papermc.paper.command.brigadier.argument.resolvers.selector.PlayerSelectorArgumentResolver;
import io.papermc.paper.entity.LookAnchor;
import io.papermc.paper.math.Position;
import io.papermc.paper.math.Rotation;
import io.papermc.paper.registry.RegistryAccess;
import io.papermc.paper.registry.RegistryKey;
import io.papermc.paper.registry.TypedKey;
import java.io.ByteArrayOutputStream;
import java.nio.charset.StandardCharsets;
import java.util.AbstractSet;
import java.util.ArrayList;
import java.util.Collection;
import java.util.EnumSet;
import java.util.Iterator;
import java.util.List;
import java.util.Locale;
import java.util.Set;
import java.util.UUID;
import java.util.concurrent.CompletableFuture;
import java.util.function.Supplier;
import net.kyori.adventure.chat.SignedMessage;
import net.kyori.adventure.key.Key;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.format.NamedTextColor;
import net.kyori.adventure.text.format.Style;
import net.kyori.adventure.text.format.TextColor;
import net.kyori.adventure.text.serializer.gson.GsonComponentSerializer;
import org.bukkit.Axis;
import org.bukkit.Bukkit;
import org.bukkit.GameMode;
import org.bukkit.HeightMap;
import org.bukkit.Keyed;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.Tag;
import org.bukkit.World;
import org.bukkit.block.BlockState;
import org.bukkit.block.data.BlockData;
import org.bukkit.block.structure.Mirror;
import org.bukkit.block.structure.StructureRotation;
import org.bukkit.entity.Entity;
import org.bukkit.entity.Player;
import org.bukkit.inventory.ItemStack;
import org.bukkit.scoreboard.Criteria;
import org.bukkit.scoreboard.DisplaySlot;
import org.jspecify.annotations.Nullable;

/** The argument types behind Paper ArgumentTypes, parsed on the server like vanilla. */
public final class Arguments {

    private static final SimpleCommandExceptionType POS_INCOMPLETE = simple("argument.pos3d.incomplete");
    private static final SimpleCommandExceptionType POS2_INCOMPLETE = simple("argument.pos2d.incomplete");
    private static final SimpleCommandExceptionType POS_MIXED = simple("argument.pos.mixed");
    private static final SimpleCommandExceptionType POS_MISSING_DOUBLE = simple("argument.pos.missing.double");
    private static final SimpleCommandExceptionType POS_MISSING_INT = simple("argument.pos.missing.int");
    private static final SimpleCommandExceptionType ROTATION_INCOMPLETE = simple("argument.rotation.incomplete");
    private static final SimpleCommandExceptionType ANGLE_INCOMPLETE = simple("argument.angle.incomplete");
    private static final SimpleCommandExceptionType ANGLE_INVALID = simple("argument.angle.invalid");
    private static final SimpleCommandExceptionType SWIZZLE = simple("arguments.swizzle.invalid");
    private static final SimpleCommandExceptionType RANGE_EMPTY = simple("argument.range.empty");
    private static final SimpleCommandExceptionType RANGE_SWAPPED = simple("argument.range.swapped");
    private static final SimpleCommandExceptionType ID_INVALID = simple("argument.id.invalid");
    private static final SimpleCommandExceptionType UUID_INVALID = simple("argument.uuid.invalid");
    private static final SimpleCommandExceptionType TIME_UNIT = simple("argument.time.invalid_unit");
    private static final Dynamic2CommandExceptionType TIME_LOW = new Dynamic2CommandExceptionType(
            (min, found) -> message("argument.time.tick_count_too_low", min, found));
    private static final DynamicCommandExceptionType COLOR = dynamic("argument.color.invalid");
    private static final DynamicCommandExceptionType HEX_COLOR = dynamic("argument.hexcolor.invalid");
    private static final DynamicCommandExceptionType COMPONENT = dynamic("argument.component.invalid");
    private static final DynamicCommandExceptionType STYLE = dynamic("argument.style.invalid");
    private static final DynamicCommandExceptionType DIMENSION = dynamic("argument.dimension.invalid");
    private static final DynamicCommandExceptionType GAME_MODE = dynamic("argument.gamemode.invalid");
    private static final DynamicCommandExceptionType ENUM = dynamic("argument.enum.invalid");
    private static final DynamicCommandExceptionType CRITERIA = dynamic("argument.criteria.invalid");
    private static final DynamicCommandExceptionType ANCHOR = dynamic("argument.anchor.invalid");
    private static final DynamicCommandExceptionType SLOT = dynamic("argument.scoreboardDisplaySlot.invalid");
    private static final DynamicCommandExceptionType ITEM = dynamic("argument.item.id.invalid");
    private static final DynamicCommandExceptionType BLOCK = dynamic("argument.block.id.invalid");
    private static final Dynamic2CommandExceptionType RESOURCE = new Dynamic2CommandExceptionType(
            (key, registry) -> message("argument.resource.not_found", key, registry));

    private Arguments() {
    }

    static ComponentMessages.ComponentMessage message(String key, Object... args) {
        Component[] parts = new Component[args.length];
        for (int i = 0; i < args.length; i++) {
            parts[i] = Component.text(String.valueOf(args[i]));
        }
        return new ComponentMessages.ComponentMessage(Component.translatable(key, parts));
    }

    private static SimpleCommandExceptionType simple(String key) {
        return new SimpleCommandExceptionType(message(key));
    }

    private static DynamicCommandExceptionType dynamic(String key) {
        return new DynamicCommandExceptionType(value -> message(key, value));
    }

    // Parsing pieces

    /** Parses one value from a reader. */
    @FunctionalInterface
    interface Parser<T> {
        T parse(StringReader reader) throws CommandSyntaxException;
    }

    /** An argument type built from a parser and a suggestion list. */
    record Simple<T>(Parser<T> parser, Supplier<? extends Collection<String>> suggestions, Collection<String> examples)
            implements ArgumentType<T> {

        @Override
        public T parse(StringReader reader) throws CommandSyntaxException {
            return parser.parse(reader);
        }

        @Override
        public <S> CompletableFuture<Suggestions> listSuggestions(CommandContext<S> context, SuggestionsBuilder builder) {
            return suggest(builder, suggestions.get());
        }

        @Override
        public Collection<String> getExamples() {
            return examples;
        }
    }

    static CompletableFuture<Suggestions> suggest(SuggestionsBuilder builder, Collection<String> options) {
        String typed = builder.getRemainingLowerCase();
        for (String option : options) {
            String lower = option.toLowerCase(Locale.ROOT);
            if (lower.startsWith(typed) || (lower.startsWith("minecraft:") && lower.startsWith(typed, 10))) {
                builder.suggest(option);
            }
        }
        return builder.buildFuture();
    }

    private static <T> Simple<T> simple(Parser<T> parser, Collection<String> suggestions, String... examples) {
        return new Simple<>(parser, () -> suggestions, List.of(examples));
    }

    static boolean keyChar(char c) {
        return c >= '0' && c <= '9' || c >= 'a' && c <= 'z' || c == '_' || c == ':' || c == '/' || c == '.' || c == '-';
    }

    /** Reads the characters a resource location may hold. */
    static String readKeyText(StringReader reader) {
        int start = reader.getCursor();
        while (reader.canRead() && keyChar(reader.peek())) {
            reader.skip();
        }
        return reader.getString().substring(start, reader.getCursor());
    }

    static NamespacedKey readKey(StringReader reader) throws CommandSyntaxException {
        int start = reader.getCursor();
        NamespacedKey key = NamespacedKey.fromString(readKeyText(reader));
        if (key == null) {
            reader.setCursor(start);
            throw ID_INVALID.createWithContext(reader);
        }
        return key;
    }

    // Reads up to the next space outside brackets, braces and quotes.
    static String readBalanced(StringReader reader) {
        int start = reader.getCursor();
        int depth = 0;
        char quote = 0;
        while (reader.canRead()) {
            char c = reader.peek();
            if (quote != 0) {
                if (c == '\\') {
                    reader.skip();
                } else if (c == quote) {
                    quote = 0;
                }
            } else if (c == '"' || c == '\'') {
                quote = c;
            } else if (c == '[' || c == '{' || c == '(') {
                depth++;
            } else if (c == ']' || c == '}' || c == ')') {
                depth--;
            } else if (c == ' ' && depth <= 0) {
                break;
            }
            reader.skip();
        }
        return reader.getString().substring(start, reader.getCursor());
    }

    /** Reads a min max range such as 1..5, ..5, 1.. or 3. */
    static double[] readRange(StringReader reader, boolean ints) throws CommandSyntaxException {
        int start = reader.getCursor();
        Double min = number(reader, ints);
        Double max;
        if (reader.canRead(2) && reader.peek() == '.' && reader.peek(1) == '.') {
            reader.skip();
            reader.skip();
            max = number(reader, ints);
            if (min == null && max == null) {
                reader.setCursor(start);
                throw RANGE_EMPTY.createWithContext(reader);
            }
        } else {
            if (min == null) {
                reader.setCursor(start);
                throw RANGE_EMPTY.createWithContext(reader);
            }
            max = min;
        }
        double lo = min == null ? Double.NEGATIVE_INFINITY : min;
        double hi = max == null ? Double.POSITIVE_INFINITY : max;
        if (lo > hi) {
            reader.setCursor(start);
            throw RANGE_SWAPPED.createWithContext(reader);
        }
        return new double[] {lo, hi};
    }

    private static @Nullable Double number(StringReader reader, boolean ints) throws CommandSyntaxException {
        int start = reader.getCursor();
        while (reader.canRead() && (Character.isDigit(reader.peek()) || reader.peek() == '-'
                || (!ints && reader.peek() == '.' && !(reader.canRead(2) && reader.peek(1) == '.')))) {
            reader.skip();
        }
        String text = reader.getString().substring(start, reader.getCursor());
        if (text.isEmpty()) {
            return null;
        }
        try {
            return ints ? (double) Integer.parseInt(text) : Double.parseDouble(text);
        } catch (NumberFormatException e) {
            reader.setCursor(start);
            throw (ints ? CommandSyntaxException.BUILT_IN_EXCEPTIONS.readerInvalidInt()
                    : CommandSyntaxException.BUILT_IN_EXCEPTIONS.readerInvalidDouble()).createWithContext(reader, text);
        }
    }

    static @Nullable GameMode gameMode(String name) {
        for (GameMode mode : GameMode.values()) {
            if (mode.name().toLowerCase(Locale.ROOT).equals(name)) {
                return mode;
            }
        }
        return null;
    }

    private static SourceStack stack(CommandSourceStack source) {
        return source instanceof SourceStack s ? s : new SourceStack(source.getSender(), source.getLocation(),
                source.getExecutor());
    }

    // Selectors

    private static List<String> playerNames() {
        List<String> out = new ArrayList<>();
        for (Player p : Bukkit.getOnlinePlayers()) {
            out.add(p.getName());
        }
        return out;
    }

    private record SelectorType<T>(boolean single, boolean players, SelectorResolver<T> resolver)
            implements ArgumentType<T> {

        @Override
        public T parse(StringReader reader) throws CommandSyntaxException {
            int start = reader.getCursor();
            Selector selector = Selector.parse(reader);
            if (single && selector.many()) {
                reader.setCursor(start);
                throw (players ? Selector.TOO_MANY_PLAYERS : Selector.TOO_MANY_ENTITIES).createWithContext(reader);
            }
            if (players && !selector.playersOnly()) {
                reader.setCursor(start);
                throw Selector.ONLY_PLAYERS.createWithContext(reader);
            }
            return resolver.of(selector);
        }

        @Override
        public <S> CompletableFuture<Suggestions> listSuggestions(CommandContext<S> context, SuggestionsBuilder builder) {
            List<String> options = new ArrayList<>(List.of("@p", "@a", "@r", "@s"));
            if (!players) {
                options.add("@e");
                options.add("@n");
            }
            options.addAll(playerNames());
            return suggest(builder, options);
        }

        @Override
        public Collection<String> getExamples() {
            return List.of("Player", "0123", "@e", "@e[type=foo]", "dd12be42-52a9-4a91-a8a1-11c01849e498");
        }
    }

    @FunctionalInterface
    private interface SelectorResolver<T> {
        T of(Selector selector);
    }

    private static List<Entity> find(Selector selector, CommandSourceStack source) throws CommandSyntaxException {
        SourceStack s = stack(source);
        return selector.find(s.sender(), s.location(), s.executor());
    }

    private static List<Player> players(List<Entity> entities) {
        List<Player> out = new ArrayList<>();
        for (Entity e : entities) {
            if (e instanceof Player p) {
                out.add(p);
            }
        }
        return out;
    }

    /** Paper ArgumentTypes entity. */
    public static ArgumentType<EntitySelectorArgumentResolver> entity() {
        return new SelectorType<>(true, false, selector -> source -> {
            List<Entity> found = find(selector, source);
            if (found.isEmpty()) {
                throw Selector.NO_ENTITIES.create();
            }
            return List.of(found.get(0));
        });
    }

    /** Paper ArgumentTypes entities. */
    public static ArgumentType<EntitySelectorArgumentResolver> entities() {
        return new SelectorType<>(false, false, selector -> source -> find(selector, source));
    }

    /** Paper ArgumentTypes player. */
    public static ArgumentType<PlayerSelectorArgumentResolver> player() {
        return new SelectorType<>(true, true, selector -> source -> {
            List<Player> found = players(find(selector, source));
            if (found.isEmpty()) {
                throw Selector.NO_PLAYERS.create();
            }
            return List.of(found.get(0));
        });
    }

    /** Paper ArgumentTypes players. */
    public static ArgumentType<PlayerSelectorArgumentResolver> players() {
        return new SelectorType<>(false, true, selector -> source -> players(find(selector, source)));
    }

    /** Paper ArgumentTypes playerProfiles. */
    public static ArgumentType<PlayerProfileListResolver> playerProfiles() {
        return new Simple<>(reader -> {
            if (reader.canRead() && reader.peek() == '@') {
                Selector selector = Selector.parse(reader);
                return source -> {
                    List<PlayerProfile> out = new ArrayList<>();
                    for (Player p : players(find(selector, source))) {
                        out.add(p.getPlayerProfile());
                    }
                    return out;
                };
            }
            int start = reader.getCursor();
            while (reader.canRead() && reader.peek() != ' ') {
                reader.skip();
            }
            String name = reader.getString().substring(start, reader.getCursor());
            return source -> {
                Player online = Bukkit.getPlayerExact(name);
                if (online != null) {
                    return List.of(online.getPlayerProfile());
                }
                PlayerProfile profile = Bukkit.getOfflinePlayer(name).getPlayerProfile();
                return List.of(profile);
            };
        }, Arguments::playerNames, List.of("Player", "0123", "@e"));
    }

    // Positions

    /** One coordinate, absolute, relative with a tilde or local with a caret. */
    private record Coord(double value, int kind) {
        double resolve(double base) {
            return kind == 1 ? base + value : value;
        }
    }

    private static Coord coord(StringReader reader, boolean ints, boolean center) throws CommandSyntaxException {
        if (!reader.canRead()) {
            throw (ints ? POS_MISSING_INT : POS_MISSING_DOUBLE).createWithContext(reader);
        }
        char c = reader.peek();
        if (c == '~' || c == '^') {
            reader.skip();
            double offset = reader.canRead() && reader.peek() != ' ' ? reader.readDouble() : 0;
            return new Coord(offset, c == '~' ? 1 : 2);
        }
        int start = reader.getCursor();
        if (ints) {
            return new Coord(reader.readInt(), 0);
        }
        double value = reader.readDouble();
        boolean whole = !reader.getString().substring(start, reader.getCursor()).contains(".");
        return new Coord(center && whole ? value + 0.5 : value, 0);
    }

    private static Coord[] coords(StringReader reader, int count, boolean ints, boolean centerXz)
            throws CommandSyntaxException {
        int start = reader.getCursor();
        Coord[] out = new Coord[count];
        for (int i = 0; i < count; i++) {
            if (i > 0) {
                if (!reader.canRead() || reader.peek() != ' ') {
                    reader.setCursor(start);
                    throw (count == 3 ? POS_INCOMPLETE : POS2_INCOMPLETE).createWithContext(reader);
                }
                reader.skip();
            }
            boolean y = count == 3 && i == 1;
            out[i] = coord(reader, ints, centerXz && !y);
        }
        boolean local = out[0].kind() == 2;
        for (Coord c : out) {
            if ((c.kind() == 2) != local) {
                reader.setCursor(start);
                throw POS_MIXED.createWithContext(reader);
            }
        }
        if (local && count != 3) {
            reader.setCursor(start);
            throw POS_MIXED.createWithContext(reader);
        }
        return out;
    }

    // Vanilla LocalCoordinates, left, up and forwards from the source rotation.
    private static double[] resolve(Coord[] c, CommandSourceStack source) {
        Location at = source.getLocation();
        if (c[0].kind() == 2) {
            double yaw = Math.toRadians(at.getYaw() + 90);
            double pitch = Math.toRadians(-at.getPitch());
            double pitchUp = Math.toRadians(-at.getPitch() + 90);
            double[] forward = {Math.cos(yaw) * Math.cos(pitch), Math.sin(pitch), Math.sin(yaw) * Math.cos(pitch)};
            double[] up = {Math.cos(yaw) * Math.cos(pitchUp), Math.sin(pitchUp), Math.sin(yaw) * Math.cos(pitchUp)};
            double[] left = {
                -(forward[1] * up[2] - forward[2] * up[1]),
                -(forward[2] * up[0] - forward[0] * up[2]),
                -(forward[0] * up[1] - forward[1] * up[0]),
            };
            double l = c[0].value();
            double u = c[1].value();
            double f = c[2].value();
            return new double[] {
                at.getX() + forward[0] * f + up[0] * u + left[0] * l,
                at.getY() + forward[1] * f + up[1] * u + left[1] * l,
                at.getZ() + forward[2] * f + up[2] * u + left[2] * l,
            };
        }
        if (c.length == 2) {
            return new double[] {c[0].resolve(at.getX()), c[1].resolve(at.getZ())};
        }
        return new double[] {c[0].resolve(at.getX()), c[1].resolve(at.getY()), c[2].resolve(at.getZ())};
    }

    private static final List<String> COORDS3 = List.of("~", "~ ~", "~ ~ ~");
    private static final List<String> COORDS2 = List.of("~", "~ ~");

    /** Paper ArgumentTypes blockPosition. */
    public static ArgumentType<BlockPositionResolver> blockPosition() {
        return simple(reader -> {
            Coord[] c = coords(reader, 3, true, false);
            return source -> {
                double[] p = resolve(c, source);
                return Position.block((int) Math.floor(p[0]), (int) Math.floor(p[1]), (int) Math.floor(p[2]));
            };
        }, COORDS3, "0 0 0", "~ ~ ~", "^ ^ ^", "^1 ^ ^-5", "~0.5 ~1 ~-5");
    }

    /** Paper ArgumentTypes columnBlockPosition. */
    public static ArgumentType<ColumnBlockPositionResolver> columnBlockPosition() {
        return simple(reader -> {
            Coord[] c = coords(reader, 2, true, false);
            return source -> {
                double[] p = resolve(c, source);
                int x = (int) Math.floor(p[0]);
                int z = (int) Math.floor(p[1]);
                return new ColumnBlockPosition() {
                    @Override
                    public int blockX() {
                        return x;
                    }

                    @Override
                    public int blockZ() {
                        return z;
                    }
                };
            };
        }, COORDS2, "0 0", "~ ~", "~1 ~-2", "~-1 ~2");
    }

    /** Paper ArgumentTypes finePosition. */
    public static ArgumentType<FinePositionResolver> finePosition(boolean center) {
        return simple(reader -> {
            Coord[] c = coords(reader, 3, false, center);
            return source -> {
                double[] p = resolve(c, source);
                return Position.fine(p[0], p[1], p[2]);
            };
        }, COORDS3, "0 0 0", "~ ~ ~", "^ ^ ^", "^1 ^ ^-5", "0.1 -0.5 .9", "~0.5 ~1 ~-5");
    }

    /** Paper ArgumentTypes columnFinePosition. */
    public static ArgumentType<ColumnFinePositionResolver> columnFinePosition(boolean center) {
        return simple(reader -> {
            Coord[] c = coords(reader, 2, false, center);
            return source -> {
                double[] p = resolve(c, source);
                return new ColumnFinePosition() {
                    @Override
                    public double x() {
                        return p[0];
                    }

                    @Override
                    public double z() {
                        return p[1];
                    }
                };
            };
        }, COORDS2, "0 0", "~ ~", "0.1 -0.5", "~1 ~-2");
    }

    /** Paper ArgumentTypes rotation. */
    public static ArgumentType<RotationResolver> rotation() {
        return simple(reader -> {
            int start = reader.getCursor();
            Coord yaw = coord(reader, false, false);
            if (!reader.canRead() || reader.peek() != ' ') {
                reader.setCursor(start);
                throw ROTATION_INCOMPLETE.createWithContext(reader);
            }
            reader.skip();
            Coord pitch = coord(reader, false, false);
            if (yaw.kind() == 2 || pitch.kind() == 2) {
                reader.setCursor(start);
                throw POS_MIXED.createWithContext(reader);
            }
            return source -> {
                Location at = source.getLocation();
                return Rotation.rotation((float) yaw.resolve(at.getYaw()), (float) pitch.resolve(at.getPitch()));
            };
        }, COORDS2, "0 0", "~ ~", "~-5 ~5");
    }

    /** Paper ArgumentTypes angle. */
    public static ArgumentType<AngleResolver> angle() {
        return simple(reader -> {
            if (!reader.canRead()) {
                throw ANGLE_INCOMPLETE.createWithContext(reader);
            }
            Coord c = coord(reader, false, false);
            if (c.kind() == 2 || Double.isNaN(c.value()) || Double.isInfinite(c.value())) {
                throw ANGLE_INVALID.createWithContext(reader);
            }
            return source -> {
                double value = c.resolve(source.getLocation().getYaw());
                return (float) (((value % 360) + 540) % 360 - 180);
            };
        }, List.of("~"), "0", "~", "~-5");
    }

    /** Paper ArgumentTypes axes. */
    public static ArgumentType<AxisSet> axes() {
        return simple(reader -> {
            int start = reader.getCursor();
            EnumSet<Axis> set = EnumSet.noneOf(Axis.class);
            while (reader.canRead() && reader.peek() != ' ') {
                char c = reader.read();
                Axis axis = switch (c) {
                    case 'x' -> Axis.X;
                    case 'y' -> Axis.Y;
                    case 'z' -> Axis.Z;
                    default -> null;
                };
                if (axis == null || !set.add(axis)) {
                    reader.setCursor(start);
                    throw SWIZZLE.createWithContext(reader);
                }
            }
            return new AxisSetImpl(set);
        }, List.of("xyz", "x"), "xyz", "x");
    }

    private static final class AxisSetImpl extends AbstractSet<Axis> implements AxisSet {
        private final Set<Axis> axes;

        AxisSetImpl(Set<Axis> axes) {
            this.axes = Set.copyOf(axes);
        }

        @Override
        public Iterator<Axis> iterator() {
            return axes.iterator();
        }

        @Override
        public int size() {
            return axes.size();
        }
    }

    // Game objects

    @SuppressWarnings("deprecation")
    private static List<String> materials(boolean blocks) {
        List<String> out = new ArrayList<>();
        for (Material m : Material.values()) {
            if (!m.isLegacy() && (blocks ? m.isBlock() : m.isItem())) {
                out.add(m.getKey().asString());
            }
        }
        return out;
    }

    /** Paper ArgumentTypes blockState. */
    public static ArgumentType<BlockState> blockState() {
        return new Simple<>(reader -> {
            int start = reader.getCursor();
            String text = readBalanced(reader);
            try {
                return Bukkit.createBlockData(text).createBlockState();
            } catch (IllegalArgumentException e) {
                reader.setCursor(start);
                throw BLOCK.createWithContext(reader, text);
            }
        }, () -> materials(true), List.of("stone", "minecraft:stone", "stone[foo=bar]"));
    }

    /** Paper ArgumentTypes blockInWorldPredicate. */
    public static ArgumentType<BlockInWorldPredicate> blockInWorldPredicate() {
        return new Simple<>(reader -> {
            int start = reader.getCursor();
            String text = readBalanced(reader);
            if (text.startsWith("#")) {
                NamespacedKey key = NamespacedKey.fromString(text.substring(1).split("[\\[{]", 2)[0]);
                Tag<Material> blocks = key == null ? null
                        : Bukkit.getTag(Tag.REGISTRY_BLOCKS, key, Material.class);
                if (blocks == null) {
                    reader.setCursor(start);
                    throw BLOCK.createWithContext(reader, text);
                }
                return (block, load) -> result(blocks.isTagged(block.getType()));
            }
            BlockData data;
            try {
                data = Bukkit.createBlockData(text);
            } catch (IllegalArgumentException e) {
                reader.setCursor(start);
                throw BLOCK.createWithContext(reader, text);
            }
            return (block, load) -> result(block.getBlockData().matches(data));
        }, () -> materials(true), List.of("stone", "minecraft:stone", "stone[foo=bar]", "#stone"));
    }

    private static BlockInWorldPredicate.Result result(boolean match) {
        return match ? BlockInWorldPredicate.Result.TRUE : BlockInWorldPredicate.Result.FALSE;
    }

    /** Paper ArgumentTypes itemStack. */
    public static ArgumentType<ItemStack> itemStack() {
        return new Simple<>(reader -> {
            int start = reader.getCursor();
            String text = readBalanced(reader);
            try {
                return Bukkit.getItemFactory().createItemStack(text);
            } catch (IllegalArgumentException e) {
                reader.setCursor(start);
                throw ITEM.createWithContext(reader, text);
            }
        }, () -> materials(false), List.of("stick", "minecraft:stick", "stick{foo=bar}"));
    }

    /** Paper ArgumentTypes itemStackPredicate. */
    public static ArgumentType<ItemStackPredicate> itemStackPredicate() {
        return new Simple<>(reader -> {
            int start = reader.getCursor();
            boolean tag = reader.canRead() && reader.peek() == '#';
            if (tag) {
                reader.skip();
            }
            NamespacedKey key = readKey(reader);
            readBalanced(reader);
            if (tag) {
                Tag<Material> items = Bukkit.getTag(Tag.REGISTRY_ITEMS, key, Material.class);
                if (items == null) {
                    reader.setCursor(start);
                    throw ITEM.createWithContext(reader, "#" + key);
                }
                return stack -> stack != null && items.isTagged(stack.getType());
            }
            Material material = Material.matchMaterial(key.asString());
            if (material == null || !material.isItem()) {
                reader.setCursor(start);
                throw ITEM.createWithContext(reader, key.asString());
            }
            return stack -> stack != null && stack.getType() == material;
        }, () -> materials(false), List.of("stick", "minecraft:stick", "#stick"));
    }

    /** Paper ArgumentTypes namedColor. */
    public static ArgumentType<NamedTextColor> namedColor() {
        return simple(reader -> {
            int start = reader.getCursor();
            String name = reader.readUnquotedString();
            NamedTextColor color = NamedTextColor.NAMES.value(name);
            if (color == null) {
                reader.setCursor(start);
                throw COLOR.createWithContext(reader, name);
            }
            return color;
        }, NamedTextColor.NAMES.keys(), "red", "green");
    }

    /** Paper ArgumentTypes hexColor. */
    public static ArgumentType<TextColor> hexColor() {
        return simple(reader -> {
            int start = reader.getCursor();
            String text = reader.readUnquotedString();
            TextColor color = text.length() == 6 ? TextColor.fromHexString("#" + text) : null;
            if (color == null) {
                reader.setCursor(start);
                throw HEX_COLOR.createWithContext(reader, text);
            }
            return color;
        }, List.of(), "F00", "FF0000");
    }

    /** Paper ArgumentTypes component. */
    public static ArgumentType<Component> component() {
        return simple(reader -> {
            int start = reader.getCursor();
            String text = readComponentText(reader);
            try {
                JsonElement json = JsonParser.parseString(text);
                return GsonComponentSerializer.gson().deserializeFromTree(json);
            } catch (JsonParseException | IllegalStateException e) {
                reader.setCursor(start);
                throw COMPONENT.createWithContext(reader, e.getMessage());
            }
        }, List.of(), "\"hello world\"", "\"\"", "{\"text\":\"hello world\"}", "[\"\"]");
    }

    /** Paper ArgumentTypes style. */
    public static ArgumentType<Style> style() {
        return simple(reader -> {
            int start = reader.getCursor();
            String text = readComponentText(reader);
            try {
                Style style = GsonComponentSerializer.gson().serializer().fromJson(text, Style.class);
                if (style == null) {
                    throw new JsonParseException("empty style");
                }
                return style;
            } catch (JsonParseException e) {
                reader.setCursor(start);
                throw STYLE.createWithContext(reader, e.getMessage());
            }
        }, List.of(), "{\"bold\": true}");
    }

    // Components may span spaces, so everything up to the end of the value is taken.
    private static String readComponentText(StringReader reader) {
        if (reader.canRead() && (reader.peek() == '"' || reader.peek() == '\'' || reader.peek() == '{'
                || reader.peek() == '[')) {
            return readBalanced(reader);
        }
        return reader.readUnquotedString();
    }

    /** Paper ArgumentTypes signedMessage. */
    public static ArgumentType<SignedMessageResolver> signedMessage() {
        return simple(reader -> {
            String content = reader.getRemaining();
            reader.setCursor(reader.getTotalLength());
            return new SignedMessageResolver() {
                @Override
                public String content() {
                    return content;
                }

                @Override
                public CompletableFuture<SignedMessage> resolveSignedMessage(String argumentName,
                        CommandContext<CommandSourceStack> context) {
                    return CompletableFuture.completedFuture(SignedArguments.resolve(argumentName, content,
                            context.getSource()));
                }
            };
        }, List.of(), "Hello world!", "foo", "@e", "Hello @p :)");
    }

    /** Paper ArgumentTypes scoreboardDisplaySlot. */
    public static ArgumentType<DisplaySlot> scoreboardDisplaySlot() {
        List<String> names = new ArrayList<>();
        for (DisplaySlot slot : DisplaySlot.values()) {
            names.add(slot.getId());
        }
        return simple(reader -> {
            int start = reader.getCursor();
            String name = reader.readUnquotedString();
            DisplaySlot slot = DisplaySlot.NAMES.value(name);
            if (slot == null) {
                reader.setCursor(start);
                throw SLOT.createWithContext(reader, name);
            }
            return slot;
        }, names, "sidebar", "foo.bar");
    }

    /** Paper ArgumentTypes namespacedKey. */
    public static ArgumentType<NamespacedKey> namespacedKey() {
        return simple(Arguments::readKey, List.of(), "foo", "foo:bar", "012");
    }

    /** Paper ArgumentTypes key. */
    public static ArgumentType<Key> key() {
        return simple(Arguments::readKey, List.of(), "foo", "foo:bar", "012");
    }

    private record IntRange(Range<Integer> range) implements IntegerRangeProvider {
    }

    private record DoubleRange(Range<Double> range) implements DoubleRangeProvider {
    }

    private static <T extends Comparable<T>> Range<T> range(@Nullable T min, @Nullable T max) {
        if (min == null && max == null) {
            return Range.all();
        }
        if (min == null) {
            return Range.atMost(max);
        }
        if (max == null) {
            return Range.atLeast(min);
        }
        return Range.closed(min, max);
    }

    /** Paper ArgumentTypes integerRange. */
    public static ArgumentType<IntegerRangeProvider> integerRange() {
        return simple(reader -> {
            double[] r = readRange(reader, true);
            return new IntRange(range(Double.isInfinite(r[0]) ? null : (int) r[0],
                    Double.isInfinite(r[1]) ? null : (int) r[1]));
        }, List.of(), "0..5", "0", "-5", "-100..", "..100");
    }

    /** Paper ArgumentTypes doubleRange. */
    public static ArgumentType<DoubleRangeProvider> doubleRange() {
        return simple(reader -> {
            double[] r = readRange(reader, false);
            return new DoubleRange(range(Double.isInfinite(r[0]) ? null : r[0],
                    Double.isInfinite(r[1]) ? null : r[1]));
        }, List.of(), "0..5.2", "0", "-5.4", "-100.76..", "..100");
    }

    /** Paper ArgumentTypes world. */
    public static ArgumentType<World> world() {
        return new Simple<>(reader -> {
            int start = reader.getCursor();
            NamespacedKey key = readKey(reader);
            World world = Bukkit.getWorld(key);
            if (world == null) {
                reader.setCursor(start);
                throw DIMENSION.createWithContext(reader, key.asString());
            }
            return world;
        }, () -> {
            List<String> out = new ArrayList<>();
            for (World w : Bukkit.getWorlds()) {
                out.add(w.getKey().asString());
            }
            return out;
        }, List.of("world", "nether"));
    }

    /** Paper ArgumentTypes gameMode. */
    public static ArgumentType<GameMode> gameMode() {
        return simple(reader -> {
            int start = reader.getCursor();
            String name = reader.readUnquotedString();
            GameMode mode = gameMode(name);
            if (mode == null) {
                reader.setCursor(start);
                throw GAME_MODE.createWithContext(reader, name);
            }
            return mode;
        }, List.of("survival", "creative", "adventure", "spectator"), "survival", "creative");
    }

    /** Paper ArgumentTypes heightMap. */
    public static ArgumentType<HeightMap> heightMap() {
        List<String> names = List.of("world_surface", "motion_blocking", "motion_blocking_no_leaves", "ocean_floor");
        return simple(reader -> {
            int start = reader.getCursor();
            String name = reader.readUnquotedString();
            if (!names.contains(name)) {
                reader.setCursor(start);
                throw ENUM.createWithContext(reader, name);
            }
            return HeightMap.valueOf(name.toUpperCase(Locale.ROOT));
        }, names, "world_surface", "motion_blocking");
    }

    /** Paper ArgumentTypes uuid. */
    public static ArgumentType<UUID> uuid() {
        return simple(reader -> {
            int start = reader.getCursor();
            while (reader.canRead() && (Character.digit(reader.peek(), 16) >= 0 || reader.peek() == '-')) {
                reader.skip();
            }
            String text = reader.getString().substring(start, reader.getCursor());
            try {
                return UUID.fromString(text);
            } catch (IllegalArgumentException e) {
                reader.setCursor(start);
                throw UUID_INVALID.createWithContext(reader);
            }
        }, List.of(), "dd12be42-52a9-4a91-a8a1-11c01849e498");
    }

    /** Paper ArgumentTypes objectiveCriteria. */
    public static ArgumentType<Criteria> objectiveCriteria() {
        return simple(reader -> {
            int start = reader.getCursor();
            while (reader.canRead() && reader.peek() != ' ') {
                reader.skip();
            }
            String name = reader.getString().substring(start, reader.getCursor());
            try {
                return Bukkit.getScoreboardCriteria(name);
            } catch (RuntimeException e) {
                reader.setCursor(start);
                throw CRITERIA.createWithContext(reader, name);
            }
        }, List.of("dummy", "trigger", "deathCount", "playerKillCount", "totalKillCount", "health", "food", "air",
                "armor", "xp", "level"), "foo", "foo.bar.baz", "minecraft:foo");
    }

    /** Paper ArgumentTypes entityAnchor. */
    public static ArgumentType<LookAnchor> entityAnchor() {
        return simple(reader -> {
            int start = reader.getCursor();
            String name = reader.readUnquotedString();
            return switch (name) {
                case "eyes" -> LookAnchor.EYES;
                case "feet" -> LookAnchor.FEET;
                default -> {
                    reader.setCursor(start);
                    throw ANCHOR.createWithContext(reader, name);
                }
            };
        }, List.of("eyes", "feet"), "eyes", "feet");
    }

    /** Paper ArgumentTypes time. */
    public static ArgumentType<Integer> time(int minTicks) {
        return simple(reader -> {
            float value = reader.readFloat();
            String unit = reader.readUnquotedString();
            int scale = switch (unit) {
                case "", "t" -> 1;
                case "s" -> 20;
                case "d" -> 24000;
                default -> throw TIME_UNIT.createWithContext(reader);
            };
            int ticks = Math.round(value * scale);
            if (ticks < minTicks) {
                throw TIME_LOW.createWithContext(reader, minTicks, ticks);
            }
            return ticks;
        }, List.of(), "0d", "0s", "0t", "0");
    }

    /** Paper ArgumentTypes templateMirror. */
    public static ArgumentType<Mirror> templateMirror() {
        return simple(reader -> {
            int start = reader.getCursor();
            String name = reader.readUnquotedString();
            return switch (name) {
                case "none" -> Mirror.NONE;
                case "left_right" -> Mirror.LEFT_RIGHT;
                case "front_back" -> Mirror.FRONT_BACK;
                default -> {
                    reader.setCursor(start);
                    throw ENUM.createWithContext(reader, name);
                }
            };
        }, List.of("none", "left_right", "front_back"), "none", "left_right");
    }

    /** Paper ArgumentTypes templateRotation. */
    public static ArgumentType<StructureRotation> templateRotation() {
        return simple(reader -> {
            int start = reader.getCursor();
            String name = reader.readUnquotedString();
            return switch (name) {
                case "none" -> StructureRotation.NONE;
                case "clockwise_90" -> StructureRotation.CLOCKWISE_90;
                case "180" -> StructureRotation.CLOCKWISE_180;
                case "counterclockwise_90" -> StructureRotation.COUNTERCLOCKWISE_90;
                default -> {
                    reader.setCursor(start);
                    throw ENUM.createWithContext(reader, name);
                }
            };
        }, List.of("none", "clockwise_90", "180", "counterclockwise_90"), "none", "clockwise_90");
    }

    @SuppressWarnings({"unchecked", "rawtypes"})
    private static Registry<Keyed> registry(RegistryKey<?> registryKey) {
        return RegistryAccess.registryAccess().getRegistry((RegistryKey) registryKey);
    }

    private static List<String> registryKeys(RegistryKey<?> registryKey) {
        List<String> out = new ArrayList<>();
        try {
            for (Object entry : registry(registryKey)) {
                if (entry instanceof Keyed keyed) {
                    out.add(keyed.getKey().asString());
                }
            }
        } catch (RuntimeException e) {
            // A registry Magnetite cannot list suggests nothing.
        }
        return out;
    }

    /** Paper ArgumentTypes resourceKey. */
    public static <T> ArgumentType<TypedKey<T>> resourceKey(RegistryKey<T> registryKey) {
        return new Simple<>(reader -> TypedKey.create(registryKey, readKey(reader)),
                () -> registryKeys(registryKey), List.of("foo", "foo:bar", "012"));
    }

    /** Paper ArgumentTypes resource. */
    public static <T> ArgumentType<T> resource(RegistryKey<T> registryKey) {
        return new Simple<>(reader -> {
            int start = reader.getCursor();
            NamespacedKey key = readKey(reader);
            @SuppressWarnings("unchecked")
            T value = (T) registry(registryKey).get(key);
            if (value == null) {
                reader.setCursor(start);
                throw RESOURCE.createWithContext(reader, key.asString(), registryKey.key().asString());
            }
            return value;
        }, () -> registryKeys(registryKey), List.of("foo", "foo:bar", "012"));
    }

    /** An argument type the client knows by its vanilla parser, so the command tree can send it. */
    public record Native<T>(ArgumentType<T> type, String parser, byte[] properties) implements ArgumentType<T> {

        @Override
        public T parse(StringReader reader) throws CommandSyntaxException {
            return type.parse(reader);
        }

        @Override
        public <S> T parse(StringReader reader, S source) throws CommandSyntaxException {
            return type.parse(reader, source);
        }

        @Override
        public <S> CompletableFuture<Suggestions> listSuggestions(CommandContext<S> context, SuggestionsBuilder builder) {
            return type.listSuggestions(context, builder);
        }

        @Override
        public Collection<String> getExamples() {
            return type.getExamples();
        }
    }

    /** Tags an argument type with the vanilla parser the client uses for it. */
    public static <T> ArgumentType<T> as(String parser, ArgumentType<T> type, byte... properties) {
        return new Native<>(type, parser, properties);
    }

    /** Writes a registry name as a network string, the property of the resource parsers. */
    public static byte[] registryProperty(RegistryKey<?> registryKey) {
        byte[] name = registryKey.key().asString().getBytes(StandardCharsets.UTF_8);
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        int n = name.length;
        while ((n & ~0x7F) != 0) {
            out.write((n & 0x7F) | 0x80);
            n >>>= 7;
        }
        out.write(n);
        out.write(name, 0, name.length);
        return out.toByteArray();
    }
}
