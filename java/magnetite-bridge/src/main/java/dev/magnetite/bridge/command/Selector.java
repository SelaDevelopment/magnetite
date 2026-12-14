package dev.magnetite.bridge.command;

import com.mojang.brigadier.StringReader;
import com.mojang.brigadier.exceptions.CommandSyntaxException;
import com.mojang.brigadier.exceptions.DynamicCommandExceptionType;
import com.mojang.brigadier.exceptions.SimpleCommandExceptionType;
import java.util.ArrayList;
import java.util.Collections;
import java.util.Comparator;
import java.util.List;
import java.util.Locale;
import java.util.UUID;
import java.util.concurrent.ThreadLocalRandom;
import java.util.function.Predicate;
import net.kyori.adventure.text.Component;
import org.bukkit.Bukkit;
import org.bukkit.GameMode;
import org.bukkit.Location;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.World;
import org.bukkit.command.CommandSender;
import org.bukkit.entity.Entity;
import org.bukkit.entity.EntityType;
import org.bukkit.entity.Player;
import org.bukkit.scoreboard.Team;
import org.jspecify.annotations.Nullable;

/** A parsed entity selector, a player name or an entity UUID. */
public final class Selector {

    static final SimpleCommandExceptionType INVALID = simple("argument.entity.invalid");
    static final DynamicCommandExceptionType UNKNOWN_KIND = dynamic("argument.entity.selector.unknown");
    static final SimpleCommandExceptionType NOT_ALLOWED = simple("argument.entity.selector.not_allowed");
    static final SimpleCommandExceptionType MISSING = simple("argument.entity.selector.missing");
    static final SimpleCommandExceptionType UNTERMINATED = simple("argument.entity.options.unterminated");
    static final DynamicCommandExceptionType VALUELESS = dynamic("argument.entity.options.valueless");
    static final DynamicCommandExceptionType UNKNOWN_OPTION = dynamic("argument.entity.options.unknown");
    static final SimpleCommandExceptionType LIMIT_LOW = simple("argument.entity.options.limit.toosmall");
    static final DynamicCommandExceptionType SORT = dynamic("argument.entity.options.sort.irreversible");
    static final DynamicCommandExceptionType MODE = dynamic("argument.entity.options.mode.invalid");
    static final DynamicCommandExceptionType TYPE = dynamic("argument.entity.options.type.invalid");
    static final SimpleCommandExceptionType DISTANCE_NEGATIVE = simple("argument.entity.options.distance.negative");
    static final SimpleCommandExceptionType LEVEL_NEGATIVE = simple("argument.entity.options.level.negative");
    static final SimpleCommandExceptionType TOO_MANY_ENTITIES = simple("argument.entity.toomany");
    static final SimpleCommandExceptionType TOO_MANY_PLAYERS = simple("argument.player.toomany");
    static final SimpleCommandExceptionType ONLY_PLAYERS = simple("argument.player.entities");
    static final SimpleCommandExceptionType NO_ENTITIES = simple("argument.entity.notfound.entity");
    static final SimpleCommandExceptionType NO_PLAYERS = simple("argument.entity.notfound.player");

    private @Nullable String playerName;
    private @Nullable UUID uuid;
    private boolean usesSelector;
    private boolean self;
    private boolean includesEntities = true;
    private int limit = Integer.MAX_VALUE;
    private String sort = "arbitrary";
    private boolean worldLimited;
    private @Nullable Double x;
    private @Nullable Double y;
    private @Nullable Double z;
    private @Nullable Double dx;
    private @Nullable Double dy;
    private @Nullable Double dz;
    private double @Nullable [] distance;
    private @Nullable EntityType type;
    private final List<Predicate<Entity>> filters = new ArrayList<>();

    private Selector() {
    }

    private static SimpleCommandExceptionType simple(String key) {
        return new SimpleCommandExceptionType(new ComponentMessages.ComponentMessage(Component.translatable(key)));
    }

    private static DynamicCommandExceptionType dynamic(String key) {
        return new DynamicCommandExceptionType(value -> new ComponentMessages.ComponentMessage(
                Component.translatable(key, Component.text(String.valueOf(value)))));
    }

    /** Parses a selector, name or UUID. */
    public static Selector parse(StringReader reader) throws CommandSyntaxException {
        Selector s = new Selector();
        if (reader.canRead() && reader.peek() == '@') {
            s.usesSelector = true;
            reader.skip();
            if (!reader.canRead()) {
                throw MISSING.createWithContext(reader);
            }
            int start = reader.getCursor();
            char kind = reader.read();
            switch (kind) {
                case 'p' -> s.single("nearest", false);
                case 'a' -> s.includesEntities = false;
                case 'r' -> s.single("random", false);
                case 's' -> {
                    s.limit = 1;
                    s.self = true;
                }
                case 'e' -> s.filters.add(Entity::isValid);
                case 'n' -> s.single("nearest", true);
                default -> {
                    reader.setCursor(start);
                    throw UNKNOWN_KIND.createWithContext(reader, "@" + kind);
                }
            }
            if (!s.includesEntities) {
                s.type = EntityType.PLAYER;
            }
            if (reader.canRead() && reader.peek() == '[') {
                reader.skip();
                s.options(reader);
            }
        } else {
            s.nameOrUuid(reader);
        }
        return s;
    }

    private void single(String order, boolean entities) {
        limit = 1;
        sort = order;
        includesEntities = entities;
    }

    private void nameOrUuid(StringReader reader) throws CommandSyntaxException {
        int start = reader.getCursor();
        String input = reader.readString();
        try {
            uuid = UUID.fromString(input);
            includesEntities = true;
        } catch (IllegalArgumentException e) {
            if (input.isEmpty() || input.length() > 16) {
                reader.setCursor(start);
                throw INVALID.createWithContext(reader);
            }
            includesEntities = false;
            playerName = input;
        }
        limit = 1;
    }

    private void options(StringReader reader) throws CommandSyntaxException {
        reader.skipWhitespace();
        while (reader.canRead() && reader.peek() != ']') {
            reader.skipWhitespace();
            int start = reader.getCursor();
            String key = reader.readString();
            reader.skipWhitespace();
            if (!reader.canRead() || reader.peek() != '=') {
                reader.setCursor(start);
                throw VALUELESS.createWithContext(reader, key);
            }
            reader.skip();
            reader.skipWhitespace();
            option(reader, key, start);
            reader.skipWhitespace();
            if (reader.canRead()) {
                if (reader.peek() == ',') {
                    reader.skip();
                    continue;
                }
                if (reader.peek() != ']') {
                    throw UNTERMINATED.createWithContext(reader);
                }
            }
        }
        if (!reader.canRead()) {
            throw UNTERMINATED.createWithContext(reader);
        }
        reader.skip();
    }

    private void option(StringReader reader, String key, int start) throws CommandSyntaxException {
        switch (key) {
            case "limit" -> {
                int at = reader.getCursor();
                int value = reader.readInt();
                if (value < 1) {
                    reader.setCursor(at);
                    throw LIMIT_LOW.createWithContext(reader);
                }
                limit = value;
            }
            case "sort" -> {
                int at = reader.getCursor();
                String value = reader.readUnquotedString();
                if (!List.of("nearest", "furthest", "random", "arbitrary").contains(value)) {
                    reader.setCursor(at);
                    throw SORT.createWithContext(reader, value);
                }
                sort = value;
            }
            case "distance" -> {
                int at = reader.getCursor();
                double[] range = Arguments.readRange(reader, false);
                if (range[0] < 0) {
                    reader.setCursor(at);
                    throw DISTANCE_NEGATIVE.createWithContext(reader);
                }
                distance = range;
                worldLimited = true;
            }
            case "level" -> {
                int at = reader.getCursor();
                double[] range = Arguments.readRange(reader, true);
                if (range[0] < 0) {
                    reader.setCursor(at);
                    throw LEVEL_NEGATIVE.createWithContext(reader);
                }
                includesEntities = false;
                filters.add(e -> e instanceof Player p && p.getLevel() >= range[0] && p.getLevel() <= range[1]);
            }
            case "x" -> x = position(reader.readDouble());
            case "y" -> y = position(reader.readDouble());
            case "z" -> z = position(reader.readDouble());
            case "dx" -> dx = position(reader.readDouble());
            case "dy" -> dy = position(reader.readDouble());
            case "dz" -> dz = position(reader.readDouble());
            case "x_rotation" -> {
                double[] range = Arguments.readRange(reader, false);
                filters.add(e -> inAngle(e.getLocation().getPitch(), range));
            }
            case "y_rotation" -> {
                double[] range = Arguments.readRange(reader, false);
                filters.add(e -> inAngle(e.getLocation().getYaw(), range));
            }
            case "gamemode" -> {
                boolean not = negate(reader);
                int at = reader.getCursor();
                String value = reader.readUnquotedString();
                GameMode mode = Arguments.gameMode(value);
                if (mode == null) {
                    reader.setCursor(at);
                    throw MODE.createWithContext(reader, value);
                }
                includesEntities = false;
                filters.add(e -> e instanceof Player p && (p.getGameMode() == mode) != not);
            }
            case "name" -> {
                boolean not = negate(reader);
                String value = reader.readString();
                filters.add(e -> value.equals(e.getName()) != not);
            }
            case "type" -> {
                boolean not = negate(reader);
                int at = reader.getCursor();
                String value = Arguments.readKeyText(reader);
                NamespacedKey id = NamespacedKey.fromString(value);
                EntityType found = id == null ? null : Registry.ENTITY_TYPE.get(id);
                if (found == null) {
                    reader.setCursor(at);
                    throw TYPE.createWithContext(reader, value);
                }
                if (!not) {
                    type = found;
                    if (found != EntityType.PLAYER) {
                        includesEntities = true;
                    }
                }
                filters.add(e -> (e.getType() == found) != not);
            }
            case "tag" -> {
                boolean not = negate(reader);
                String value = reader.readUnquotedString();
                filters.add(e -> (value.isEmpty() ? e.getScoreboardTags().isEmpty()
                        : e.getScoreboardTags().contains(value)) != not);
            }
            case "team" -> {
                boolean not = negate(reader);
                String value = reader.readUnquotedString();
                filters.add(e -> {
                    Team team = Bukkit.getScoreboardManager().getMainScoreboard().getEntityTeam(e);
                    boolean match = value.isEmpty() ? team == null : team != null && team.getName().equals(value);
                    return match != not;
                });
            }
            default -> {
                reader.setCursor(start);
                throw UNKNOWN_OPTION.createWithContext(reader, key);
            }
        }
    }

    private double position(double value) {
        worldLimited = true;
        return value;
    }

    private static boolean negate(StringReader reader) {
        reader.skipWhitespace();
        if (reader.canRead() && reader.peek() == '!') {
            reader.skip();
            reader.skipWhitespace();
            return true;
        }
        return false;
    }

    private static boolean inAngle(float angle, double[] range) {
        double wrapped = ((angle % 360) + 540) % 360 - 180;
        return wrapped >= range[0] && wrapped <= range[1];
    }

    /** Tells whether the selector may match more than one entity. */
    public boolean many() {
        return limit > 1;
    }

    /** Tells whether only players can match. */
    public boolean playersOnly() {
        return !includesEntities || type == EntityType.PLAYER;
    }

    /** Finds the matching entities for a sender, players included. */
    public List<Entity> find(CommandSender sender, Location origin, @Nullable Entity executor)
            throws CommandSyntaxException {
        return find(sender, origin, executor, false);
    }

    /** Finds the matching entities, where bypassing permissions lets a selector through without the permission. */
    public List<Entity> find(CommandSender sender, Location origin, @Nullable Entity executor,
            boolean bypassPermissions) throws CommandSyntaxException {
        if (usesSelector && !bypassPermissions && !sender.hasPermission("minecraft.command.selector")) {
            throw NOT_ALLOWED.create();
        }
        if (playerName != null) {
            Player p = Bukkit.getPlayerExact(playerName);
            return p == null ? List.of() : List.of(p);
        }
        if (uuid != null) {
            Entity e = Bukkit.getEntity(uuid);
            return e == null ? List.of() : List.of(e);
        }
        if (self) {
            return executor != null && matches(executor, origin) ? List.of(executor) : List.of();
        }
        List<Entity> found = new ArrayList<>();
        if (playersOnly()) {
            for (Player p : Bukkit.getOnlinePlayers()) {
                if (matches(p, origin)) {
                    found.add(p);
                }
            }
        } else {
            for (World world : Bukkit.getWorlds()) {
                if (worldLimited && origin.getWorld() != null && world != origin.getWorld()) {
                    continue;
                }
                for (Entity e : world.getEntities()) {
                    if (matches(e, origin)) {
                        found.add(e);
                    }
                }
            }
        }
        sort(found, origin);
        return found.size() > limit ? List.copyOf(found.subList(0, limit)) : found;
    }

    private boolean matches(Entity e, Location origin) {
        if (type != null && e.getType() != type) {
            return false;
        }
        Location at = e.getLocation();
        if (worldLimited && origin.getWorld() != null && at.getWorld() != origin.getWorld()) {
            return false;
        }
        double ox = x != null ? x : origin.getX();
        double oy = y != null ? y : origin.getY();
        double oz = z != null ? z : origin.getZ();
        if (dx != null || dy != null || dz != null) {
            double ddx = dx == null ? 0 : dx;
            double ddy = dy == null ? 0 : dy;
            double ddz = dz == null ? 0 : dz;
            double w = e.getWidth() / 2;
            double minX = Math.min(ox, ox + ddx);
            double maxX = Math.max(ox, ox + ddx) + 1;
            double minY = Math.min(oy, oy + ddy);
            double maxY = Math.max(oy, oy + ddy) + 1;
            double minZ = Math.min(oz, oz + ddz);
            double maxZ = Math.max(oz, oz + ddz) + 1;
            if (at.getX() + w <= minX || at.getX() - w >= maxX || at.getY() + e.getHeight() <= minY
                    || at.getY() >= maxY || at.getZ() + w <= minZ || at.getZ() - w >= maxZ) {
                return false;
            }
        }
        if (distance != null) {
            double d = Math.sqrt(square(at.getX() - ox) + square(at.getY() - oy) + square(at.getZ() - oz));
            if (d < distance[0] || d > distance[1]) {
                return false;
            }
        }
        for (Predicate<Entity> f : filters) {
            if (!f.test(e)) {
                return false;
            }
        }
        return true;
    }

    private static double square(double v) {
        return v * v;
    }

    private void sort(List<Entity> found, Location origin) {
        double ox = x != null ? x : origin.getX();
        double oy = y != null ? y : origin.getY();
        double oz = z != null ? z : origin.getZ();
        Comparator<Entity> near = Comparator.comparingDouble(e -> {
            Location l = e.getLocation();
            return square(l.getX() - ox) + square(l.getY() - oy) + square(l.getZ() - oz);
        });
        switch (sort.toLowerCase(Locale.ROOT)) {
            case "nearest" -> found.sort(near);
            case "furthest" -> found.sort(near.reversed());
            case "random" -> Collections.shuffle(found, ThreadLocalRandom.current());
            default -> {
                // Arbitrary keeps the list order.
            }
        }
    }
}
