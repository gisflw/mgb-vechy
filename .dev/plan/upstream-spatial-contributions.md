# Upstream contributions for MGB vendor removal

Status: four contributions merged; four follow-ups planned. This file covers
changes to dependency repositories. The separate
[MGB adaptation plan](remove-vendored-spatial-dependencies.md) owns integration,
dependency cleanup, vendor deletion and MGB qualification.

The source audit used Terrio
[`4592b83e6a464908e55ea1ae6f6dbd9d359d62c4`](https://github.com/opengeos/terrio/commit/4592b83e6a464908e55ea1ae6f6dbd9d359d62c4)
on 2026-11-30. All four initial contributions are merged:
[#1417](https://github.com/opengeos/terrio/pull/1417) (startup worker limit),
[#1418](https://github.com/opengeos/terrio/pull/1418) (null coordinate precision),
[#1419](https://github.com/opengeos/terrio/pull/1419) (packed mask cache), and
[#1420](https://github.com/opengeos/terrio/pull/1420) (active polygon edges).
Their integration checks do not substitute for MGB qualification. Published
Terrio 0.10.0 and Terrio CRS 0.3.0 predate these merges; MGB will consume official
Git pins until releases contain the required changes.

## Contributions to implement

| Repository / contribution | Implementation decision | Acceptance evidence |
| --- | --- | --- |
| **Terrio: exact integer nodata masks** | Fix the existing public mask path to use native Int64/UInt64 nodata metadata before floating conversion. Reuse internal exact-tag handling; do not add a new raw-read API or export MGB helper functions. | Start with a failing GDAL regression for adjacent signed/unsigned values beyond 2^53. Cover ordinary/resampled/overview masks, metadata overrides, Float32 rounding, NaN, fractional/out-of-range nodata and explicit-mask precedence. |
| **Terrio: bounded GeoPackage feature lookup** | Expose stable lookup and geometry-optional scans over the existing page reader. Reuse public streaming headers/field types. Preserve physical signed rowids separately from scan ordinals and expose declared Z/M for empty layers too. | Sparse/negative IDs, no rowid alias, multiple/empty layers, overflow pages, omitted/selected geometry, schema fidelity, ordering, bounded memory and documented locator/snapshot lifetime. |
| **Terrio: scoped worker budgets** | Add serial/limited scopes using Terrio's existing fork-safe pool, with a shareable budget for concurrent COG writers. Preserve MGB's total worker-plus-caller admission. Do not port MGB's owned pool or rely on a `NUM_THREADS` string. | Nesting, error/panic restoration, decoder/copier/codec/background inheritance, concurrent callers/writers, occupied pool and fork cases, identical outputs and documented counting. Meet upstream's own default-path performance criteria. |
| **FlatGeobuf Rust crate: per-writer spool placement** | Add a backward-compatible constructor accepting a directory or spool file. Existing constructors keep their defaults; no process-global temporary-directory changes. | Indexed/unindexed output, staging-filesystem placement with unusable ambient temporary storage, schema/dimension fidelity, cleanup and errors. |

The nodata diagnosis is currently source-based: a sentinel such as
`9007199254740993` rounds to `9007199254740992` through `f64`. The first
contribution establishes the end-to-end regression before changing the code.

## Scope and delivery

- [ ] Deliver the nodata mask fix.
- [ ] Deliver bounded GeoPackage lookup.
- [ ] Deliver scoped worker budgets, including shared-writer semantics. Two
  commits/PRs are acceptable if the scoped API must land before budget sharing;
  MGB integration still requires both capabilities.
- [ ] Deliver FlatGeobuf spool placement in its own repository.
- [ ] Resolve each contribution's checks/reviews and record the accepted official
  revision or released version. Use independent worktrees where work is independent.

Use [#1382](https://github.com/opengeos/terrio/issues/1382) for scoped execution;
its strict no-default-regression criterion remains separate from MGB's 10%
allowance. [#623](https://github.com/opengeos/terrio/issues/623) concerns generic
stored tables, so the GeoPackage feature API must not claim to close that whole
issue. Read current repository guidance before implementation, preserve rules,
and supply the required GDAL comparisons, tests, bindings/WASM/MSRV checks and
attribution. Open regular focused PRs with concise behavior/evidence/limitations
and the requested Sol XHigh disclosure.

No additional optimization contributions are scheduled. MGB will use public
owned-input rasterization, public transforms, typed-window conversion, the
packed mask cache, Zrip and the ordinary writer. If the complete MGB candidate
fails an acceptance gate because one of those choices is insufficient, add the
specific correction here with its reproducer and target. The failure must be
resolved before vendor removal; the gate stays unchanged.
