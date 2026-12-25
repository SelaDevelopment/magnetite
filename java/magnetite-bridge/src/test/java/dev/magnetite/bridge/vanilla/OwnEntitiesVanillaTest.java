package dev.magnetite.bridge.vanilla;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

import com.mojang.authlib.GameProfile;
import dev.magnetite.bridge.entity.EntityClasses;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Set;
import java.util.UUID;
import net.minecraft.core.Holder;
import net.minecraft.network.syncher.SynchedEntityData;
import net.minecraft.server.level.ClientInformation;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.sounds.SoundEvents;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.InteractionResult;
import net.minecraft.world.damagesource.DamageSource;
import net.minecraft.world.damagesource.DamageType;
import net.minecraft.world.effect.MobEffectInstance;
import net.minecraft.world.effect.MobEffects;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EntityTypes;
import net.minecraft.world.entity.ai.navigation.PathNavigation;
import net.minecraft.world.entity.animal.sheep.Sheep;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.entity.projectile.throwableitemprojectile.Snowball;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.storage.ValueInput;
import net.minecraft.world.level.storage.ValueOutput;
import net.minecraft.world.phys.Vec3;
import org.bukkit.Location;
import org.bukkit.craftbukkit.entity.CraftEntity;
import org.bukkit.util.Vector;
import org.jspecify.annotations.Nullable;
import org.junit.jupiter.api.Tag;
import org.junit.jupiter.api.Test;

/** Ticks an entity class of a plugin. */
@Tag("vanilla")
class OwnEntitiesVanillaTest {

    /** The entity in the world of the server. */
    private static final class Real implements OwnEntities.Body {

        private final List<String> writes = new ArrayList<>();
        private Location place = new Location(null, 1, 64, 2, 90, 10);
        private boolean present = true;
        private boolean ticks = true;
        private double health = 10;
        private Boolean parent = true;

        @Override
        public boolean present() {
            return present;
        }

        @Override
        public boolean ticks() {
            return ticks;
        }

        @Override
        public Location place() {
            return place.clone();
        }

        @Override
        public Vector speed() {
            return new Vector();
        }

        @Override
        public void move(Location to) {
            writes.add("move " + to.getX() + " " + to.getY() + " " + to.getZ());
        }

        @Override
        public void push(Vector speed) {
            writes.add("push " + speed.getY());
        }

        @Override
        public double health() {
            return health;
        }

        @Override
        public void heal(double to) {
            writes.add("heal " + to);
            health = to;
        }

        @Override
        public void collide(boolean on) {
            writes.add("collide " + on);
        }

        @Override
        public boolean grounded() {
            return false;
        }

        @Override
        public boolean wet() {
            return false;
        }

        @Override
        public void swing(boolean main) {
            writes.add("swing " + main);
        }

        @Override
        public void end(DamageSource source) {
            writes.add("end");
        }

        @Override
        public Boolean parent(int what, double amount, @Nullable DamageSource source) {
            writes.add("parent " + what + " " + amount + " " + (source != null));
            health -= amount;
            return parent;
        }

        @Override
        public void forget() {
            writes.add("forget");
        }

        @Override
        public List<Player> near() {
            return List.of();
        }
    }

    // Test classes may not name Minecraft types in their own methods.
    private static final class Made {

        /** A world without a server. */
        private static final class Nowhere extends ServerLevel {

            private Nowhere() {
                super(null, null, null, null, null, null, null, false);
            }

            @Override
            public int getNextEntityId() {
                return 7;
            }
        }

        /** An entity class as a plugin writes it. */
        private static final class Jumper extends Entity {

            private int ran;
            private double jump;
            private boolean leaves;

            Jumper() {
                super(EntityTypes.MARKER, Players.allocate(Nowhere.class));
            }

            @Override
            public void tick() {
                super.tick();
                ran++;
                if (jump != 0) {
                    setPos(getX(), getY() + jump, getZ());
                    setDeltaMovement(0, jump, 0);
                }
                if (leaves) {
                    discard();
                }
            }

            @Override
            public void baseTick() {
                throw new IllegalStateException("the server did this already");
            }

            @Override
            protected void defineSynchedData(SynchedEntityData.Builder data) {
            }

            @Override
            public boolean hurtServer(ServerLevel level, DamageSource source, float damage) {
                return false;
            }

            @Override
            protected void readAdditionalSaveData(ValueInput input) {
            }

            @Override
            protected void addAdditionalSaveData(ValueOutput output) {
            }
        }

        // A player as a plugin makes it for its packets.
        static ServerPlayer shown() {
            return new ServerPlayer(null, Players.allocate(Nowhere.class), new GameProfile(new UUID(1, 2), "Shown"),
                    ClientInformation.createDefault());
        }

        /** An animal as a plugin writes it. */
        private static class Beast extends Sheep {

            private final List<String> ran = new ArrayList<>();
            private boolean passes = true;
            private boolean fails;
            private boolean immune;

            Beast() {
                super(EntityTypes.SHEEP, Players.allocate(Nowhere.class));
            }

            @Override
            protected PathNavigation createNavigation(Level level) {
                return null;
            }

            @Override
            protected void registerGoals() {
            }

            private void run(String what) {
                ran.add(what);
                if (fails) {
                    throw new IllegalStateException("a fault of a plugin");
                }
            }

            @Override
            public boolean hurtServer(ServerLevel level, DamageSource source, float damage) {
                run("hurt " + damage);
                return passes && super.hurtServer(level, source, damage * 2);
            }

            @Override
            public boolean isInvulnerableTo(ServerLevel level, DamageSource source) {
                return immune;
            }

            @Override
            public void die(DamageSource source) {
                run("die");
                if (passes) {
                    super.die(source);
                } else {
                    setHealth(5);
                }
            }

            @Override
            public InteractionResult mobInteract(Player player, InteractionHand hand) {
                run("use " + hand);
                return passes ? super.mobInteract(player, hand) : InteractionResult.SUCCESS;
            }

            @Override
            public void push(double x, double y, double z) {
                run("push");
                if (passes) {
                    super.push(x / 2, y, z / 2);
                }
            }

            @Override
            public void push(Entity by) {
                run("bump");
                super.push(by);
            }

            @Override
            public boolean isPushable() {
                return passes;
            }

            @Override
            protected SoundEvent getAmbientSound() {
                return passes ? SoundEvents.GHAST_AMBIENT : null;
            }

            @Override
            public float getVoicePitch() {
                return 0.5F;
            }
        }

        /** A plugin class that takes over what its plugin parent does. */
        private static final class Cub extends Beast {

            @Override
            public void playerTouch(Player player) {
                super.playerTouch(player);
            }
        }

        private static DamageSource fire() {
            return new DamageSource(Holder.direct(new DamageType("inFire", 0)));
        }

        private static OwnEntities.Own own(Entity entity, Real real) {
            return new OwnEntities.Own(entity, real, OwnMethod.writtenBy(entity.getClass()), null);
        }

        // Names the shooters of a snowball and returns what its Bukkit entity was told.
        private static List<Object> shooters(@Nullable Beast owner, org.bukkit.entity.Entity shooter) {
            List<Object> told = new ArrayList<>();
            Snowball ball = new Snowball(EntityTypes.SNOWBALL, Players.allocate(Nowhere.class));
            BukkitMembers.link(ball, (CraftEntity) bukkit(org.bukkit.entity.Snowball.class, told));
            if (owner != null) {
                BukkitMembers.link(owner, (CraftEntity) shooter);
                ball.setOwner(owner);
            }
            LiveEntity.nameShooters(ball);
            return told;
        }

        private static org.bukkit.entity.Entity bukkit(Class<? extends org.bukkit.entity.Entity> type,
                List<Object> told) {
            return EntityClasses.make(type, (self, method, args) -> switch (method.getName()) {
                case "setShooter" -> {
                    told.add(args[0]);
                    yield null;
                }
                case "hashCode" -> 1;
                case "equals" -> self == args[0];
                default -> throw new UnsupportedOperationException(method.getName());
            });
        }
    }

    @Test
    void aProjectileOfAPluginJoinsWithItsShooter() {
        org.bukkit.entity.Entity shooter = Made.bukkit(org.bukkit.entity.Sheep.class, new ArrayList<>());
        assertEquals(List.of(shooter), Made.shooters(new Made.Beast(), shooter));
        assertEquals(List.of(), Made.shooters(null, shooter));
    }

    @Test
    void onlyThePluginMethodsRun() {
        assertEquals(Set.of(OwnMethod.TICK, OwnMethod.HURT), OwnMethod.writtenBy(Made.Jumper.class));
        Set<OwnMethod> beast = Set.of(OwnMethod.HURT, OwnMethod.IMMUNE, OwnMethod.DIE, OwnMethod.USE, OwnMethod.PUSH,
                OwnMethod.BUMP, OwnMethod.PUSHABLE, OwnMethod.AMBIENT_SOUND, OwnMethod.PITCH);
        assertEquals(beast, OwnMethod.writtenBy(Made.Beast.class));
        Set<OwnMethod> cub = new HashSet<>(beast);
        cub.add(OwnMethod.TOUCH);
        assertEquals(cub, OwnMethod.writtenBy(Made.Cub.class));
        assertEquals(cub, OwnEntities.runnable(Made.Cub.class), "every parent method is guarded");
    }

    @Test
    void theParentTakesTheHitOnce() {
        Made.Beast beast = new Made.Beast();
        Real real = new Real();
        OwnEntities.Own own = Made.own(beast, real);
        own.pull();
        assertEquals(Boolean.TRUE, OwnCalls.hurt(own, Made.fire(), 2));
        assertEquals(List.of("hurt 2.0"), beast.ran);
        assertEquals(List.of("parent 1 4.0 false"), real.writes);
        assertEquals(6, beast.getHealth(), "the rest of the method sees the damage");
        real.parent = false;
        assertEquals(Boolean.FALSE, OwnCalls.hurt(own, Made.fire(), 2), "the answer of the parent counts");
    }

    @Test
    void aPluginClassKeepsAHitAway() {
        Made.Beast beast = new Made.Beast();
        Real real = new Real();
        OwnEntities.Own own = Made.own(beast, real);
        beast.passes = false;
        assertEquals(Boolean.FALSE, OwnCalls.hurt(own, Made.fire(), 2));
        beast.passes = true;
        beast.immune = true;
        assertEquals(Boolean.FALSE, OwnCalls.hurt(own, Made.fire(), 2));
        assertEquals(List.of(), real.writes);
    }

    @Test
    void aPluginClassCanSurviveItsDeath() {
        Made.Beast beast = new Made.Beast();
        Real real = new Real();
        OwnEntities.Own own = Made.own(beast, real);
        real.health = 0;
        own.pull();
        beast.passes = false;
        assertTrue(OwnCalls.die(own, Made.fire()));
        own.push();
        assertEquals(List.of("heal 5.0"), real.writes);
        beast.passes = true;
        real.writes.clear();
        assertTrue(OwnCalls.die(own, Made.fire()));
        assertEquals(List.of("parent 2 0.0 false"), real.writes);
    }

    @Test
    void aFailedMethodDoesTheUsual() {
        Made.Beast beast = new Made.Beast();
        Real real = new Real();
        OwnEntities.Own own = Made.own(beast, real);
        beast.fails = true;
        assertNull(OwnCalls.hurt(own, Made.fire(), 2));
        assertFalse(OwnCalls.die(own, Made.fire()));
        assertNull(OwnCalls.click(own, OwnMethod.USE, null, InteractionHand.MAIN_HAND, Vec3.ZERO));
        assertEquals(new Vec3(1, 0, 1), OwnCalls.push(own, beast, new Vec3(1, 0, 1)));
        assertFalse(OwnCalls.runs(own));
        beast.fails = false;
        assertEquals(Boolean.TRUE, OwnCalls.hurt(own, Made.fire(), 2), "a failure does not end the methods");
    }

    @Test
    void aClickEndsAtThePluginClassUnlessItPassesItOn() {
        Made.Beast beast = new Made.Beast();
        OwnEntities.Own own = Made.own(beast, new Real());
        assertNull(OwnCalls.click(own, OwnMethod.USE, null, InteractionHand.MAIN_HAND, Vec3.ZERO));
        beast.passes = false;
        assertEquals(InteractionResult.SUCCESS,
                OwnCalls.click(own, OwnMethod.USE, null, InteractionHand.OFF_HAND, Vec3.ZERO));
        assertEquals(List.of("use MAIN_HAND", "use OFF_HAND"), beast.ran);
    }

    @Test
    void aPluginClassChangesItsPushes() {
        Made.Beast beast = new Made.Beast();
        Real real = new Real();
        OwnEntities.Own own = Made.own(beast, real);
        assertEquals(new Vec3(0.5, 0, 1), OwnCalls.push(own, beast, new Vec3(1, 0, 2)));
        assertEquals(List.of("bump", "push"), beast.ran);
        beast.passes = false;
        assertEquals(Vec3.ZERO, OwnCalls.push(own, beast, new Vec3(1, 0, 2)));
        own.tick();
        own.tick();
        assertEquals(List.of("collide false"), real.writes, "only a change reaches the server");
    }

    @Test
    void aPluginClassPicksItsSounds() {
        Made.Beast beast = new Made.Beast();
        OwnEntities.Own own = Made.own(beast, new Real());
        OwnCalls.Voice voice = OwnCalls.voice(own, OwnMethod.AMBIENT_SOUND, null);
        assertTrue(voice.chosen());
        assertEquals("minecraft:entity.ghast.ambient", voice.sound().location().toString());
        assertEquals(0.5, voice.pitch());
        assertTrue(Double.isNaN(voice.volume()), "the class does not name a volume");
        beast.passes = false;
        assertNull(OwnCalls.voice(own, OwnMethod.AMBIENT_SOUND, null).sound(), "it can stay silent");
        assertFalse(OwnCalls.voice(own, OwnMethod.DEATH_SOUND, Made.fire()).chosen());
    }

    @Test
    void theTickRunsAtThePlaceOfTheRealEntity() {
        Made.Jumper jumper = new Made.Jumper();
        Real real = new Real();
        OwnEntities.Own own = Made.own(jumper, real);
        assertTrue(own.tick());
        assertEquals(1, jumper.ran);
        assertEquals(1, jumper.tickCount);
        assertEquals(64, jumper.getY());
        assertEquals(90, jumper.getYRot());
        real.place = new Location(null, 5, 70, 2);
        assertTrue(own.tick());
        assertEquals(5, jumper.getX());
        assertEquals(1, jumper.xo, "the last place is the one of the tick before");
        assertEquals(List.of(), real.writes, "a tick that moves nothing writes nothing");
        real.ticks = false;
        assertTrue(own.tick());
        assertEquals(2, jumper.ran);
    }

    @Test
    void aPlayerForPacketsNeedsNoBukkitPlayer() {
        ServerPlayer player = Made.shown();
        player.setGlowingTag(true);
        assertTrue(player.isCurrentlyGlowing());
        assertTrue(player.addEffect(new MobEffectInstance(MobEffects.SPEED, 200, 1)));
        assertTrue(player.hasEffect(MobEffects.SPEED));
        assertEquals(1, player.getActiveEffects().size());
        assertTrue(player.removeEffect(MobEffects.SPEED));
        assertFalse(player.removeAllEffects());
        player.onUpdateAbilities();
        player.setExperienceLevels(4);
        assertEquals(4, player.experienceLevel);
        assertEquals(player, player.getCamera());
        assertNull(player.getRespawnConfig());
        assertFalse(player.hasDisconnected());
    }

    @Test
    void whatTheTickMovesMovesTheRealEntity() {
        Made.Jumper jumper = new Made.Jumper();
        jumper.jump = 3;
        Real real = new Real();
        assertTrue(Made.own(jumper, real).tick());
        assertEquals(List.of("move 1.0 67.0 2.0", "push 3.0"), real.writes);
    }

    @Test
    void theEntityLeavesWithTheRealOne() {
        Made.Jumper jumper = new Made.Jumper();
        Real real = new Real();
        OwnEntities.Own own = Made.own(jumper, real);
        real.present = false;
        assertFalse(own.tick());
        assertTrue(jumper.isRemoved());
        assertEquals(0, jumper.ran);
        assertEquals(List.of("forget"), real.writes);
        Made.Jumper leaving = new Made.Jumper();
        leaving.leaves = true;
        assertFalse(Made.own(leaving, new Real()).tick(), "a tick can remove its entity");
    }
}
