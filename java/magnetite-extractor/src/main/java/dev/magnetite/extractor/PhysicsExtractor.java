package dev.magnetite.extractor;

import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Holder;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.tags.FluidTags;
import net.minecraft.world.entity.EntityDimensions;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.ai.attributes.Attribute;
import net.minecraft.world.entity.ai.attributes.AttributeSupplier;
import net.minecraft.world.entity.ai.attributes.DefaultAttributes;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.material.FluidState;
import net.minecraft.world.level.pathfinder.PathComputationType;
import net.minecraft.world.phys.AABB;
import net.minecraft.world.phys.shapes.CollisionContext;
import net.minecraft.world.phys.shapes.VoxelShape;

/** Dumps entity type sizes, block physics and item stack limits. */
public final class PhysicsExtractor {
    private PhysicsExtractor() {}

    /** Writes all physics tables. */
    public static void writeAll(Path out) throws Exception {
        writeEntityTypes(out);
        writeBlockPhysics(out);
        writeItems(out);
    }

    /** Entity type sizes. */
    @SuppressWarnings("unchecked")
    private static void writeEntityTypes(Path out) throws Exception {
        JsonObject root = new JsonObject();
        for (EntityType<?> type : BuiltInRegistries.ENTITY_TYPE) {
            EntityDimensions dims = type.getDimensions();
            JsonObject t = new JsonObject();
            t.addProperty("id", BuiltInRegistries.ENTITY_TYPE.getId(type));
            t.addProperty("width", type.getWidth());
            t.addProperty("height", type.getHeight());
            t.addProperty("eye_height", dims.eyeHeight());
            t.addProperty("client_tracking_range", type.clientTrackingRange());
            t.addProperty("update_interval", type.updateInterval());
            t.addProperty("track_deltas", type.trackDeltas());
            t.addProperty("category", type.getCategory().getSerializedName());
            t.addProperty("fire_immune", type.fireImmune());
            t.addProperty("summonable", type.canSummon());
            if (DefaultAttributes.hasSupplier(type)) {
                AttributeSupplier supplier = DefaultAttributes.getSupplier((EntityType<? extends LivingEntity>) type);
                JsonObject attrs = new JsonObject();
                BuiltInRegistries.ATTRIBUTE.listElements().forEach(holder -> {
                    Holder<Attribute> h = holder;
                    if (supplier.hasAttribute(h)) {
                        attrs.addProperty(holder.key().identifier().toString(), supplier.getBaseValue(h));
                    }
                });
                t.add("attributes", attrs);
            }
            root.add(BuiltInRegistries.ENTITY_TYPE.getKey(type).toString(), t);
        }
        Json.write(out.resolve("entity_types.json"), root);
    }

    /** Collision boxes, flags, light and fluid per block state. */
    @SuppressWarnings("deprecation")
    private static void writeBlockPhysics(Path out) throws Exception {
        JsonObject blocks = new JsonObject();
        for (Block block : BuiltInRegistries.BLOCK) {
            JsonObject b = new JsonObject();
            b.addProperty("friction", block.getFriction());
            b.addProperty("speed_factor", block.getSpeedFactor());
            b.addProperty("jump_factor", block.getJumpFactor());
            b.addProperty("bounce", block.getBounceRestitution());
            blocks.add(BuiltInRegistries.BLOCK.getKey(block).toString(), b);
        }

        Map<String, Integer> shapeIndex = new HashMap<>();
        List<JsonArray> shapes = new ArrayList<>();
        int count = 0;
        for (BlockState ignored : Block.BLOCK_STATE_REGISTRY) {
            count++;
        }
        JsonArray states = new JsonArray();
        for (int id = 0; id < count; id++) {
            BlockState state = Block.BLOCK_STATE_REGISTRY.byId(id);
            VoxelShape shape;
            try {
                shape = state.getCollisionShape(EmptyBlockGetter.INSTANCE, BlockPos.ZERO, CollisionContext.empty());
            } catch (RuntimeException e) {
                shape = state.getCollisionShape(EmptyBlockGetter.INSTANCE, BlockPos.ZERO);
            }
            // The boxes of a block that stands off its place lie in the middle.
            shape = shape.move(state.getOffset(BlockPos.ZERO).reverse());
            JsonArray boxes = new JsonArray();
            for (AABB box : shape.toAabbs()) {
                JsonArray a = new JsonArray();
                a.add(box.minX);
                a.add(box.minY);
                a.add(box.minZ);
                a.add(box.maxX);
                a.add(box.maxY);
                a.add(box.maxZ);
                boxes.add(a);
            }
            String key = boxes.toString();
            Integer index = shapeIndex.get(key);
            if (index == null) {
                index = shapes.size();
                shapeIndex.put(key, index);
                shapes.add(boxes);
            }
            int flags = 0;
            if (state.isSolid()) {
                flags |= 1;
            }
            if (state.isSolidRender()) {
                flags |= 2;
            }
            if (state.canBeReplaced()) {
                flags |= 4;
            }
            if (state.isAir()) {
                flags |= 8;
            }
            if (state.hasLargeCollisionShape()) {
                flags |= 16;
            }
            if (state.isPathfindable(PathComputationType.LAND)) {
                flags |= 32;
            }
            if (state.isPathfindable(PathComputationType.WATER)) {
                flags |= 64;
            }
            FluidState fluid = state.getFluidState();
            int fluidKind = 0;
            if (fluid.is(FluidTags.WATER)) {
                fluidKind = 1;
            } else if (fluid.is(FluidTags.LAVA)) {
                fluidKind = 2;
            }
            JsonArray s = new JsonArray();
            s.add(index);
            s.add(flags);
            s.add(state.getLightEmission());
            s.add(fluidKind);
            s.add(fluid.isEmpty() ? 0.0f : fluid.getOwnHeight());
            states.add(s);
        }
        JsonArray shapeList = new JsonArray();
        shapes.forEach(shapeList::add);

        JsonObject root = new JsonObject();
        root.add("blocks", blocks);
        root.add("shapes", shapeList);
        root.add("states", states);
        Json.write(out.resolve("block_physics.json"), root);
    }

    /** Max stack size per item. */
    private static void writeItems(Path out) throws Exception {
        JsonObject root = new JsonObject();
        for (Item item : BuiltInRegistries.ITEM) {
            JsonObject i = new JsonObject();
            i.addProperty("id", BuiltInRegistries.ITEM.getId(item));
            i.addProperty("max_stack_size", new ItemStack(item).getMaxStackSize());
            root.add(BuiltInRegistries.ITEM.getKey(item).toString(), i);
        }
        Json.write(out.resolve("items.json"), root);
    }
}
