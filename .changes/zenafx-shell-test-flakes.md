## zenafx

### Fixed

- Hold the platform and text-engine locks together across frame generation and display-list inspection or rasterization (`GuestScene::with_frame` and `Scene::with_frame_text`), preventing a race where background guest updates could free a `TextRunId` before the frame reader finished using it.
- Share `zenafx::loader::engine` per debug mode and cache compiled components in memory and beside `.wasm` files (`.zenafx.cwasm`), eliminating redundant parallel Cranelift compilations across scenes and integration tests.
