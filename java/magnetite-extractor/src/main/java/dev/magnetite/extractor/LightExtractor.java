package dev.magnetite.extractor;

import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import net.minecraft.core.Direction;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.lighting.LightEngine;
import net.minecraft.world.phys.AABB;
import net.minecraft.world.phys.shapes.Shapes;
import net.minecraft.world.phys.shapes.VoxelShape;

/** Dumps light dampening, emission, flags and light occlusion faces per block state. */
public final class LightExtractor {
    private LightExtractor() {}

    /** Writes the block light table. */
    public static void write(Path out) throws Exception {
        // Face ids are 0 for empty, 1 for a full face, then distinct partial faces.
        List<VoxelShape> reps = new ArrayList<>();
        List<Direction.Axis> axes = new ArrayList<>();
        JsonArray faces = new JsonArray();
        reps.add(Shapes.empty());
        reps.add(Shapes.block());
        axes.add(null);
        axes.add(null);
        faces.add(new JsonObject());
        faces.add(new JsonObject());
        Map<String, Integer> index = new HashMap<>();

        int count = 0;
        for (BlockState ignored : Block.BLOCK_STATE_REGISTRY) {
            count++;
        }
        JsonArray states = new JsonArray();
        for (int id = 0; id < count; id++) {
            BlockState state = Block.BLOCK_STATE_REGISTRY.byId(id);
            int flags = 0;
            if (state.propagatesSkylightDown()) {
                flags |= 1;
            }
            if (state.useShapeForLightOcclusion()) {
                flags |= 2;
            }
            if (state.canOcclude()) {
                flags |= 4;
            }
            JsonArray s = new JsonArray();
            s.add(state.getLightDampening());
            s.add(state.getLightEmission());
            s.add(flags);
            for (Direction d : Direction.values()) {
                VoxelShape face = LightEngine.getOcclusionShape(state, d);
                int fid;
                if (face.isEmpty()) {
                    fid = 0;
                } else if (Shapes.faceShapeOccludes(face, Shapes.empty())) {
                    fid = 1;
                } else {
                    JsonArray boxes = project(face, d.getAxis());
                    String key = d.getAxis() + boxes.toString();
                    Integer known = index.get(key);
                    if (known == null) {
                        known = reps.size();
                        index.put(key, known);
                        reps.add(face);
                        axes.add(d.getAxis());
                        JsonObject f = new JsonObject();
                        f.addProperty("axis", d.getAxis().getName());
                        f.add("boxes", boxes);
                        faces.add(f);
                    }
                    fid = known;
                }
                s.add(fid);
            }
            states.add(s);
        }

        // Pairs of partial faces on one axis whose union covers the whole face.
        JsonArray pairs = new JsonArray();
        for (int a = 2; a < reps.size(); a++) {
            for (int b = a; b < reps.size(); b++) {
                if (axes.get(a) == axes.get(b) && Shapes.faceShapeOccludes(reps.get(a), reps.get(b))) {
                    JsonArray p = new JsonArray();
                    p.add(a);
                    p.add(b);
                    pairs.add(p);
                }
            }
        }

        JsonObject root = new JsonObject();
        root.add("faces", faces);
        root.add("occluding_pairs", pairs);
        root.add("states", states);
        Json.write(out.resolve("block_light.json"), root);
    }

    // Boxes of a face shape in the plane across its axis.
    private static JsonArray project(VoxelShape face, Direction.Axis axis) {
        List<double[]> list = new ArrayList<>();
        for (AABB b : face.toAabbs()) {
            list.add(switch (axis) {
                case X -> new double[] {b.minY, b.minZ, b.maxY, b.maxZ};
                case Y -> new double[] {b.minX, b.minZ, b.maxX, b.maxZ};
                case Z -> new double[] {b.minX, b.minY, b.maxX, b.maxY};
            });
        }
        list.sort((p, q) -> {
            for (int i = 0; i < 4; i++) {
                int c = Double.compare(p[i], q[i]);
                if (c != 0) {
                    return c;
                }
            }
            return 0;
        });
        JsonArray out = new JsonArray();
        for (double[] b : list) {
            JsonArray a = new JsonArray();
            for (double v : b) {
                a.add(v);
            }
            out.add(a);
        }
        return out;
    }
}
