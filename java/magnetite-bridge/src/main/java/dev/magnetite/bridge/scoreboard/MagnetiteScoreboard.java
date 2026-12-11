package dev.magnetite.bridge.scoreboard;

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
import org.bukkit.entity.Entity;
import org.bukkit.entity.Player;
import org.bukkit.scoreboard.Criteria;
import org.bukkit.scoreboard.DisplaySlot;
import org.bukkit.scoreboard.Objective;
import org.bukkit.scoreboard.RenderType;
import org.bukkit.scoreboard.Score;
import org.bukkit.scoreboard.Team;
import org.jspecify.annotations.Nullable;

/** A scoreboard held in Java, with one lock keeping all operations in order. */
@SuppressWarnings({"deprecation", "removal"})
public final class MagnetiteScoreboard extends AbstractScoreboard {

    final Object lock = new Object();
    final Map<String, MagnetiteObjective> objectives = new LinkedHashMap<>();
    final Map<String, MagnetiteTeam> teams = new LinkedHashMap<>();
    final Map<String, MagnetiteTeam> entryTeams = new LinkedHashMap<>();
    final Map<DisplaySlot, MagnetiteObjective> slots = new EnumMap<>(DisplaySlot.class);
    // Entity ids of the players viewing this board.
    private final Set<Integer> viewers = new LinkedHashSet<>();

    /** Creates an empty scoreboard. */
    public MagnetiteScoreboard() {
    }

    /** Shows this board to a player and sends its whole state. */
    public void show(int player) {
        synchronized (lock) {
            if (!viewers.add(player)) {
                return;
            }
            Wire.Writer ops = new Wire.Writer();
            for (MagnetiteObjective objective : objectives.values()) {
                objective.writeAdd(ops);
            }
            for (Map.Entry<DisplaySlot, MagnetiteObjective> slot : slots.entrySet()) {
                writeDisplay(ops, slot.getKey(), slot.getValue().name());
            }
            for (MagnetiteObjective objective : objectives.values()) {
                objective.writeScores(ops);
            }
            for (MagnetiteTeam team : teams.values()) {
                team.writeAdd(ops);
            }
            if (!ops.isEmpty()) {
                Native.scoreboardOps(player, ops.toBytes());
            }
        }
    }

    /** Stops showing this board to a player, optionally clearing its objectives and teams. */
    public void hide(int player, boolean clear) {
        synchronized (lock) {
            if (!viewers.remove(player) || !clear) {
                return;
            }
            Wire.Writer ops = new Wire.Writer();
            for (MagnetiteObjective objective : objectives.values()) {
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

    // Sends one change to every viewer. Callers hold the lock.
    void send(Consumer<Wire.Writer> change) {
        if (viewers.isEmpty()) {
            return;
        }
        Wire.Writer ops = new Wire.Writer();
        change.accept(ops);
        byte[] bytes = ops.toBytes();
        for (int player : viewers) {
            Native.scoreboardOps(player, bytes);
        }
    }

    // Slot ids follow the DisplaySlot order, list, sidebar, below name, then team sidebars.
    static void writeDisplay(Wire.Writer ops, DisplaySlot slot, String objective) {
        ops.i32(Abi.SB_DISPLAY).i32(slot.ordinal()).text(objective);
    }

    static String entryOf(Entity entity) {
        return entity instanceof Player player ? player.getName() : entity.getUniqueId().toString();
    }

    // Objectives

    @Override
    public Objective registerNewObjective(String name, String criteria, @Nullable String displayName,
            RenderType renderType) {
        return registerNewObjective(name, MagnetiteCriteria.of(criteria),
                displayName == null ? null : Component.text(displayName), renderType);
    }

    @Override
    public Objective registerNewObjective(String name, String criteria, @Nullable Component displayName,
            RenderType renderType) {
        return registerNewObjective(name, MagnetiteCriteria.of(criteria), displayName, renderType);
    }

    @Override
    public Objective registerNewObjective(String name, Criteria criteria, @Nullable Component displayName,
            RenderType renderType) {
        Objects.requireNonNull(name, "Objective name cannot be null");
        Objects.requireNonNull(criteria, "Criteria cannot be null");
        Objects.requireNonNull(renderType, "RenderType cannot be null");
        if (name.length() > Short.MAX_VALUE) {
            throw new IllegalArgumentException("The name '" + name + "' is longer than the limit of 32767 characters");
        }
        synchronized (lock) {
            if (objectives.containsKey(name)) {
                throw new IllegalArgumentException("An objective of name '" + name + "' already exists");
            }
            MagnetiteObjective objective = new MagnetiteObjective(this, name, criteria,
                    displayName == null ? Component.text(name) : displayName, renderType);
            objectives.put(name, objective);
            send(objective::writeAdd);
            return objective;
        }
    }

    @Override
    public @Nullable Objective getObjective(String name) {
        synchronized (lock) {
            return objectives.get(name);
        }
    }

    @Override
    public @Nullable Objective getObjective(DisplaySlot slot) {
        synchronized (lock) {
            return slots.get(slot);
        }
    }

    @Override
    public Set<Objective> getObjectivesByCriteria(String criteria) {
        Set<Objective> out = new LinkedHashSet<>();
        synchronized (lock) {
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
        return getObjectivesByCriteria(criteria.getName());
    }

    @Override
    public Set<Objective> getObjectives() {
        synchronized (lock) {
            return new LinkedHashSet<>(objectives.values());
        }
    }

    @Override
    public void clearSlot(DisplaySlot slot) {
        synchronized (lock) {
            if (slots.remove(Objects.requireNonNull(slot, "Slot cannot be null")) != null) {
                send(ops -> writeDisplay(ops, slot, ""));
            }
        }
    }

    // Scores

    @Override
    public Set<Score> getScores(String entry) {
        Set<Score> out = new LinkedHashSet<>();
        synchronized (lock) {
            for (MagnetiteObjective objective : objectives.values()) {
                if (objective.scores.containsKey(entry)) {
                    out.add(new MagnetiteScore(objective, entry));
                }
            }
        }
        return out;
    }

    @Override
    public Set<Score> getScores(OfflinePlayer player) {
        return getScores(Objects.requireNonNullElse(player.getName(), player.getUniqueId().toString()));
    }

    @Override
    public Set<Score> getScoresFor(Entity entity) {
        return getScores(entryOf(entity));
    }

    @Override
    public void resetScores(String entry) {
        synchronized (lock) {
            boolean removed = false;
            for (MagnetiteObjective objective : objectives.values()) {
                removed |= objective.scores.remove(entry) != null;
            }
            if (removed) {
                send(ops -> ops.i32(Abi.SB_SCORE_RESET).text(entry).text(""));
            }
        }
    }

    @Override
    public void resetScores(OfflinePlayer player) {
        resetScores(Objects.requireNonNullElse(player.getName(), player.getUniqueId().toString()));
    }

    @Override
    public void resetScoresFor(Entity entity) {
        resetScores(entryOf(entity));
    }

    @Override
    public Set<String> getEntries() {
        Set<String> out = new LinkedHashSet<>();
        synchronized (lock) {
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
        Objects.requireNonNull(name, "Team name cannot be null");
        synchronized (lock) {
            if (teams.containsKey(name)) {
                throw new IllegalArgumentException("Team name '" + name + "' is already in use");
            }
            MagnetiteTeam team = new MagnetiteTeam(this, name);
            teams.put(name, team);
            send(team::writeAdd);
            return team;
        }
    }

    @Override
    public @Nullable Team getTeam(String name) {
        synchronized (lock) {
            return teams.get(name);
        }
    }

    @Override
    public Set<Team> getTeams() {
        synchronized (lock) {
            return new LinkedHashSet<>(teams.values());
        }
    }

    @Override
    public @Nullable Team getEntryTeam(String entry) {
        synchronized (lock) {
            return entryTeams.get(entry);
        }
    }

    @Override
    public @Nullable Team getPlayerTeam(OfflinePlayer player) {
        String name = player.getName();
        return name == null ? null : getEntryTeam(name);
    }

    @Override
    public @Nullable Team getEntityTeam(Entity entity) {
        return getEntryTeam(entryOf(entity));
    }
}
