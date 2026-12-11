# Structure placement

Structure starts and block placement live in `magnetite-worldgen` under `structure`.

## Calling order

1. Run the noise stage. Install `StructureGenerator::beardifier_for(chunk)` as the user sampler `ContextKey::Beardifier` before sampling the final density, or call `noise_chunk` for a ready made noise chunk and heightmaps.
2. Run surface rules and carvers.
3. At decoration time call `place_structures(chunk, provider, placed)`. It orders structures by generation step and registry index and seeds the random like vanilla decoration.

## Side data

Placement returns a `Placed` value. It holds block entities with full data such as loot table and loot seed or spawner entity, entity spawns, and `spill`, the block writes that land in the eight chunks around the placed chunk. The caller routes block entities and spill by position.

## Terrain provider

Pieces read heights and blocks outside the chunk through the `HeightProvider` trait. The provider should return the generation heightmaps after the terrain stage including carvers. `StructureGenerator` implements it with the noise stage only.

## Features inside structures

Jigsaw feature elements are skipped, they belong to the feature stage.
