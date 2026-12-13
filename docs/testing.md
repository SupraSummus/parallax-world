# Testing

`cargo test` for the workspace's crates (`Cargo.toml`).
Commands are in `package.json`:

```bash
pnpm test                       # every crate's tests, but the worlds' checks over seeds
pnpm test:worlds                # every world's contract, directions, places and cost
cargo test -p parallax-native world::             # one crate's, by name
```

`pnpm test` leaves out the worlds' checks over seeds
(`keeps_the_contract::`, `turned::`, `even::` in each crate's `tests/checks.rs`),
most of the time testing takes;
only `worldgen/`, `ground/`, `worlds/` and `lattice/` change what they check.
`pnpm test:worlds` runs them, as CI always does;
one world's: `cargo test -p worlds --test checks valley`.

## Layout

| File | Covers |
|------|--------|
| `matter/src/tests.rs` | Matter's law: what falls, tumbles, sags, breaks, topples, slides and slumps; laws of the large measured against theory: a brick turning over about its middle axis, Amontons' friction, Hooke's and Poisson's laws, a beam ringing as fast as it sags, Greenhill's buckling, a rod breaking at its strength, soil flowing past its friction's angle; soil, and what threads find, alike by steps and by ticks (`Field::ticks`, [physics.md](physics.md)) |
| `native/src/view.rs` | Camera basis; a face's tangents cover every ray on screen it draws |
| `bake/src/face.rs`, `bake/src/lod.rs` | The 18 faces share out the rays, each to the nearest axis; a pick composes from anywhere in its box what one made there would; every site ahead is drawn at the finest level claiming it, and no ray meets a finer level after a coarser |
| `native/src/engine/chunks/`, `native/src/engine/chunks.rs` | The flat engine: cells said to hold nothing bake empty; the compositor's shader valid (naga); moving keeps most chunks; drawn on the GPU, culling, hiding cells and following changes leave the picture as it was, but for ties |
| `native/src/tests.rs` | The pointer's ray meets what the picture shows along it: the voxel that stops it, how far, the media before it and what they let through |
| `native/src/world.rs` | A world on one thread is as one on some; lit anew as one made so; tiles asked for alike whichever way they lie |
| `native/src/engine/voxels.rs` | Its shader valid as wgpu would find it, without a GPU (naga); the structs it shares laid out alike in WGSL and Rust |
| `lattice/src/lib.rs` | Tiles hold their cubes alike along every axis; a table of tiles in blocks holds what a map would, and a copy changes alone; a part of a grid holds its box's sites as the grid does; a ray sees a voxel by the faces turned most against it |
| `lattice/src/walk.rs`, `worlds/tests/forest.rs`, `worlds/src/valley/moor.rs`, `worlds/src/valley/caves.rs` | Walking: the ground, steps, walls, jumps; the forest's path through its ferns; into the moor's huts and the valley's caves |
| `worlds/tests/checks.rs`, `worlds/cheese/tests/checks.rs`, `worldgen/tests/contract.rs`, `worldgen/tests/shapes.rs` | Each world of a crate's `WORLDS` (`worldgen/src/entry.rs`), the engine's test worlds and each solid keep the contract (`worldgen/src/checks/contract.rs`): generated in pieces equals generated whole; each stratum's cells look on average as what is in them two levels finer, or as their baseline says they don't (`data/contract/` of a world's crate, `worldgen/data/contract/`; `docs/checks.md`); each solid in the worst case |
| `worlds/tests/checks.rs`, `worlds/cheese/tests/checks.rs` | What generating each world costs, counted, stays within a quarter of its baseline (`data/cost/` of its crate; "Cost" in `docs/checks.md`); its things prefer no places on its grids (`worldgen/src/checks/places.rs`); its directions don't follow the lattice's; each but as its entry knows (`Known`) |
| `worldgen/src/coarser.rs`, `worldgen/src/tiles.rs` | Rows of finer sites see as rays along them do; a coarser site looks along each direction as the rows in it do; a tile over an edit, or from the halves of those below, as they show it, at every level |
| `worldgen/src/checks/survey.rs` | The survey keeps the same places in any order, and none it did not want when it came |
| `worlds/src/path.rs` | Whether a column is by a path agrees with its distance to the path's curve, round a steep, fast-bending spine |
| `worlds/src/valley/railway.rs` | The valley's railway keeps its grade and its band of the valley, out of towns; it bends gently; few bridges and tunnels, none a stub |
| `ground/src/plan.rs`, `ground/tests/plans.rs` | Plans: finer ones refused, slopes kept, claims apart; a column read while threads keep others is whole or not found; a dithered one read by fields as often as it covers |
| `ground/tests/about.rs`, `ground/src/column.rs` | Fields about a ground drawn only where they may be, and held to it; things on it; a column's layers at every level, its sides closed |
| `worldgen/src/points.rs` | Points: a cell holds its children's, whichever is asked first; they stand where their mark has a chance, as often as it is; a blur is its cells' counts weighed, wherever its blocks fall |
| `worldgen/src/checks/directions.rs` | Walls along the axes or the diagonals follow the lattice's directions; hills, gentle or steep, rows along z, and walls turned any way a seed likes don't |
| `worlds/tests/forest.rs`, `worlds/tests/valley.rs`, `worlds/tests/city.rs` | The scenes: determinism, contents, spawn; threads sharing a world make its tiles as one alone |

## Conventions

- Assert observable behaviour (what is drawn, frames, what is made), not
  private fields. Every test must be able to fail.
- Prefer one invariant test over a grid of inputs to many near-identical
  example tests. For a claim about all inputs, check it on seeded random
  samples so failures reproduce.
- The worlds' checks list their known exceptions
  (an entry's `known`) and fail both ways:
  on a new failure, and on a listed one that now passes, to take it off.
  Change a list only with the reason, in the commit or docs/todo.md;
  never pick seeds, places or points to dodge a check.
- Pixels are checked only by `native/`'s tests that draw on the GPU.
  They need Vulkan (Mesa's software one will do),
  so `pnpm test` skips them (`#[ignore]`) and CI's `native-gpu` job runs them
  (`cargo test -p parallax-native -- --ignored`).
  With Mesa 26 (LLVM 21) on a CPU with AVX-512,
  give them `GALLIUM_OVERRIDE_CPU_CAPS=avx`,
  as `.github/workflows/ci.yml` does, and says why.
  Otherwise look in the window or the browser (`pnpm dev`),
  or at a picture saved by `pnpm shot` (see AGENTS.md).
