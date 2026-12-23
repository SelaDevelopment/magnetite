package dev.magnetite.bridge.scoreboard;

import com.google.common.base.Preconditions;
import dev.magnetite.bridge.Abi;
import dev.magnetite.bridge.Native;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.base.AbstractScoreboard;
import java.util.EnumMap;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.Map;
import java.util.Objects;
import java.util.Set;
import java.util.function.Consumer;
import net.kyori.adventure.text.Component;
import org.bukkit.Bukkit;
import org.bukkit.OfflinePlayer;
import org.bukkit.craftbukkit.scoreboard.CraftCriteria;
import org.bukkit.entity.Entity;
import org.bukkit.entity.Player;
import org.bukkit.scoreboard.Criteria;
import org.bukkit.scoreboard.DisplaySlot;
import org.bukkit.scoreboard.Objective;
import org.bukkit.scoreboard.RenderType;
import org.bukkit.scoreboard.Score;
import org.bukkit.scoreboard.Team;
import org.jspecify.annotations.Nullable;

/** A scoreboard held in Java. The main one is a copy of the scoreboard of the server. */
@SuppressWarnings({"deprecation", "removal"})
public final class MagnetiteScoreboard extends AbstractScoreboard {

    private static final DisplaySlot[] SLOTS = DisplaySlot.values();

    final Object lock = new Object();
    final Map<String, MagnetiteObjective> objectives = new LinkedHashMap<>();
    final Map<String, MagnetiteTeam> teams = new LinkedHashMap<>();
    final Map<String, MagnetiteTeam> entryTeams = new LinkedHashMap<>();
    final Map<DisplaySlot, MagnetiteObjective> slots = new EnumMap<>(DisplaySlot.class);
    private final boolean main;
    // Entity ids of the players viewing this board.
    private final Set<Integer> viewers = new LinkedHashSet<>();
    // True while changes of the server land in this copy.
    private boolean reading;

    MagnetiteScoreboard(boolean main) {
        this.main = main;
    }

    /** Shows this board to a player and sends its whole state. */
    public void show(int player) {
        if (main) {
            MagnetiteScoreboardManager.view(player, true);
            return;
        }
        synchronized (lock) {
            if (!viewers.add(player)) {
                return;
            }
            Wire.Writer ops = new Wire.Writer();
            for (MagnetiteTeam team : teams.values()) {
                team.writeAdd(ops);
            }
            for (MagnetiteObjective objective : new LinkedHashSet<>(slots.values())) {
                start(ops, objective);
            }
            if (!ops.isEmpty()) {
                Native.scoreboardOps(player, ops.toBytes());
            }
        }
    }

    /** Stops showing this board to a player. */
    public void hide(int player, boolean clear) {
        if (main) {
            if (clear) {
                MagnetiteScoreboardManager.view(player, false);
            }
            return;
        }
        synchronized (lock) {
            if (!viewers.remove(player) || !clear) {
                return;
            }
            Wire.Writer ops = new Wire.Writer();
            for (MagnetiteObjective objective : new LinkedHashSet<>(slots.values())) {
                ops.i32(Abi.SB_OBJECTIVE_REMOVE).text(objective.name());
            }
            for (MagnetiteTeam team : teams.values()) {
                ops.i32(Abi.SB_TEAM_REMOVE).text(team.name());
            }
            if (!ops.isEmpty()) {
                Native.scoreboardOps(player, ops.toBytes());
            }
        }
    }

    // Sends one change to the server or to every viewer. Callers hold the lock.
    void send(Consumer<Wire.Writer> change) {
        if (reading || !main && viewers.isEmpty()) {
            return;
        }
        Wire.Writer ops = new Wire.Writer();
        change.accept(ops);
        byte[] bytes = ops.toBytes();
        if (main) {
            MagnetiteScoreboardManager.write(bytes);
            return;
        }
        for (int player : viewers) {
            Native.scoreboardOps(player, bytes);
        }
    }

    // Sends one change of an objective that clients only know while a slot shows it.
    void sendFor(MagnetiteObjective objective, Consumer<Wire.Writer> change) {
        if (main || shown(objective)) {
            send(change);
        }
    }

    private boolean shown(MagnetiteObjective objective) {
        return slots.containsValue(objective);
    }

    private void start(Wire.Writer ops, MagnetiteObjective objective) {
        objective.writeAdd(ops);
        for (Map.Entry<DisplaySlot, MagnetiteObjective> slot : slots.entrySet()) {
            if (slot.getValue() == objective) {
                writeDisplay(ops, slot.getKey(), objective.name());
            }
        }
        objective.writeScores(ops);
    }

    // Puts an objective into a slot or clears the slot. Callers hold the lock.
    void display(DisplaySlot slot, @Nullable MagnetiteObjective next) {
        boolean known = next != null && shown(next);
        MagnetiteObjective old = next == null ? slots.remove(slot) : slots.put(slot, next);
        String name = next == null ? "" : next.name();
        if (main) {
            send(ops -> writeDisplay(ops, slot, name));
            return;
        }
        send(ops -> {
            if (old != null && old != next) {
                if (shown(old)) {
                    writeDisplay(ops, slot, name);
                } else {
                    ops.i32(Abi.SB_OBJECTIVE_REMOVE).text(old.name());
                }
            }
            if (known) {
                writeDisplay(ops, slot, name);
            } else if (next != null) {
                start(ops, next);
            }
        });
    }

    // Changes of the game

    /** Takes over what changed on the scoreboard of the server. */
    void sync() {
        if (!main || !Bukkit.isPrimaryThread()) {
            return;
        }
        synchronized (lock) {
            if (reading) {
                return;
            }
            reading = true;
            try {
                Wire.Reader in = MagnetiteScoreboardManager.news();
                while (in.hasMore()) {
                    read(in);
                }
            } finally {
                reading = false;
            }
        }
    }

    private void read(Wire.Reader in) {
        int op = in.i32();
        String name = op == Abi.SB_DISPLAY ? "" : in.text();
        switch (op) {
            case Abi.SB_OBJECTIVE_ADD -> {
                MagnetiteObjective known = objectives.get(name);
                MagnetiteObjective.Look look = MagnetiteObjective.Look.read(in);
                if (known != null && known.criteria().getName().equals(look.criteria())) {
                    known.look(look);
                } else {
                    if (known != null) {
                        known.unregister();
                    }
                    objectives.put(name, new MagnetiteObjective(this, name, look));
                }
            }
            case Abi.SB_OBJECTIVE_REMOVE -> {
                MagnetiteObjective gone = objectives.get(name);
                if (gone != null) {
                    gone.unregister();
                }
            }
            case Abi.SB_DISPLAY -> {
                int slot = in.i32();
                MagnetiteObjective next = objectives.get(in.text());
                if (slot >= 0 && slot < SLOTS.length) {
                    display(SLOTS[slot], next);
                }
            }
            case Abi.SB_SCORE_SET -> {
                MagnetiteObjective objective = objectives.get(in.text());
                MagnetiteObjective.Value value = MagnetiteObjective.Value.read(in);
                if (objective != null) {
                    objective.scores.put(name, value);
                }
            }
            case Abi.SB_SCORE_RESET -> {
                MagnetiteObjective objective = objectives.get(in.text());
                if (objective != null) {
                    objective.scores.remove(name);
                }
            }
            case Abi.SB_TEAM_ADD -> teams.computeIfAbsent(name, n -> new MagnetiteTeam(this, n)).read(in);
            case Abi.SB_TEAM_REMOVE -> {
                MagnetiteTeam gone = teams.get(name);
                if (gone != null) {
                    gone.unregister();
                }
            }
            case Abi.SB_CRITERIA -> {
                String holder = in.text();
                boolean set = in.i32() != 0;
                int value = in.i32();
                for (MagnetiteScoreboard board : MagnetiteScoreboardManager.following()) {
                    board.follow(name, holder, set, value);
                }
            }
            default -> throw new IllegalStateException("Unknown scoreboard record " + op);
        }
    }

    // Moves the objectives of one criteria to a new value.
    private void follow(String criteria, String holder, boolean set, int value) {
        synchronized (lock) {
            for (MagnetiteObjective objective : objectives.values()) {
                if (objective.criteria().getName().equals(criteria)) {
                    objective.change(holder, v -> v.number = set ? value : v.number + value);
                }
            }
        }
    }

    // Slot ids follow the DisplaySlot order.
    static void writeDisplay(Wire.Writer ops, DisplaySlot slot, String objective) {
        ops.i32(Abi.SB_DISPLAY).i32(slot.ordinal()).text(objective);
    }

    static String entryOf(Entity entity) {
        Preconditions.checkArgument(entity != null, "Entity cannot be null");
        return entity instanceof Player player ? player.getName() : entity.getUniqueId().toString();
    }

    // Objectives

    @Override
    public Objective registerNewObjective(String name, String criteria, @Nullable String displayName,
            RenderType renderType) {
        return registerNewObjective(name, CraftCriteria.of(criteria),
                displayName == null ? null : Component.text(displayName), renderType);
    }

    @Override
    public Objective registerNewObjective(String name, String criteria, @Nullable Component displayName,
            RenderType renderType) {
        return registerNewObjective(name, CraftCriteria.of(criteria), displayName, renderType);
    }

    @Override
    public Objective registerNewObjective(String name, Criteria criteria, @Nullable Component displayName,
            RenderType renderType) {
        Preconditions.checkArgument(name != null, "Objective name cannot be null");
        Preconditions.checkArgument(criteria != null, "Criteria cannot be null");
        Preconditions.checkArgument(renderType != null, "RenderType cannot be null");
        Preconditions.checkArgument(name.length() <= Short.MAX_VALUE,
                "The name '%s' is longer than the limit of 32767 characters (%s)", name, name.length());
        MagnetiteObjective objective;
        synchronized (lock) {
            sync();
            Preconditions.checkArgument(!objectives.containsKey(name), "An objective of name '%s' already exists",
                    name);
            objective = new MagnetiteObjective(this, name, new MagnetiteObjective.Look(
                    displayName == null ? Component.text(name) : displayName, renderType, null, criteria.getName(),
                    true));
            objectives.put(name, objective);
            if (main) {
                send(objective::writeAdd);
            }
        }
        if (!main && criteria != Criteria.DUMMY && criteria != Criteria.TRIGGER) {
            MagnetiteScoreboardManager.follow(this, criteria.getName());
        }
        return objective;
    }

    @Override
    public @Nullable Objective getObjective(String name) {
        Preconditions.checkArgument(name != null, "Objective name cannot be null");
        synchronized (lock) {
            sync();
            return objectives.get(name);
        }
    }

    @Override
    public @Nullable Objective getObjective(DisplaySlot slot) {
        Preconditions.checkArgument(slot != null, "Display slot cannot be null");
        synchronized (lock) {
            sync();
            return slots.get(slot);
        }
    }

    @Override
    public Set<Objective> getObjectivesByCriteria(String criteria) {
        Preconditions.checkArgument(criteria != null, "Criteria name cannot be null");
        Set<Objective> out = new LinkedHashSet<>();
        synchronized (lock) {
            sync();
            for (MagnetiteObjective objective : objectives.values()) {
                if (objective.criteria().getName().equals(criteria)) {
                    out.add(objective);
                }
            }
        }
        return out;
    }

    @Override
    public Set<Objective> getObjectivesByCriteria(Criteria criteria) {
        Preconditions.checkArgument(criteria != null, "Criteria cannot be null");
        return getObjectivesByCriteria(criteria.getName());
    }

    @Override
    public Set<Objective> getObjectives() {
        synchronized (lock) {
            sync();
            return new LinkedHashSet<>(objectives.values());
        }
    }

    @Override
    public void clearSlot(DisplaySlot slot) {
        Preconditions.checkArgument(slot != null, "Slot cannot be null");
        synchronized (lock) {
            sync();
            display(slot, null);
        }
    }

    // Scores

    // Scores no objective holds yet are part of the answer.
    @Override
    public Set<Score> getScores(String entry) {
        Preconditions.checkArgument(entry != null, "Entry cannot be null");
        Set<Score> out = new LinkedHashSet<>();
        synchronized (lock) {
            sync();
            for (MagnetiteObjective objective : objectives.values()) {
                out.add(new MagnetiteScore(objective, entry));
            }
        }
        return out;
    }

    static String entryOf(OfflinePlayer player) {
        Preconditions.checkArgument(player != null, "OfflinePlayer cannot be null");
        return Objects.requireNonNullElseGet(player.getName(), () -> player.getUniqueId().toString());
    }

    @Override
    public Set<Score> getScores(OfflinePlayer player) {
        return getScores(entryOf(player));
    }

    @Override
    public Set<Score> getScoresFor(Entity entity) {
        return getScores(entryOf(entity));
    }

    @Override
    public void resetScores(String entry) {
        Preconditions.checkArgument(entry != null, "Entry cannot be null");
        synchronized (lock) {
            sync();
            boolean removed = false;
            for (MagnetiteObjective objective : objectives.values()) {
                removed |= objective.scores.remove(entry) != null;
            }
            if (removed && (main || !slots.isEmpty())) {
                send(ops -> ops.i32(Abi.SB_SCORE_RESET).text(entry).text(""));
            }
        }
    }

    @Override
    public void resetScores(OfflinePlayer player) {
        resetScores(entryOf(player));
    }

    @Override
    public void resetScoresFor(Entity entity) {
        resetScores(entryOf(entity));
    }

    @Override
    public Set<String> getEntries() {
        Set<String> out = new LinkedHashSet<>();
        synchronized (lock) {
            sync();
            for (MagnetiteObjective objective : objectives.values()) {
                out.addAll(objective.scores.keySet());
            }
        }
        return out;
    }

    @Override
    public Set<OfflinePlayer> getPlayers() {
        Set<OfflinePlayer> out = new LinkedHashSet<>();
        for (String entry : getEntries()) {
            out.add(Bukkit.getOfflinePlayer(entry));
        }
        return out;
    }

    // Teams

    @Override
    public Team registerNewTeam(String name) {
        Preconditions.checkArgument(name != null, "Team name cannot be null");
        Preconditions.checkArgument(name.length() <= Short.MAX_VALUE,
                "Team name '%s' is longer than the limit of 32767 characters (%s)", name, name.length());
        synchronized (lock) {
            sync();
            Preconditions.checkArgument(!teams.containsKey(name), "Team name '%s' is already in use", name);
            MagnetiteTeam team = new MagnetiteTeam(this, name);
            teams.put(name, team);
            send(team::writeAdd);
            return team;
        }
    }

    @Override
    public @Nullable Team getTeam(String name) {
        Preconditions.checkArgument(name != null, "Team name cannot be null");
        synchronized (lock) {
            sync();
            return teams.get(name);
        }
    }

    @Override
    public Set<Team> getTeams() {
        synchronized (lock) {
            sync();
            return new LinkedHashSet<>(teams.values());
        }
    }

    @Override
    public @Nullable Team getEntryTeam(String entry) {
        Preconditions.checkArgument(entry != null, "Entry cannot be null");
        synchronized (lock) {
            sync();
            return entryTeams.get(entry);
        }
    }

    @Override
    public @Nullable Team getPlayerTeam(OfflinePlayer player) {
        return getEntryTeam(entryOf(player));
    }

    @Override
    public @Nullable Team getEntityTeam(Entity entity) {
        return getEntryTeam(entryOf(entity));
    }
}
