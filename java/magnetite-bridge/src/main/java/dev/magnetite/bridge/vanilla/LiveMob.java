package dev.magnetite.bridge.vanilla;

import com.destroystokyo.paper.entity.RangedEntity;
import com.destroystokyo.paper.entity.ai.Goal;
import dev.magnetite.bridge.entity.MobControls;
import dev.magnetite.bridge.server.MagnetiteMobGoals;
import java.util.List;
import net.minecraft.core.BlockPos;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.phys.Vec3;
import org.bukkit.Bukkit;
import org.bukkit.craftbukkit.entity.CraftEntity;
import org.bukkit.entity.Mob;
import org.bukkit.event.entity.EntityTargetEvent.TargetReason;
import org.bukkit.event.entity.EntityTargetLivingEntityEvent;
import org.bukkit.inventory.EquipmentSlot;
import org.jspecify.annotations.Nullable;

/** The mob of the server behind a plugin class. */
record LiveMob(Mob bukkit, MobControls controls) implements OwnControls.Real, OwnGoals.Real {

    LiveMob(Mob bukkit) {
        this(bukkit, new MobControls(bukkit.getEntityId()));
    }

    @Override
    public @Nullable LivingEntity target(@Nullable LivingEntity known) {
        org.bukkit.entity.LivingEntity now = bukkit.getTarget();
        if (now == null) {
            return null;
        }
        return known != null && LiveEntity.bukkit(known).getEntityId() == now.getEntityId() ? known
                : (LivingEntity) ((CraftEntity) now).getHandle();
    }

    @Override
    public void aim(@Nullable LivingEntity target) {
        org.bukkit.entity.LivingEntity to = target == null ? null
                : (org.bukkit.entity.LivingEntity) LiveEntity.bukkit(target);
        EntityTargetLivingEntityEvent event = new EntityTargetLivingEntityEvent(bukkit, to, reason(to));
        Bukkit.getPluginManager().callEvent(event);
        if (!event.isCancelled()) {
            bukkit.setTarget(event.getTarget());
        }
    }

    private TargetReason reason(org.bukkit.entity.@Nullable LivingEntity to) {
        org.bukkit.entity.LivingEntity last = bukkit.getTarget();
        if (to != null || last == null) {
            return TargetReason.UNKNOWN;
        }
        return last.isDead() ? TargetReason.TARGET_DIED : TargetReason.FORGOT_TARGET;
    }

    @Override
    public int @Nullable [] path() {
        return controls.path();
    }

    @Override
    public int @Nullable [] plan(BlockPos to, int reach) {
        return controls.plan(to.getX(), to.getY(), to.getZ(), reach, -1);
    }

    @Override
    public void follow(int[] path, double speed) {
        controls.follow(path, speed);
    }

    @Override
    public void stop() {
        controls.stop();
    }

    @Override
    public void look(Vec3 at, float turn, float tilt) {
        controls.look(at.x, at.y, at.z, turn, tilt);
    }

    @Override
    public void steer(Vec3 to, double speed) {
        controls.steer(to.x, to.y, to.z, speed);
    }

    @Override
    public void strafe(float forward, float left) {
        controls.strafe(forward, left);
    }

    @Override
    public void jump() {
        controls.jump();
    }

    @Override
    public void aggressive(boolean on) {
        bukkit.setAggressive(on);
    }

    @Override
    public void use(boolean main) {
        bukkit.startUsingItem(main ? EquipmentSlot.HAND : EquipmentSlot.OFF_HAND);
    }

    @Override
    public void release() {
        bukkit.clearActiveItem();
    }

    @Override
    public void strike(Entity target) {
        controls.strike(LiveEntity.bukkit(target));
    }

    @Override
    public boolean shoot(LivingEntity target, float power) {
        if (!(bukkit instanceof RangedEntity)) {
            return false;
        }
        controls.shoot(LiveEntity.bukkit(target), power);
        return true;
    }

    @Override
    public MobControls.@Nullable Hit hurtBy() {
        return controls.hurtBy();
    }

    @Override
    public List<MagnetiteMobGoals.Usual> usual() {
        return MagnetiteMobGoals.usual(bukkit);
    }

    @Override
    public void drop(List<Integer> uids) {
        MagnetiteMobGoals.drop(bukkit, uids);
    }

    @Override
    public void restore(int uid, int priority) {
        MagnetiteMobGoals.restore(bukkit, uid, priority);
    }

    @Override
    public void add(int priority, Goal<Mob> goal, boolean eachTick, boolean firm) {
        MagnetiteMobGoals.INSTANCE.addGoal(bukkit, priority, goal, eachTick, firm);
    }

    @Override
    public void remove(Goal<Mob> goal) {
        MagnetiteMobGoals.INSTANCE.removeGoal(bukkit, goal);
    }
}
