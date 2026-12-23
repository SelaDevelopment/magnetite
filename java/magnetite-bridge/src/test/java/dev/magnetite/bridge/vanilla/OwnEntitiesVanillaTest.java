package dev.magnetite.bridge.vanilla;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.util.ArrayList;
import java.util.List;
import net.minecraft.network.syncher.SynchedEntityData;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.damagesource.DamageSource;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EntityTypes;
import net.minecraft.world.level.storage.ValueInput;
import net.minecraft.world.level.storage.ValueOutput;
import org.bukkit.Location;
import org.bukkit.util.Vector;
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
    }

    @Test
    void theTickRunsAtThePlaceOfTheRealEntity() {
        Made.Jumper jumper = new Made.Jumper();
        assertTrue(OwnEntities.runs(jumper.getClass()));
        Real real = new Real();
        OwnEntities.Own own = new OwnEntities.Own(jumper, real, true);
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
    void whatTheTickMovesMovesTheRealEntity() {
        Made.Jumper jumper = new Made.Jumper();
        jumper.jump = 3;
        Real real = new Real();
        assertTrue(new OwnEntities.Own(jumper, real, true).tick());
        assertEquals(List.of("move 1.0 67.0 2.0", "push 3.0"), real.writes);
    }

    @Test
    void theEntityLeavesWithTheRealOne() {
        Made.Jumper jumper = new Made.Jumper();
        Real real = new Real();
        OwnEntities.Own own = new OwnEntities.Own(jumper, real, true);
        real.present = false;
        assertFalse(own.tick());
        assertTrue(jumper.isRemoved());
        assertEquals(0, jumper.ran);
        Made.Jumper leaving = new Made.Jumper();
        leaving.leaves = true;
        assertFalse(new OwnEntities.Own(leaving, new Real(), true).tick(), "a tick can remove its entity");
    }
}
