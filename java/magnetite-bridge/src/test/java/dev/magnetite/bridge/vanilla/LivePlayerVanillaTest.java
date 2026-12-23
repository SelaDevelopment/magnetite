package dev.magnetite.bridge.vanilla;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.lang.classfile.ClassFile;
import java.lang.constant.ClassDesc;
import java.lang.constant.ConstantDescs;
import java.lang.constant.MethodTypeDesc;
import java.lang.invoke.MethodHandles;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.util.List;
import java.util.Map;
import net.minecraft.core.BlockPos;
import net.minecraft.world.effect.MobEffectInstance;
import net.minecraft.world.effect.MobEffects;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.phys.AABB;
import net.minecraft.world.phys.Vec3;
import org.bukkit.Location;
import org.bukkit.craftbukkit.entity.CraftPlayer;
import org.bukkit.potion.PotionEffect;
import org.bukkit.potion.PotionEffectType;
import org.bukkit.util.BoundingBox;
import org.junit.jupiter.api.Tag;
import org.junit.jupiter.api.Test;

/** Asks the Minecraft side of a player where it is. */
@Tag("vanilla")
class LivePlayerVanillaTest {

    /** What the Bukkit player answers by method. */
    static final Map<String, Object> ANSWERS = Map.of("getActivePotionEffects",
            List.of(new PotionEffect(PotionEffectType.SPEED, 200, 1, true, false, true)),
            "getLocation", new Location(null, 40.5, 70, -8.5),
            "getBoundingBox", new BoundingBox(40.2, 70, -8.8, 40.8, 71.8, -8.2), "getPassengers", List.of(),
            "getEyeHeight", 1.62);

    // Test classes may not name Minecraft types in their own methods.
    private static final class Made {

        // CraftPlayer has too many methods for a handwritten one.
        static LivePlayer player() throws ReflectiveOperationException {
            ClassDesc test = LivePlayerVanillaTest.class.describeConstable().orElseThrow();
            byte[] made = ClassFile.of().build(ClassDesc.of(LivePlayerVanillaTest.class.getPackageName(), "Answering"),
                    type -> {
                        type.withFlags(ClassFile.ACC_PUBLIC);
                        type.withSuperclass(CraftPlayer.class.describeConstable().orElseThrow());
                        for (Method method : CraftPlayer.class.getMethods()) {
                            if (!ANSWERS.containsKey(method.getName()) || method.getParameterCount() > 0) {
                                continue;
                            }
                            ClassDesc answer = method.getReturnType().describeConstable().orElseThrow();
                            type.withMethodBody(method.getName(), MethodTypeDesc.of(answer), ClassFile.ACC_PUBLIC, code -> {
                                code.getstatic(test, "ANSWERS", ConstantDescs.CD_Map).loadConstant(method.getName())
                                        .invokeinterface(ConstantDescs.CD_Map, "get",
                                                MethodTypeDesc.of(ConstantDescs.CD_Object, ConstantDescs.CD_Object));
                                if (answer.isPrimitive()) {
                                    code.checkcast(ConstantDescs.CD_Double)
                                            .invokevirtual(ConstantDescs.CD_Double, "doubleValue",
                                                    MethodTypeDesc.of(ConstantDescs.CD_double)).dreturn();
                                } else {
                                    code.checkcast(answer).areturn();
                                }
                            });
                        }
                    });
            Class<?> type = MethodHandles.lookup().defineHiddenClass(made, false).lookupClass();
            LivePlayer player = Players.allocate(LivePlayer.class);
            Field bukkit = LivePlayer.class.getDeclaredField("bukkit");
            bukkit.setAccessible(true);
            bukkit.set(player, Players.allocate(type));
            return player;
        }
    }

    @Test
    void thePlaceOfAPlayerIsTheOneOfItsBukkitPlayer() throws ReflectiveOperationException {
        LivePlayer player = Made.player();
        assertEquals(new Vec3(40.5, 70, -8.5), player.position());
        assertEquals(40.5, player.getX());
        assertEquals(-9, player.getBlockZ());
        assertEquals(new BlockPos(40, 70, -9), player.blockPosition());
        assertEquals(new ChunkPos(2, -1), player.chunkPosition());
        assertEquals(new AABB(40.2, 70, -8.8, 40.8, 71.8, -8.2), player.getBoundingBox());
        assertEquals(71.62, player.getEyeY(), 0.001);
        assertEquals(1.62F, player.getEyeHeight());
        assertEquals(9, player.distanceToSqr(40.5, 73, -8.5), 0.001);
    }

    @Test
    void theEffectsOfAPlayerAreTheOnesOfItsBukkitPlayer() throws ReflectiveOperationException {
        LivePlayer player = Made.player();
        assertEquals(1, player.getActiveEffects().size());
        assertTrue(player.hasEffect(MobEffects.SPEED));
        assertFalse(player.hasEffect(MobEffects.JUMP_BOOST));
        assertEquals(new MobEffectInstance(MobEffects.SPEED, 200, 1, true, false, true),
                player.getEffect(MobEffects.SPEED));
        assertEquals(new PotionEffect(PotionEffectType.SPEED, 200, 1, true, false, true),
                PlayerActs.effect(player.getEffect(MobEffects.SPEED)));
    }

    @Test
    void aPlayerWithoutRidersHasNone() throws ReflectiveOperationException {
        LivePlayer player = Made.player();
        assertTrue(player.getPassengers().isEmpty());
        assertEquals(null, player.getFirstPassenger());
        assertFalse(player.getIndirectPassengers().iterator().hasNext());
    }
}
