package dev.magnetite.bridge.scoreboard;

import com.google.common.base.Preconditions;
import dev.magnetite.bridge.Abi;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.base.AbstractObjective;
import dev.magnetite.bridge.server.Text;
import io.papermc.paper.scoreboard.numbers.NumberFormat;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.function.Consumer;
import java.util.function.Function;
import net.kyori.adventure.text.Component;
import org.bukkit.OfflinePlayer;
import org.bukkit.craftbukkit.scoreboard.CraftCriteria;
import org.bukkit.entity.Entity;
import org.bukkit.scoreboard.Criteria;
import org.bukkit.scoreboard.DisplaySlot;
import org.bukkit.scoreboard.RenderType;
import org.bukkit.scoreboard.Score;
import org.bukkit.scoreboard.Scoreboard;
import org.jspecify.annotations.Nullable;

/** An objective of a scoreboard. Scores are stored per entry. */
@SuppressWarnings({"deprecation", "removal"})
public final class MagnetiteObjective extends AbstractObjective {

    private final MagnetiteScoreboard board;
    private final String name;
    private final Criteria criteria;
    final Map<String, Value> scores = new LinkedHashMap<>();
    private Look look;
    private boolean registered = true;

    MagnetiteObjective(MagnetiteScoreboard board, String name, Look look) {
        this.board = board;
        this.name = name;
        this.criteria = CraftCriteria.of(look.criteria());
        this.look = look;
    }

    /** Everything about an objective but its name and scores. */
    record Look(Component display, RenderType render, @Nullable NumberFormat format, String criteria,
            boolean autoUpdate) {

        static Look read(Wire.Reader in) {
            Component display = Text.fromJson(in.text());
            RenderType render = in.i32() == 1 ? RenderType.HEARTS : RenderType.INTEGER;
            return new Look(display, render, NumberFormats.read(in), in.text(), in.i32() != 0);
        }

        private void write(Wire.Writer ops) {
            ops.text(Text.toJson(display)).i32(render.ordinal());
            NumberFormats.write(ops, format);
            ops.text(criteria).i32(autoUpdate ? 1 : 0);
        }
    }

    /** One score. */
    static final class Value {

        int number;
        boolean locked = true;
        @Nullable Component display;
        @Nullable NumberFormat format;

        static Value read(Wire.Reader in) {
            Value out = new Value();
            out.number = in.i32();
            String display = in.text();
            out.display = display.isEmpty() ? null : Text.fromJson(display);
            out.format = NumberFormats.read(in);
            out.locked = in.i32() != 0;
            return out;
        }

        private void write(Wire.Writer ops) {
            ops.i32(number).text(display == null ? "" : Text.toJson(display));
            NumberFormats.write(ops, format);
            ops.i32(locked ? 1 : 0);
        }
    }

    Criteria criteria() {
        return criteria;
    }

    String name() {
        return name;
    }

    // Caller holds the board lock.
    void look(Look next) {
        look = next;
    }

    // Caller holds the board lock.
    void writeAdd(Wire.Writer ops) {
        ops.i32(Abi.SB_OBJECTIVE_ADD).text(name);
        look.write(ops);
    }

    // Caller holds the board lock.
    void writeScores(Wire.Writer ops) {
        for (Map.Entry<String, Value> score : scores.entrySet()) {
            writeScore(ops, score.getKey(), score.getValue());
        }
    }

    private void writeScore(Wire.Writer ops, String entry, Value value) {
        ops.i32(Abi.SB_SCORE_SET).text(entry).text(name);
        value.write(ops);
    }

    // Changes a score and sends it. Caller holds the board lock.
    void change(String entry, Consumer<Value> change) {
        Value value = scores.computeIfAbsent(entry, e -> new Value());
        change.accept(value);
        board.sendFor(this, ops -> writeScore(ops, entry, value));
    }

    private void restyle(Look next) {
        synchronized (board.lock) {
            check();
            look = next;
            board.sendFor(this, ops -> {
                ops.i32(Abi.SB_OBJECTIVE_UPDATE).text(name);
                look.write(ops);
            });
        }
    }

    private <T> T read(Function<Look, T> value) {
        synchronized (board.lock) {
            check();
            return value.apply(look);
        }
    }

    MagnetiteScoreboard board() {
        return board;
    }

    void check() {
        board.sync();
        Preconditions.checkState(registered, "Unregistered scoreboard component");
    }

    @Override
    public String getName() {
        check();
        return name;
    }

    @Override
    public Component displayName() {
        return read(Look::display);
    }

    @Override
    public void displayName(@Nullable Component displayName) {
        Look old = read(l -> l);
        restyle(new Look(displayName == null ? Component.empty() : displayName, old.render, old.format, old.criteria,
                old.autoUpdate));
    }

    @Override
    public String getDisplayName() {
        return Text.toLegacy(displayName());
    }

    @Override
    public void setDisplayName(String displayName) {
        Preconditions.checkArgument(displayName != null, "Display name cannot be null");
        displayName(Text.fromLegacy(displayName));
    }

    @Override
    public String getCriteria() {
        check();
        return criteria.getName();
    }

    @Override
    public Criteria getTrackedCriteria() {
        check();
        return criteria;
    }

    @Override
    public boolean isModifiable() {
        check();
        return !criteria.isReadOnly();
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
            board.sendFor(this, ops -> ops.i32(Abi.SB_OBJECTIVE_REMOVE).text(name));
            board.objectives.remove(name);
            board.slots.values().removeIf(objective -> objective == this);
        }
    }

    @Override
    public void setDisplaySlot(@Nullable DisplaySlot slot) {
        synchronized (board.lock) {
            check();
            List<DisplaySlot> old = new ArrayList<>();
            for (Map.Entry<DisplaySlot, MagnetiteObjective> entry : board.slots.entrySet()) {
                if (entry.getValue() == this) {
                    old.add(entry.getKey());
                }
            }
            for (DisplaySlot cleared : old) {
                board.display(cleared, null);
            }
            if (slot != null) {
                board.display(slot, this);
            }
        }
    }

    @Override
    public @Nullable DisplaySlot getDisplaySlot() {
        synchronized (board.lock) {
            check();
            for (Map.Entry<DisplaySlot, MagnetiteObjective> entry : board.slots.entrySet()) {
                if (entry.getValue() == this) {
                    return entry.getKey();
                }
            }
            return null;
        }
    }

    @Override
    public void setRenderType(RenderType renderType) {
        Preconditions.checkArgument(renderType != null, "RenderType cannot be null");
        Look old = read(l -> l);
        restyle(new Look(old.display, renderType, old.format, old.criteria, old.autoUpdate));
    }

    @Override
    public RenderType getRenderType() {
        return read(Look::render);
    }

    @Override
    public void setAutoUpdateDisplay(boolean autoUpdateDisplay) {
        Look old = read(l -> l);
        restyle(new Look(old.display, old.render, old.format, old.criteria, autoUpdateDisplay));
    }

    @Override
    public boolean willAutoUpdateDisplay() {
        return read(Look::autoUpdate);
    }

    @Override
    public @Nullable NumberFormat numberFormat() {
        synchronized (board.lock) {
            check();
            return look.format;
        }
    }

    @Override
    public void numberFormat(@Nullable NumberFormat format) {
        Look old = read(l -> l);
        restyle(new Look(old.display, old.render, format, old.criteria, old.autoUpdate));
    }

    @Override
    public Score getScore(String entry) {
        Preconditions.checkArgument(entry != null, "Entry cannot be null");
        Preconditions.checkArgument(entry.length() <= Short.MAX_VALUE,
                "Score '" + entry + "' is longer than the limit of 32767 characters");
        check();
        return new MagnetiteScore(this, entry);
    }

    @Override
    public Score getScore(OfflinePlayer player) {
        return getScore(MagnetiteScoreboard.entryOf(player));
    }

    @Override
    public Score getScoreFor(Entity entity) {
        return getScore(MagnetiteScoreboard.entryOf(entity));
    }

    @Override
    public String toString() {
        return "MagnetiteObjective{name=" + name + "}";
    }
}
