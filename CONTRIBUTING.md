# Contributing Guidelines

## 1. Independent Implementation & Licensing Integrity

- Never commit proprietary binaries, icons, screenshots, or reference outputs.
- Place any personal real-world output files for local testing inside `tests/local-fixtures/` (gitignored; automated tests skip cleanly when absent).

1. **No Proprietary Code or Assets:** Never copy, extract, or commit proprietary GaussView executables, DLLs, icons, images, fragment files, or decompiled pseudocode into this repository.
2. **No Quantum Chemistry Engines:** Keep computational chemistry solvers out of scope. Integration with external solvers must go strictly through `external-engine-adapter`.
3. **Dependency Hygiene:** Every new crate in `Cargo.toml` must pass `cargo-deny` license and security checks and be justified for maintenance status, platform support, and scientific suitability.

## 2. Engineering & Testing Standards

- **Separation of Crates:** Keep `molecule-model` / `molecular-geometry` free of UI and `wgpu` dependencies.
- **Data Integrity:** Never silently drop fields on import/export; emit explicit warnings for lossy format conversions.
- **Test Coverage:** All new geometry math, parsers, and UI state transitions must ship with unit/round-trip tests (see [TESTING_STRATEGY.md](TESTING_STRATEGY.md)).
- **Status Discipline:** Update [FEATURE_INVENTORY.md](FEATURE_INVENTORY.md) honestly (`Specified` -> `Implementing` -> `Implemented` -> `Tested` -> `Validated`). Never mark a feature complete merely because UI widgets exist.
