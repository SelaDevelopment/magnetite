# Structure placement

Structure starts and block placement live in `magnetite-worldgen` under `structure`.

## Calling order

1. Run the noise stage. Install `StructureGenerator::beardifier_for(chunk)` as the user sampler `ContextKey::Beardifier` before sampling the final density, or call `noise_chunk` for a ready made noise chunk and heightmaps.
2. Run surface rules and carvers.
3. At decoration time call `place_structure_with` for each structure of the current generation step, in registry order. It seeds the random like vanilla decoration.

## Saved starts

Chunk generation makes its generator with `StructureGenerator::for_world` and gives it the starts of saved chunks through `set_saved_starts`. A chunk that was saved with structure starts keeps them, other chunks get their starts from the seed.

## Side data

Placement returns a `Placed` value. It holds block entities with full data such as loot table and loot seed or spawner entity, entity spawns, scheduled block and fluid ticks, `spill`, the block writes that land in the eight chunks around the placed chunk, and `post`, the positions to post process. The caller routes block entities, ticks and spill by position.

## Terrain provider

Pieces read heights and blocks outside the chunk through the `HeightProvider` trait. The provider should return the generation heightmaps after the terrain stage including carvers. `StructureGenerator` implements it with the noise stage only.

## Features inside structures

Jigsaw feature elements run through the `FeatureRunner` of the caller. Chunk decoration passes one, callers without one skip these elements.
