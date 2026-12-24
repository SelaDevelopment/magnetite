package dev.magnetite.bridge.vanilla;

import ca.spottedleaf.moonrise.patches.chunk_system.level.entity.EntityLookup;
import java.lang.classfile.ClassFile;
import java.lang.classfile.ClassModel;
import java.lang.classfile.ClassTransform;
import java.lang.classfile.CodeBuilder;
import java.lang.classfile.CodeElement;
import java.lang.classfile.CodeModel;
import java.lang.classfile.CodeTransform;
import java.lang.classfile.FieldModel;
import java.lang.classfile.Label;
import java.lang.classfile.MethodModel;
import java.lang.constant.ClassDesc;
import java.lang.constant.ConstantDescs;
import java.lang.constant.MethodTypeDesc;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.VarHandle;
import java.util.Collection;
import java.util.Map;
import java.util.Set;
import java.util.function.Consumer;
import java.util.function.IntConsumer;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.chunk.ChunkAccess;

/** Adds the members Paper gives to levels and chunks. */
public final class ServerMembers {

    private static final String CHUNKS = "net/minecraft/world/level/chunk/";
    private static final int OPEN = ClassFile.ACC_PUBLIC;
    private static final int SHARED = ClassFile.ACC_PUBLIC | ClassFile.ACC_STATIC;

    private static final ClassDesc INT = ConstantDescs.CD_int;
    private static final ClassDesc FLAG = ConstantDescs.CD_boolean;
    private static final ClassDesc HERE = ClassDesc.of("dev.magnetite.bridge.vanilla.ServerMembers");
    private static final ClassDesc READS = ClassDesc.of("dev.magnetite.bridge.vanilla.SectionReads");
    private static final ClassDesc LEVEL = ClassDesc.of("net.minecraft.world.level.Level");
    private static final ClassDesc SERVER_LEVEL = ClassDesc.of("net.minecraft.server.level.ServerLevel");
    private static final ClassDesc CACHE = ClassDesc.of("net.minecraft.server.level.ServerChunkCache");
    private static final ClassDesc TICKET = ClassDesc.of("net.minecraft.server.level.TicketType");
    private static final ClassDesc POS = ClassDesc.of("net.minecraft.world.level.ChunkPos");
    private static final ClassDesc CHUNK = ClassDesc.of("net.minecraft.world.level.chunk.LevelChunk");
    private static final ClassDesc ACCESS = ClassDesc.of("net.minecraft.world.level.chunk.ChunkAccess");
    private static final ClassDesc SECTION = ClassDesc.of("net.minecraft.world.level.chunk.LevelChunkSection");
    private static final ClassDesc CONTAINER = ClassDesc.of("net.minecraft.world.level.chunk.PalettedContainer");
    private static final ClassDesc READ_ONLY = ClassDesc.of("net.minecraft.world.level.chunk.PalettedContainerRO");
    private static final ClassDesc LOOKUP =
            ClassDesc.of("ca.spottedleaf.moonrise.patches.chunk_system.level.entity.EntityLookup");
    private static final ClassDesc REASON = ClassDesc.of("org.bukkit.event.entity.CreatureSpawnEvent$SpawnReason");
    private static final MethodTypeDesc RELIGHT = MethodTypeDesc.of(INT, ClassDesc.of("java.util.Collection"),
            ClassDesc.of("java.util.function.Consumer"), ClassDesc.of("java.util.function.IntConsumer"));
    private static final MethodTypeDesc TICKETS = MethodTypeDesc.of(ConstantDescs.CD_void, TICKET, POS, INT);
    private static final ClassDesc TEMPORARY = ClassDesc.of("dev.magnetite.bridge.vanilla.TemporaryLevels");
    private static final ClassDesc OVERRIDES =
            ClassDesc.of("io.papermc.paper.world.saveddata.PaperLevelOverrides");
    private static final ClassDesc CONFIG = ClassDesc.of("io.papermc.paper.configuration.WorldConfiguration");
    private static final ClassDesc LOADED = ClassDesc.of("io.papermc.paper.world.PaperWorldLoader$LoadedWorldData");
    private static final ClassDesc SETTINGS = ClassDesc.of("net.minecraft.world.level.levelgen.WorldGenSettings");
    private static final ClassDesc DIMENSIONS = ClassDesc.of("net.minecraft.world.level.levelgen.WorldDimensions");
    private static final ClassDesc STORAGE = ClassDesc.of("net.minecraft.world.level.storage.SavedDataStorage");
    private static final ClassDesc ENVIRONMENT = ClassDesc.of("org.bukkit.World$Environment");
    private static final ClassDesc GENERATOR = ClassDesc.of("org.bukkit.generator.ChunkGenerator");
    private static final ClassDesc BIOMES = ClassDesc.of("org.bukkit.generator.BiomeProvider");
    private static final ClassDesc FILE = ClassDesc.of("java.io.File");
    private static final ClassDesc KEY = ClassDesc.of("net.minecraft.resources.ResourceKey");
    // How Paper makes a level.
    private static final MethodTypeDesc MADE = MethodTypeDesc.of(ConstantDescs.CD_void,
            ClassDesc.of("net.minecraft.server.MinecraftServer"), ClassDesc.of("java.util.concurrent.Executor"),
            ClassDesc.of("net.minecraft.world.level.storage.LevelStorageSource$LevelStorageAccess"), SETTINGS, KEY,
            ClassDesc.of("net.minecraft.world.level.dimension.LevelStem"), ConstantDescs.CD_List, FLAG, KEY,
            ENVIRONMENT, GENERATOR, BIOMES, STORAGE, LOADED);
    // What a section asks instead of its counters.
    private static final Map<String, String> COUNTED = Map.of("hasOnlyAir", "empty", "hasFluid", "wet",
            "isRandomlyTickingBlocks", "ticks", "isRandomlyTickingFluids", "fluidTicks");

    private ServerMembers() {
    }

    /** The added fields. */
    private static final class Fields {

        static final VarHandle X;
        static final VarHandle Z;

        static {
            try {
                MethodHandles.Lookup lookup = MethodHandles.publicLookup();
                X = lookup.findVarHandle(ChunkAccess.class, "locX", int.class);
                Z = lookup.findVarHandle(ChunkAccess.class, "locZ", int.class);
            } catch (ReflectiveOperationException e) {
                throw new ExceptionInInitializerError(e);
            }
        }
    }

    /** Adds the members to the classes before they load. */
    static void add(ClassPatch patch) {
        patch.add("net/minecraft/world/level/Level", ServerMembers::level);
        patch.add("net/minecraft/server/level/ServerLevel", ServerMembers::world);
        patch.add("net/minecraft/world/entity/Entity", ServerMembers::entity);
        patch.add("net/minecraft/world/level/levelgen/WorldGenSettings", ServerMembers::settings);
        patch.add("net/minecraft/server/level/ServerChunkCache", ServerMembers::cache);
        patch.add("net/minecraft/server/level/ThreadedLevelLightEngine", ServerMembers::light);
        patch.add("net/minecraft/world/level/storage/SavedDataStorage", ServerMembers::storage);
        patch.add("net/minecraft/world/level/storage/PlayerDataStorage", ServerMembers::players);
        patch.add(CHUNKS + "ChunkAccess", ServerMembers::access);
        patch.add(CHUNKS + "LevelChunk", ServerMembers::chunk);
        patch.add(CHUNKS + "LevelChunkSection", ServerMembers::section);
        patch.add(CHUNKS + "PalettedContainer", ServerMembers::container);
    }

    /** Tells a chunk its place. */
    static void place(ChunkAccess chunk, int x, int z) {
        Fields.X.set(chunk, x);
        Fields.Z.set(chunk, z);
    }

    /** Returns the entities of a level by chunk. */
    public static EntityLookup lookup(Level level) {
        if (level instanceof WorldLevel live) {
            return live.entityLookup();
        }
        throw new IllegalStateException("The level belongs to no world of this server");
    }

    /** Reports chunks as lit. Rust lights every block that changes. */
    public static int relight(Collection<ChunkPos> chunks, Consumer<ChunkPos> each, IntConsumer done) {
        Set<ChunkPos> all = Set.copyOf(chunks);
        if (each != null) {
            all.forEach(each);
        }
        if (done != null) {
            done.accept(all.size());
        }
        return all.size();
    }

    private static byte[] change(byte[] original, ClassTransform change) {
        ClassModel model = ClassFile.of().parse(original);
        return ClassFile.of().transformClass(model, change);
    }

    private static byte[] level(byte[] original) {
        return change(original, ClassTransform.endHandler(type -> type
                .withMethodBody("moonrise$getEntityLookup", MethodTypeDesc.of(LOOKUP), OPEN,
                        code -> code.aload(0).invokestatic(HERE, "lookup", MethodTypeDesc.of(LOOKUP, LEVEL))
                                .areturn())
                .withField("paperConfig", CONFIG, ClassFile.ACC_PRIVATE)
                .withMethodBody("paperConfig", MethodTypeDesc.of(CONFIG), OPEN,
                        code -> code.aload(0).getfield(LEVEL, "paperConfig", CONFIG).areturn())
                .withMethodBody(ConstantDescs.INIT_NAME, MethodTypeDesc.of(ConstantDescs.CD_void, LOADED),
                        ClassFile.ACC_PROTECTED, code -> code.aload(0).invokespecial(ConstantDescs.CD_Object,
                                ConstantDescs.INIT_NAME, ConstantDescs.MTD_void).return_())
                .withField("captureBlockStates", FLAG, OPEN).withField("captureTreeGeneration", FLAG, OPEN)
                .withField("capturedBlockStates", ConstantDescs.CD_Map, OPEN)
                .withField("capturedBlockEntities", ConstantDescs.CD_Map, OPEN)));
    }

    private static byte[] world(byte[] original) {
        ClassDesc progress = ClassDesc.of("net.minecraft.util.ProgressListener");
        ClassTransform open = (type, element) -> {
            if (element instanceof FieldModel field && field.fieldName().equalsString("serverLevelData")) {
                type.withField("serverLevelData", field.fieldTypeSymbol(), OPEN);
            } else {
                type.with(element);
            }
        };
        return change(original, open.andThen(ClassTransform.endHandler(type -> type.withMethodBody("getMinecraftWorld",
                MethodTypeDesc.of(SERVER_LEVEL), OPEN, code -> code.aload(0).areturn())
                .withField("serverLevelData", OVERRIDES, OPEN).withField("worldGenSettings", SETTINGS, OPEN)
                .withMethodBody("save", MethodTypeDesc.of(ConstantDescs.CD_void, progress, FLAG, FLAG, FLAG), OPEN,
                        code -> code.aload(0).aload(1).iload(2).iload(3).invokevirtual(SERVER_LEVEL, "save",
                                MethodTypeDesc.of(ConstantDescs.CD_void, progress, FLAG, FLAG)).return_())
                .withMethodBody(ConstantDescs.INIT_NAME, MADE, OPEN, code -> code.aload(0).aconst_null()
                        .invokespecial(LEVEL, ConstantDescs.INIT_NAME, MethodTypeDesc.of(ConstantDescs.CD_void, LOADED))
                        .aload(0).aload(4).aload(10).aload(11).aload(12).aload(13).aload(14)
                        .invokestatic(TEMPORARY, "open", MethodTypeDesc.of(ConstantDescs.CD_void, SERVER_LEVEL,
                                SETTINGS, ENVIRONMENT, GENERATOR, BIOMES, STORAGE, LOADED)).return_()))));
    }

    private static byte[] settings(byte[] original) {
        return change(original, (type, element) -> {
            if (element instanceof MethodModel method && method.methodName().equalsString("dimensions")) {
                type.withMethodBody("dimensions", MethodTypeDesc.of(DIMENSIONS), OPEN,
                        code -> code.aload(0).getfield(SETTINGS, "dimensions", DIMENSIONS)
                                .invokestatic(TEMPORARY, "dimensions", MethodTypeDesc.of(DIMENSIONS, DIMENSIONS))
                                .areturn());
            } else {
                type.with(element);
            }
        });
    }

    private static byte[] entity(byte[] original) {
        return change(original, ClassTransform.endHandler(type -> type.withField("spawnReason", REASON, OPEN)
                .withField("generation", FLAG, OPEN)));
    }

    // The chunk source has no tickets of its own.
    private static byte[] cache(byte[] original) {
        MethodTypeDesc future = MethodTypeDesc.of(ClassDesc.of("java.util.concurrent.CompletableFuture"), INT, INT,
                ClassDesc.of("net.minecraft.world.level.chunk.status.ChunkStatus"), FLAG);
        ClassTransform asked = (type, element) -> {
            if (element instanceof MethodModel method && method.methodName().equalsString("getChunkFutureMainThread")) {
                type.withMethodBody("getChunkFutureMainThread", future, method.flags().flagsMask(),
                        code -> code.aload(0).iload(1).iload(2).aload(3).iload(4)
                                .invokevirtual(CACHE, "getChunkFuture", future).areturn());
            } else if (element instanceof MethodModel method
                    && method.methodName().equalsString("runDistanceManagerUpdates")) {
                type.withMethodBody("runDistanceManagerUpdates", MethodTypeDesc.of(FLAG), method.flags().flagsMask(),
                        code -> code.iconst_0().ireturn());
            } else {
                type.with(element);
            }
        };
        return change(original, asked.andThen(ClassTransform.endHandler(type -> {
            for (String name : new String[] {"getChunkAtIfCachedImmediately", "getChunkAtIfLoadedImmediately"}) {
                type.withMethodBody(name, MethodTypeDesc.of(CHUNK, INT, INT), OPEN, code -> code.aload(0).iload(1)
                        .iload(2).invokevirtual(CACHE, "getChunkNow", MethodTypeDesc.of(CHUNK, INT, INT)).areturn());
            }
            type.withMethodBody("getChunkAtImmediately", MethodTypeDesc.of(ACCESS, INT, INT), OPEN,
                    code -> code.aload(0).iload(1).iload(2)
                            .invokevirtual(CACHE, "getChunkNow", MethodTypeDesc.of(CHUNK, INT, INT)).areturn());
            type.withMethodBody("close", MethodTypeDesc.of(ConstantDescs.CD_void, FLAG), OPEN,
                    code -> code.aload(0).invokevirtual(CACHE, "close", ConstantDescs.MTD_void).return_());
            type.withMethodBody("addTicketAtLevel", TICKETS, OPEN, code -> code.aload(0).aload(1).aload(2).iload(3)
                    .invokevirtual(CACHE, "addTicketWithRadius", TICKETS).return_());
            type.withMethodBody("removeTicketAtLevel", TICKETS, OPEN, code -> code.aload(0).aload(1).aload(2)
                    .iload(3).invokevirtual(CACHE, "removeTicketWithRadius", TICKETS).return_());
        })));
    }

    // Paper opens the cache of the storage.
    private static byte[] storage(byte[] original) {
        return change(original, (type, element) -> {
            if (element instanceof FieldModel field && field.fieldName().equalsString("cache")) {
                type.withField("cache", ConstantDescs.CD_Map, OPEN | ClassFile.ACC_FINAL);
            } else {
                type.with(element);
            }
        });
    }

    private static byte[] players(byte[] original) {
        ClassDesc owner = ClassDesc.of("net.minecraft.world.level.storage.PlayerDataStorage");
        return change(original, ClassTransform.endHandler(type -> type
                .withMethodBody("getPlayerDir", MethodTypeDesc.of(FILE), OPEN,
                        code -> code.aload(0).getfield(owner, "playerDir", FILE).areturn())));
    }

    private static byte[] light(byte[] original) {
        return change(original, ClassTransform.endHandler(type -> type
                .withMethodBody("starlight$serverRelightChunks", RELIGHT, OPEN, code -> code.aload(1).aload(2)
                        .aload(3).invokestatic(HERE, "relight", RELIGHT).ireturn())));
    }

    private static byte[] access(byte[] original) {
        return change(original, ClassTransform.endHandler(type -> type.withField("locX", INT, OPEN)
                .withField("locZ", INT, OPEN)));
    }

    private static byte[] chunk(byte[] original) {
        return change(original, ClassTransform.endHandler(type -> type.withField("mustNotSave", FLAG, OPEN)));
    }

    private static byte[] container(byte[] original) {
        ClassDesc packed = ClassDesc.of("net.minecraft.world.level.chunk.PalettedContainerRO$PackedData");
        ClassDesc strategy = ClassDesc.of("net.minecraft.world.level.chunk.Strategy");
        ClassDesc result = ClassDesc.of("com.mojang.serialization.DataResult");
        return change(original, ClassTransform.endHandler(type -> type.withMethodBody("unpack",
                MethodTypeDesc.of(result, strategy, packed, ConstantDescs.CD_Object,
                        ConstantDescs.CD_Object.arrayType()),
                SHARED, code -> code.aload(0).aload(1)
                        .invokestatic(CONTAINER, "unpack", MethodTypeDesc.of(result, strategy, packed)).areturn())));
    }

    // Sections whose blocks live in Rust look there.
    private static byte[] section(byte[] original) {
        ClassTransform fields = (type, element) -> {
            if (element instanceof FieldModel field && field.fieldName().equalsString("states")) {
                type.withField("states", CONTAINER, ClassFile.ACC_PRIVATE);
            } else if (element instanceof MethodModel method && method.methodName().equalsString("getStates")) {
                type.withMethodBody("getStates", MethodTypeDesc.of(CONTAINER), OPEN,
                        code -> code.aload(0).getfield(SECTION, "states", CONTAINER)
                                .invokestatic(READS, "fresh", MethodTypeDesc.of(CONTAINER, CONTAINER)).areturn());
            } else if (element instanceof MethodModel method
                    && COUNTED.containsKey(method.methodName().stringValue())) {
                String answer = COUNTED.get(method.methodName().stringValue());
                type.transformMethod(method, (made, part) -> {
                    if (part instanceof CodeModel body) {
                        made.transformCode(body, first(answer));
                    } else {
                        made.with(part);
                    }
                });
            } else {
                type.with(element);
            }
        };
        ClassTransform more = ClassTransform.endHandler(type -> type.withMethodBody(ConstantDescs.INIT_NAME,
                MethodTypeDesc.of(ConstantDescs.CD_void, CONTAINER, CONTAINER), OPEN,
                code -> code.aload(0).aload(1).aload(2).invokespecial(SECTION, ConstantDescs.INIT_NAME,
                        MethodTypeDesc.of(ConstantDescs.CD_void, CONTAINER, READ_ONLY)).return_()));
        return change(original, fields.andThen(more));
    }

    private static CodeTransform first(String answer) {
        MethodTypeDesc question = MethodTypeDesc.of(FLAG, CONTAINER);
        return new CodeTransform() {
            @Override
            public void atStart(CodeBuilder code) {
                Label rest = code.newLabel();
                code.aload(0).getfield(SECTION, "states", CONTAINER).invokestatic(READS, "live", question).ifeq(rest)
                        .aload(0).getfield(SECTION, "states", CONTAINER).invokestatic(READS, answer, question)
                        .ireturn().labelBinding(rest);
            }

            @Override
            public void accept(CodeBuilder code, CodeElement element) {
                code.with(element);
            }
        };
    }
}
