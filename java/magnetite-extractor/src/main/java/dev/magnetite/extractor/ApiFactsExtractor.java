package dev.magnetite.extractor;

import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import it.unimi.dsi.fastutil.objects.Object2IntMap;
import java.lang.reflect.Field;
import java.nio.file.Path;
import java.util.Arrays;
import java.util.Set;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.HolderLookup;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.world.effect.MobEffect;
import net.minecraft.world.entity.ai.attributes.Attribute;
import net.minecraft.world.item.BlockItem;
import net.minecraft.world.item.Item;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.FireBlock;
import net.minecraft.world.level.block.SupportType;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.entity.BlockEntityType;
import net.minecraft.world.level.block.entity.BlockEntityTypes;
import net.minecraft.world.level.block.state.BlockBehaviour;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.gameevent.vibrations.VibrationSystem;

/** Dumps registry facts that plugins can ask for and that no data file holds. */
public final class ApiFactsExtractor {

    private static final Set<String> INTERACTIONS = Set.of("useWithoutItem", "useItemOn");

    private ApiFactsExtractor() {}

    /** Writes api_facts.json. */
    public static void write(Path out, VanillaContext ctx) throws Exception {
        JsonObject root = new JsonObject();
        root.add("mob_effect", effects());
        root.add("attribute", attributes());
        root.add("game_event", gameEvents());
        root.add("item", items());
        root.add("block", blocks());
        root.add("states", states());
        root.add("renames", RenamesExtractor.renames());
        root.add("block_entity", blockEntities(ctx.registries().compositeAccess()));
        root.add("entity_type", EntityFactsExtractor.facts(ctx.registries().compositeAccess()));
        Json.write(out.resolve("api_facts.json"), root);
    }

    // What a new block entity saves by type.
    private static JsonObject blockEntities(HolderLookup.Provider registries) {
        JsonObject all = new JsonObject();
        for (BlockEntityType<?> type : BuiltInRegistries.BLOCK_ENTITY_TYPE) {
            // A moving block only exists while a piston pushes it.
            if (type == BlockEntityTypes.PISTON) {
                continue;
            }
            for (Block block : BuiltInRegistries.BLOCK) {
                if (type.isValid(block.defaultBlockState())) {
                    BlockEntity made = type.create(BlockPos.ZERO, block.defaultBlockState());
                    JsonObject o = new JsonObject();
                    o.addProperty("saved", made.saveCustomOnly(registries).toString());
                    all.add(BuiltInRegistries.BLOCK_ENTITY_TYPE.getKey(type).toString(), o);
                    break;
                }
            }
        }
        return all;
    }

    private static JsonObject effects() {
        JsonObject all = new JsonObject();
        for (MobEffect effect : BuiltInRegistries.MOB_EFFECT) {
            JsonObject o = new JsonObject();
            o.addProperty("category", effect.getCategory().name());
            o.addProperty("color", effect.getColor());
            o.addProperty("instant", effect.isInstantaneous());
            JsonArray modifiers = new JsonArray();
            effect.createModifiers(0, (attribute, modifier) -> {
                JsonObject m = new JsonObject();
                m.addProperty("attribute", attribute.getRegisteredName());
                m.addProperty("id", modifier.id().toString());
                m.addProperty("amount", modifier.amount());
                m.addProperty("operation", modifier.operation().name());
                modifiers.add(m);
            });
            o.add("modifiers", modifiers);
            all.add(BuiltInRegistries.MOB_EFFECT.getKey(effect).toString(), o);
        }
        return all;
    }

    private static JsonObject attributes() throws ReflectiveOperationException {
        Field sentiment = Attribute.class.getDeclaredField("sentiment");
        sentiment.setAccessible(true);
        JsonObject all = new JsonObject();
        for (Attribute attribute : BuiltInRegistries.ATTRIBUTE) {
            JsonObject o = new JsonObject();
            o.addProperty("default", attribute.getDefaultValue());
            o.addProperty("sentiment", ((Enum<?>) sentiment.get(attribute)).name());
            o.addProperty("translation_key", attribute.getDescriptionId());
            all.add(BuiltInRegistries.ATTRIBUTE.getKey(attribute).toString(), o);
        }
        return all;
    }

    private static JsonObject gameEvents() {
        JsonObject all = new JsonObject();
        BuiltInRegistries.GAME_EVENT.listElements().forEach(event -> {
            JsonObject o = new JsonObject();
            o.addProperty("range", event.value().notificationRadius());
            o.addProperty("frequency", VibrationSystem.getGameEventFrequency(event));
            all.add(event.key().identifier().toString(), o);
        });
        return all;
    }

    private static JsonObject items() {
        JsonObject all = new JsonObject();
        for (Item item : BuiltInRegistries.ITEM) {
            JsonObject o = new JsonObject();
            o.addProperty("translation_key", item.getDescriptionId());
            if (item instanceof BlockItem placed) {
                o.addProperty("block", BuiltInRegistries.BLOCK.getKey(placed.getBlock()).toString());
            }
            var remainder = item.getCraftingRemainder();
            if (remainder != null) {
                o.addProperty("remainder", BuiltInRegistries.ITEM.getKey(remainder.item().value()).toString());
            }
            all.add(BuiltInRegistries.ITEM.getKey(item).toString(), o);
        }
        return all;
    }

    private static JsonObject blocks() throws ReflectiveOperationException {
        Field collision = BlockBehaviour.class.getDeclaredField("hasCollision");
        collision.setAccessible(true);
        Object2IntMap<?> ignite = fireOdds("igniteOdds");
        Object2IntMap<?> burn = fireOdds("burnOdds");
        JsonObject all = new JsonObject();
        for (Block block : BuiltInRegistries.BLOCK) {
            JsonObject o = new JsonObject();
            o.addProperty("translation_key", block.getDescriptionId());
            o.addProperty("collision", collision.getBoolean(block));
            o.addProperty("flammable", block.defaultBlockState().ignitedByLava());
            o.addProperty("ignite", ignite.getInt(block));
            o.addProperty("burn", burn.getInt(block));
            o.addProperty("interactable", interactable(block.getClass()));
            all.add(BuiltInRegistries.BLOCK.getKey(block).toString(), o);
        }
        return all;
    }

    private static Object2IntMap<?> fireOdds(String name) throws ReflectiveOperationException {
        Field odds = FireBlock.class.getDeclaredField(name);
        odds.setAccessible(true);
        return (Object2IntMap<?>) odds.get(Blocks.FIRE);
    }

    private static boolean interactable(Class<?> type) {
        for (Class<?> c = type; c != BlockBehaviour.class; c = c.getSuperclass()) {
            if (Arrays.stream(c.getDeclaredMethods()).anyMatch(m -> INTERACTIONS.contains(m.getName()))) {
                return true;
            }
        }
        return false;
    }

    // Three support bits for each face and the occlusion bit.
    private static JsonArray states() {
        JsonArray all = new JsonArray();
        for (int id = 0; id < Block.BLOCK_STATE_REGISTRY.size(); id++) {
            BlockState state = Block.BLOCK_STATE_REGISTRY.byId(id);
            int bits = state.canOcclude() ? 1 << 18 : 0;
            for (Direction face : Direction.values()) {
                for (SupportType support : SupportType.values()) {
                    if (state.isFaceSturdy(EmptyBlockGetter.INSTANCE, BlockPos.ZERO, face, support)) {
                        bits |= 1 << (face.ordinal() * 3 + support.ordinal());
                    }
                }
            }
            all.add(bits);
        }
        return all;
    }
}
