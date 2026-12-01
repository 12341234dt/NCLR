# Engine patch set

`scripts/prepare-horizon.sh` applies exactly one overlay to the pinned Horizon
checkout (`69ab572`):

- `ios-merged.patch` — the complete iOS + touch + wasm overlay. It is the
  three-way merge of the L10.x iOS work (`ios-all.patch`), the 触控next touch
  controls (`pixel-touch-controls.patch` and the `touchpad-*.patch` stack) and
  the wasm group memory limit (`wasm-memory.patch`, issue #4) against the same
  `69ab572` tree.

The other `*.patch` files are the sources of that merge and stay for
provenance; they are not applied one by one any more. Regenerate
`ios-merged.patch` from a Horizon checkout at `69ab572` after editing them, and
keep `ios-all.patch` as the pre-merge iOS baseline.
