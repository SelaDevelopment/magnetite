package dev.magnetite.bridge.scoreboard;

import com.google.common.base.Preconditions;
import dev.magnetite.bridge.Abi;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.base.AbstractTeam;
import dev.magnetite.bridge.server.Text;
import java.util.ArrayList;
import java.util.Collection;
import java.util.EnumMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.Set;
import net.kyori.adventure.audience.Audience;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.format.NamedTextColor;
import net.kyori.adventure.text.format.TextColor;
import org.bukkit.Bukkit;
import org.bukkit.ChatColor;
import org.bukkit.OfflinePlayer;
import org.bukkit.entity.Entity;
import org.bukkit.entity.Player;
import org.bukkit.scoreboard.NameTagVisibility;
import org.bukkit.scoreboard.Scoreboard;
import org.jspecify.annotations.Nullable;

/** A team of a scoreboard. An entry belongs to at most one team per scoreboard. */
@SuppressWarnings({"deprecation", "removal"})
public final class MagnetiteTeam extends AbstractTeam {

    // Vanilla format ids are the index in this list.
    private static final List<NamedTextColor> FORMATS = List.of(NamedTextColor.BLACK, NamedTextColor.DARK_BLUE,
            NamedTextColor.DARK_GREEN, NamedTextColor.DARK_AQUA, NamedTextColor.DARK_RED, NamedTextColor.DARK_PURPLE,
            NamedTextColor.GOLD, NamedTextColor.GRAY, NamedTextColor.DARK_GRAY, NamedTextColor.BLUE,
            NamedTextColor.GREEN, NamedTextColor.AQUA, NamedTextColor.RED, NamedTextColor.LIGHT_PURPLE,
            NamedTextColor.YELLOW, NamedTextColor.WHITE);

    private final MagnetiteScoreboard board;
    private final String name;
    private final Set<String> entries = new LinkedHashSet<>();
    private final Map<Option, OptionStatus> options = new EnumMap<>(Option.class);
    private Component displayName;
    private Component prefix = Component.empty();
    private Component suffix = Component.empty();
    private @Nullable NamedTextColor color;
    private boolean friendlyFire = true;
    private boolean seeInvisibles = true;
    private boolean registered = true;

    MagnetiteTeam(MagnetiteScoreboard board, String name) {
        this.board = board;
        this.name = name;
        this.displayName = Component.text(name);
    }

    private void check() {
        board.sync();
        Preconditions.checkState(registered, "Unregistered scoreboard component");
    }

    String name() {
        return name;
    }

    // Caller holds the board lock.
    void writeAdd(Wire.Writer ops) {
        ops.i32(Abi.SB_TEAM_ADD).text(name);
        writeFields(ops);
        writeEntries(ops, entries);
    }

    /** Takes over the fields and members the server has. Caller holds the board lock. */
    void read(Wire.Reader in) {
        displayName = Text.fromJson(in.text());
        prefix = Text.fromJson(in.text());
        suffix = Text.fromJson(in.text());
        options.put(Option.NAME_TAG_VISIBILITY, status(in.i32()));
        options.put(Option.COLLISION_RULE, status(in.i32()));
        int format = in.i32();
        color = format < 0 ? null : FORMATS.get(format);
        int flags = in.i32();
        friendlyFire = (flags & 1) != 0;
        seeInvisibles = (flags & 2) != 0;
        options.put(Option.DEATH_MESSAGE_VISIBILITY, status(in.i32()));
        for (String entry : entries) {
            board.entryTeams.remove(entry, this);
        }
        entries.clear();
        for (int left = in.i32(); left > 0; left--) {
            String entry = in.text();
            entries.add(entry);
            board.entryTeams.put(entry, this);
        }
    }

    // The status of a vanilla id.
    private static OptionStatus status(int id) {
        return switch (id) {
            case 1 -> OptionStatus.NEVER;
            case 2 -> OptionStatus.FOR_OTHER_TEAMS;
            case 3 -> OptionStatus.FOR_OWN_TEAM;
            default -> OptionStatus.ALWAYS;
        };
    }

    // Display, prefix, suffix, name tags, collision, color, option bits and death messages.
    private void writeFields(Wire.Writer ops) {
        NamedTextColor current = color;
        ops.text(Text.toJson(displayName)).text(Text.toJson(prefix)).text(Text.toJson(suffix))
                .i32(statusId(options.getOrDefault(Option.NAME_TAG_VISIBILITY, OptionStatus.ALWAYS)))
                .i32(statusId(options.getOrDefault(Option.COLLISION_RULE, OptionStatus.ALWAYS)))
                .i32(current == null ? -1 : FORMATS.indexOf(current))
                .i32((friendlyFire ? 1 : 0) | (seeInvisibles ? 2 : 0))
                .i32(statusId(options.getOrDefault(Option.DEATH_MESSAGE_VISIBILITY, OptionStatus.ALWAYS)));
    }

    private static void writeEntries(Wire.Writer ops, Collection<String> list) {
        ops.i32(list.size());
        for (String entry : list) {
            ops.text(entry);
        }
    }

    // Vanilla ids, 0 always, 1 never, 2 other teams and 3 own team.
    private static int statusId(OptionStatus status) {
        return switch (status) {
            case NEVER -> 1;
            case FOR_OTHER_TEAMS -> 2;
            case FOR_OWN_TEAM -> 3;
            default -> 0;
        };
    }

    // Caller holds the board lock.
    private void sendUpdate() {
        board.send(ops -> {
            ops.i32(Abi.SB_TEAM_UPDATE).text(name);
            writeFields(ops);
        });
    }

    @Override
    public String getName() {
        check();
        return name;
    }

    @Override
    public Scoreboard getScoreboard() {
        return board;
    }

    @Override
    public void unregister() {
        synchronized (board.lock) {
            check();
            registered = false;
            board.teams.remove(name);
            for (String entry : entries) {
                board.entryTeams.remove(entry, this);
            }
            entries.clear();
            board.send(ops -> ops.i32(Abi.SB_TEAM_REMOVE).text(name));
        }
    }

    // Text

    @Override
    public Component displayName() {
        synchronized (board.lock) {
            check();
            return displayName;
        }
    }

    @Override
    public void displayName(@Nullable Component displayName) {
        synchronized (board.lock) {
            check();
            this.displayName = displayName == null ? Component.empty() : displayName;
            sendUpdate();
        }
    }

    @Override
    public String getDisplayName() {
        return Text.toLegacy(displayName());
    }

    @Override
    public void setDisplayName(String displayName) {
        displayName(Text.fromLegacy(displayName));
    }

    @Override
    public Component prefix() {
        synchronized (board.lock) {
            check();
            return prefix;
        }
    }

    @Override
    public void prefix(@Nullable Component prefix) {
        synchronized (board.lock) {
            check();
            this.prefix = prefix == null ? Component.empty() : prefix;
            sendUpdate();
        }
    }

    @Override
    public String getPrefix() {
        return Text.toLegacy(prefix());
    }

    @Override
    public void setPrefix(String prefix) {
        prefix(Text.fromLegacy(prefix));
    }

    @Override
    public Component suffix() {
        synchronized (board.lock) {
            check();
            return suffix;
        }
    }

    @Override
    public void suffix(@Nullable Component suffix) {
        synchronized (board.lock) {
            check();
            this.suffix = suffix == null ? Component.empty() : suffix;
            sendUpdate();
        }
    }

    @Override
    public String getSuffix() {
        return Text.toLegacy(suffix());
    }

    @Override
    public void setSuffix(String suffix) {
        suffix(Text.fromLegacy(suffix));
    }

    @Override
    public boolean hasColor() {
        synchronized (board.lock) {
            check();
            return color != null;
        }
    }

    @Override
    public TextColor color() {
        synchronized (board.lock) {
            check();
            if (color == null) {
                throw new IllegalStateException("Team does not have a color!");
            }
            return color;
        }
    }

    @Override
    public void color(@Nullable NamedTextColor color) {
        synchronized (board.lock) {
            check();
            this.color = color;
            sendUpdate();
        }
    }

    @Override
    public ChatColor getColor() {
        synchronized (board.lock) {
            check();
            NamedTextColor current = color;
            if (current == null) {
                return ChatColor.RESET;
            }
            for (ChatColor chat : ChatColor.values()) {
                if (chat.isColor() && chat.asBungee().getColor().getRGB() == (0xFF000000 | current.value())) {
                    return chat;
                }
            }
            return ChatColor.RESET;
        }
    }

    @Override
    public void setColor(ChatColor color) {
        Preconditions.checkArgument(color != null, "Color cannot be null");
        Preconditions.checkArgument(!color.isFormat(), "Color must be a color not a format");
        if (!color.isColor()) {
            color(null);
            return;
        }
        int rgb = color.asBungee().getColor().getRGB() & 0xFFFFFF;
        color(NamedTextColor.namedColor(rgb));
    }

    // Options

    @Override
    public boolean allowFriendlyFire() {
        synchronized (board.lock) {
            check();
            return friendlyFire;
        }
    }

    @Override
    public void setAllowFriendlyFire(boolean enabled) {
        synchronized (board.lock) {
            check();
            friendlyFire = enabled;
            sendUpdate();
        }
    }

    @Override
    public boolean canSeeFriendlyInvisibles() {
        synchronized (board.lock) {
            check();
            return seeInvisibles;
        }
    }

    @Override
    public void setCanSeeFriendlyInvisibles(boolean enabled) {
        synchronized (board.lock) {
            check();
            seeInvisibles = enabled;
            sendUpdate();
        }
    }

    @Override
    public NameTagVisibility getNameTagVisibility() {
        return switch (getOption(Option.NAME_TAG_VISIBILITY)) {
            case NEVER -> NameTagVisibility.NEVER;
            case FOR_OTHER_TEAMS -> NameTagVisibility.HIDE_FOR_OTHER_TEAMS;
            case FOR_OWN_TEAM -> NameTagVisibility.HIDE_FOR_OWN_TEAM;
            default -> NameTagVisibility.ALWAYS;
        };
    }

    @Override
    public void setNameTagVisibility(NameTagVisibility visibility) {
        setOption(Option.NAME_TAG_VISIBILITY, switch (visibility) {
            case NEVER -> OptionStatus.NEVER;
            case HIDE_FOR_OTHER_TEAMS -> OptionStatus.FOR_OTHER_TEAMS;
            case HIDE_FOR_OWN_TEAM -> OptionStatus.FOR_OWN_TEAM;
            default -> OptionStatus.ALWAYS;
        });
    }

    @Override
    public OptionStatus getOption(Option option) {
        synchronized (board.lock) {
            check();
            return options.getOrDefault(option, OptionStatus.ALWAYS);
        }
    }

    @Override
    public void setOption(Option option, OptionStatus status) {
        synchronized (board.lock) {
            check();
            options.put(option, status);
            sendUpdate();
        }
    }

    // Entries

    @Override
    public Set<String> getEntries() {
        synchronized (board.lock) {
            check();
            return new LinkedHashSet<>(entries);
        }
    }

    @Override
    public Set<OfflinePlayer> getPlayers() {
        Set<OfflinePlayer> out = new LinkedHashSet<>();
        for (String entry : getEntries()) {
            out.add(Bukkit.getOfflinePlayer(entry));
        }
        return out;
    }

    @Override
    public int getSize() {
        synchronized (board.lock) {
            check();
            return entries.size();
        }
    }

    @Override
    public void addEntry(String entry) {
        Preconditions.checkArgument(entry != null, "Entry cannot be null");
        synchronized (board.lock) {
            check();
            MagnetiteTeam previous = board.entryTeams.put(entry, this);
            if (previous != null && previous != this) {
                previous.entries.remove(entry);
                board.send(ops -> {
                    ops.i32(Abi.SB_TEAM_LEAVE).text(previous.name);
                    writeEntries(ops, List.of(entry));
                });
            }
            if (entries.add(entry)) {
                board.send(ops -> {
                    ops.i32(Abi.SB_TEAM_JOIN).text(name);
                    writeEntries(ops, List.of(entry));
                });
            }
        }
    }

    @Override
    public void addEntries(Collection<String> newEntries) {
        for (String entry : newEntries) {
            addEntry(entry);
        }
    }

    @Override
    public boolean removeEntry(String entry) {
        synchronized (board.lock) {
            check();
            if (!entries.remove(entry)) {
                return false;
            }
            board.entryTeams.remove(entry, this);
            board.send(ops -> {
                ops.i32(Abi.SB_TEAM_LEAVE).text(name);
                writeEntries(ops, List.of(entry));
            });
            return true;
        }
    }

    @Override
    public boolean removeEntries(Collection<String> oldEntries) {
        boolean changed = false;
        for (String entry : oldEntries) {
            changed |= removeEntry(entry);
        }
        return changed;
    }

    @Override
    public boolean hasEntry(String entry) {
        synchronized (board.lock) {
            check();
            return entries.contains(entry);
        }
    }

    @Override
    public void addPlayer(OfflinePlayer player) {
        addEntry(Objects.requireNonNullElse(player.getName(), player.getUniqueId().toString()));
    }

    @Override
    public boolean removePlayer(OfflinePlayer player) {
        return removeEntry(Objects.requireNonNullElse(player.getName(), player.getUniqueId().toString()));
    }

    @Override
    public boolean hasPlayer(OfflinePlayer player) {
        return hasEntry(Objects.requireNonNullElse(player.getName(), player.getUniqueId().toString()));
    }

    @Override
    public void addEntity(Entity entity) {
        addEntry(MagnetiteScoreboard.entryOf(entity));
    }

    @Override
    public void addEntities(Collection<Entity> entities) {
        for (Entity entity : entities) {
            addEntity(entity);
        }
    }

    @Override
    public boolean removeEntity(Entity entity) {
        return removeEntry(MagnetiteScoreboard.entryOf(entity));
    }

    @Override
    public boolean removeEntities(Collection<Entity> entities) {
        boolean changed = false;
        for (Entity entity : entities) {
            changed |= removeEntity(entity);
        }
        return changed;
    }

    @Override
    public boolean hasEntity(Entity entity) {
        return hasEntry(MagnetiteScoreboard.entryOf(entity));
    }

    @Override
    public Iterable<? extends Audience> audiences() {
        List<Audience> out = new ArrayList<>();
        for (String entry : getEntries()) {
            Player player = Bukkit.getPlayerExact(entry);
            if (player != null) {
                out.add(player);
            }
        }
        return out;
    }

    @Override
    public String toString() {
        return "MagnetiteTeam{name=" + name + "}";
    }
}
