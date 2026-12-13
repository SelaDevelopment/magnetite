package dev.magnetite.bridge.world;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.entity.MagnetiteMob;
import dev.magnetite.bridge.server.Text;
import io.papermc.paper.math.Position;
import java.util.ArrayList;
import java.util.Collection;
import java.util.EnumSet;
import java.util.List;
import java.util.Objects;
import java.util.Set;
import org.bukkit.Bukkit;
import org.bukkit.Location;
import org.bukkit.boss.BarColor;
import org.bukkit.boss.BarFlag;
import org.bukkit.boss.BarStyle;
import org.bukkit.boss.BossBar;
import org.bukkit.boss.DragonBattle;
import org.bukkit.entity.EnderCrystal;
import org.bukkit.entity.EnderDragon;
import org.bukkit.entity.Player;
import org.jspecify.annotations.Nullable;

/** The dragon fight of an end world, backed by the Rust fight like CraftDragonBattle. */
public final class MagnetiteDragonBattle implements DragonBattle {

    private static final int GET = 0;
    private static final int GENERATE_PORTAL = 1;
    private static final int SET_KILLED = 2;
    private static final int RESPAWN = 3;
    private static final int SET_PHASE = 4;
    private static final int RESET_CRYSTALS = 5;
    private static final int NEW_GATEWAY = 6;
    private static final int GATEWAY_AT = 7;
    private static final int BAR_SET = 8;
    private static final int BAR_PLAYER = 9;
    private static final int BAR_CLEAR = 10;

    private final MagnetiteWorld world;

    private MagnetiteDragonBattle(MagnetiteWorld world) {
        this.world = world;
    }

    /** Returns the fight of a world, or null when it has none. */
    static @Nullable DragonBattle of(MagnetiteWorld world) {
        MagnetiteDragonBattle battle = new MagnetiteDragonBattle(world);
        return battle.state() == null ? null : battle;
    }

    /** What the fight looks like now. */
    record State(int dragon, int @Nullable [] portal, boolean previouslyKilled, int phase, int gateways,
            int[] respawnCrystals, int[] healingCrystals, Bar bar) {
    }

    /** The boss bar of the fight. */
    record Bar(String title, int color, int overlay, int flags, float progress, boolean visible, int[] players) {
    }

    private static int[] ints(Wire.Reader in) {
        int[] out = new int[in.i32()];
        for (int i = 0; i < out.length; i++) {
            out[i] = in.i32();
        }
        return out;
    }

    private HostCall.Result call(Wire.Writer w) {
        return world.call(HostCall.DRAGON, w.toBytes(), new int[] {0, 64, 0});
    }

    /** Reads the fight, or null when the world has no fight. */
    @Nullable State state() {
        HostCall.Result r = call(new Wire.Writer().i32(GET));
        if (!r.ok()) {
            return null;
        }
        Wire.Reader in = r.reader();
        int dragon = in.i32();
        int[] portal = in.i32() != 0 ? new int[] {in.i32(), in.i32(), in.i32()} : null;
        boolean killed = in.i32() != 0;
        int phase = in.i32();
        int gateways = in.i32();
        int[] respawn = ints(in);
        int[] healing = ints(in);
        Bar bar = new Bar(in.text(), in.i32(), in.i32(), in.i32(), Float.intBitsToFloat(in.i32()), in.i32() != 0,
                ints(in));
        return new State(dragon, portal, killed, phase, gateways, respawn, healing, bar);
    }

    private State live() {
        State s = state();
        if (s == null) {
            throw new IllegalStateException("The world " + world.getName() + " has no dragon fight");
        }
        return s;
    }

    private boolean flag(Wire.Writer w) {
        HostCall.Result r = call(w);
        return r.ok() && r.reader().i32() != 0;
    }

    private static List<EnderCrystal> crystals(int[] ids) {
        List<EnderCrystal> out = new ArrayList<>();
        for (int id : ids) {
            if (MagnetiteMob.byId(id) instanceof EnderCrystal c) {
                out.add(c);
            }
        }
        return List.copyOf(out);
    }

    @Override
    public @Nullable EnderDragon getEnderDragon() {
        int id = live().dragon();
        return id >= 0 && MagnetiteMob.byId(id) instanceof EnderDragon d ? d : null;
    }

    @Override
    public BossBar getBossBar() {
        return new DragonBar();
    }

    @Override
    public @Nullable Location getEndPortalLocation() {
        int[] p = live().portal();
        return p == null ? null : new Location(world, p[0], p[1], p[2]);
    }

    @Override
    public boolean generateEndPortal(boolean withPortals) {
        return flag(new Wire.Writer().i32(GENERATE_PORTAL).i32(withPortals ? 1 : 0));
    }

    @Override
    public boolean hasBeenPreviouslyKilled() {
        return live().previouslyKilled();
    }

    @Override
    public void setPreviouslyKilled(boolean previouslyKilled) {
        call(new Wire.Writer().i32(SET_KILLED).i32(previouslyKilled ? 1 : 0));
    }

    @Override
    public void initiateRespawn() {
        initiateRespawn(null);
    }

    @Override
    public boolean initiateRespawn(@Nullable Collection<EnderCrystal> crystals) {
        Wire.Writer w = new Wire.Writer().i32(RESPAWN);
        if (crystals == null) {
            w.i32(-1);
        } else {
            List<EnderCrystal> list = new ArrayList<>(crystals);
            list.removeIf(c -> c == null || !world.equals(c.getWorld()));
            w.i32(list.size());
            for (EnderCrystal c : list) {
                w.i32(c.getEntityId());
            }
        }
        return flag(w);
    }

    @Override
    public RespawnPhase getRespawnPhase() {
        int phase = live().phase();
        RespawnPhase[] all = RespawnPhase.values();
        return phase >= 0 && phase < all.length ? all[phase] : RespawnPhase.NONE;
    }

    @Override
    public boolean setRespawnPhase(RespawnPhase phase) {
        if (phase == null || phase == RespawnPhase.NONE) {
            throw new IllegalArgumentException("Invalid respawn phase provided: " + phase);
        }
        return flag(new Wire.Writer().i32(SET_PHASE).i32(phase.ordinal()));
    }

    @Override
    public void resetCrystals() {
        call(new Wire.Writer().i32(RESET_CRYSTALS));
    }

    @Override
    public int getGatewayCount() {
        return live().gateways();
    }

    @Override
    public boolean spawnNewGateway() {
        return flag(new Wire.Writer().i32(NEW_GATEWAY));
    }

    @Override
    public void spawnNewGateway(Position position) {
        call(new Wire.Writer().i32(GATEWAY_AT).i32(position.blockX()).i32(position.blockY()).i32(position.blockZ()));
    }

    @Override
    public List<EnderCrystal> getRespawnCrystals() {
        return crystals(live().respawnCrystals());
    }

    @Override
    public List<EnderCrystal> getHealingCrystals() {
        return crystals(live().healingCrystals());
    }

    @Override
    public boolean equals(Object obj) {
        return obj instanceof MagnetiteDragonBattle o && o.world.equals(world);
    }

    @Override
    public int hashCode() {
        return world.hashCode();
    }

    /** The boss bar of the fight, like a CraftBossBar over the vanilla dragon event. */
    private final class DragonBar implements BossBar {

        private Bar bar() {
            return live().bar();
        }

        private void set(int field, int value) {
            call(new Wire.Writer().i32(BAR_SET).i32(field).i32(value));
        }

        @Override
        public String getTitle() {
            return Text.toLegacy(Text.fromJson(bar().title()));
        }

        @Override
        public void setTitle(@Nullable String title) {
            String json = Text.toJson(Text.fromLegacy(title == null ? "" : title));
            call(new Wire.Writer().i32(BAR_SET).i32(0).text(json));
        }

        @Override
        public BarColor getColor() {
            int c = bar().color();
            BarColor[] all = BarColor.values();
            return c >= 0 && c < all.length ? all[c] : BarColor.PINK;
        }

        @Override
        public void setColor(BarColor color) {
            set(1, Objects.requireNonNull(color, "color").ordinal());
        }

        @Override
        public BarStyle getStyle() {
            int s = bar().overlay();
            BarStyle[] all = BarStyle.values();
            return s >= 0 && s < all.length ? all[s] : BarStyle.SOLID;
        }

        @Override
        public void setStyle(BarStyle style) {
            set(2, Objects.requireNonNull(style, "style").ordinal());
        }

        private Set<BarFlag> flags() {
            int bits = bar().flags();
            Set<BarFlag> out = EnumSet.noneOf(BarFlag.class);
            if ((bits & 1) != 0) {
                out.add(BarFlag.DARKEN_SKY);
            }
            if ((bits & 2) != 0) {
                out.add(BarFlag.PLAY_BOSS_MUSIC);
            }
            if ((bits & 4) != 0) {
                out.add(BarFlag.CREATE_FOG);
            }
            return out;
        }

        private void flags(Set<BarFlag> flags) {
            int bits = (flags.contains(BarFlag.DARKEN_SKY) ? 1 : 0) | (flags.contains(BarFlag.PLAY_BOSS_MUSIC) ? 2 : 0)
                    | (flags.contains(BarFlag.CREATE_FOG) ? 4 : 0);
            set(3, bits);
        }

        @Override
        public void removeFlag(BarFlag flag) {
            Set<BarFlag> f = flags();
            f.remove(flag);
            flags(f);
        }

        @Override
        public void addFlag(BarFlag flag) {
            Set<BarFlag> f = flags();
            f.add(flag);
            flags(f);
        }

        @Override
        public boolean hasFlag(BarFlag flag) {
            return flags().contains(flag);
        }

        @Override
        public void setProgress(double progress) {
            if (progress < 0.0 || progress > 1.0) {
                throw new IllegalArgumentException("Progress must be between 0.0 and 1.0 (" + progress + ")");
            }
            set(4, Float.floatToRawIntBits((float) progress));
        }

        @Override
        public double getProgress() {
            return bar().progress();
        }

        @Override
        public void addPlayer(Player player) {
            call(new Wire.Writer().i32(BAR_PLAYER).i32(player.getEntityId()).i32(1));
        }

        @Override
        public void removePlayer(Player player) {
            call(new Wire.Writer().i32(BAR_PLAYER).i32(player.getEntityId()).i32(0));
        }

        @Override
        public void removeAll() {
            call(new Wire.Writer().i32(BAR_CLEAR));
        }

        @Override
        public List<Player> getPlayers() {
            List<Player> out = new ArrayList<>();
            for (int id : bar().players()) {
                for (Player p : Bukkit.getOnlinePlayers()) {
                    if (p.getEntityId() == id) {
                        out.add(p);
                    }
                }
            }
            return List.copyOf(out);
        }

        @Override
        public void setVisible(boolean visible) {
            set(5, visible ? 1 : 0);
        }

        @Override
        public boolean isVisible() {
            return bar().visible();
        }

        @Override
        @SuppressWarnings("deprecation")
        public void show() {
            setVisible(true);
        }

        @Override
        @SuppressWarnings("deprecation")
        public void hide() {
            setVisible(false);
        }
    }
}
