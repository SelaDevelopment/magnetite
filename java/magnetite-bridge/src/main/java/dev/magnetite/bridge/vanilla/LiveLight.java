package dev.magnetite.bridge.vanilla;

import dev.magnetite.bridge.ServerThread;
import dev.magnetite.bridge.world.LevelAccess;
import net.minecraft.core.BlockPos;
import net.minecraft.core.SectionPos;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.LightLayer;
import net.minecraft.world.level.chunk.DataLayer;
import net.minecraft.world.level.lighting.LayerLightEventListener;

/** The light of a world read from Rust. */
record LiveLight(WorldLevel level, LightLayer layer) implements LayerLightEventListener {

    // Sky and block light take turns.
    private static final int KINDS = 2;

    /** Returns a copy of the light of a section. */
    @Override
    public DataLayer getDataLayerData(SectionPos pos) {
        int index = pos.y() - level.getMinSectionY();
        byte[][] all = ServerThread.ask(() -> LevelAccess.light(level.getWorld(), pos.x(), pos.z()));
        int at = index * KINDS + (layer == LightLayer.SKY ? 0 : 1);
        boolean known = all != null && at >= 0 && at < all.length && all[at].length == DataLayer.SIZE;
        return known ? new DataLayer(all[at].clone()) : new DataLayer();
    }

    @Override
    public int getLightValue(BlockPos pos) {
        return level.getBrightness(layer, pos);
    }

    @Override
    public void checkBlock(BlockPos pos) {
        // Rust lights every block that changes.
    }

    @Override
    public boolean hasLightWork() {
        return false;
    }

    @Override
    public int runLightUpdates() {
        return 0;
    }

    @Override
    public void updateSectionStatus(SectionPos pos, boolean empty) {
        // Rust lights every block that changes.
    }

    @Override
    public void setLightEnabled(ChunkPos pos, boolean enabled) {
        // Rust lights every chunk.
    }

    @Override
    public void propagateLightSources(ChunkPos pos) {
        // Rust lights every chunk.
    }
}
