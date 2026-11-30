# Upstream contributions for MGB vendor removal

Status: four contributions merged; four Terrio follow-ups in implementation. This file
covers changes to Terrio. The separate
[MGB adaptation plan](../plan/remove-vendored-spatial-dependencies.md) owns integration,
dependency cleanup, vendor deletion and MGB qualification.

The implementation base is Terrio
[`6c3531572e064612ec1de566726ed1f2f0ee9ebf`](https://github.com/opengeos/terrio/commit/6c3531572e064612ec1de566726ed1f2f0ee9ebf).
On 2026-11-30, `gisflw/terrio:main` fast-forwarded cleanly from `4acaa5b`
to that official revision. Existing feature branches were preserved.
All four initial contributions are merged:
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
| **Terrio: bounded vector lookup and declared metadata** | Give FlatGeobuf and GeoPackage a common public cursor/opaque-locator interface with geometry-optional, lossless reads. Keep byte offsets/physical rowids inside Terrio. Expose original field types/subtypes, width/precision/nullability and declared Z/M, including empty layers. Reuse existing exact geometry decoding. | Indexed/unindexed FGB; sparse/negative SQLite IDs and no rowid alias; multiple/empty layers, overflow/truncated records, exact numeric values, closing coordinates/Z/M, omitted/selected geometry, order, bounded memory and locator/snapshot lifetime. |
| **Terrio: scoped worker budgets** | Add serial/limited scopes using Terrio's existing fork-safe pool, with a shareable budget for concurrent COG writers. Preserve MGB's total worker-plus-caller admission. Do not port MGB's owned pool or rely on a `NUM_THREADS` string. | Nesting, error/panic restoration, decoder/copier/codec/background inheritance, concurrent callers/writers, occupied pool and fork cases, identical outputs and documented counting. Meet upstream's own default-path performance criteria. |
| **Terrio: explicit FlatGeobuf output contract** | Extend the streaming writer with index policy and fixed declared schema, field metadata and Z/M preservation. Keep the existing adjacent spool. Preserve defaults for other users; MGB explicitly requests indexed ROI and unindexed minis. | Indexed/unindexed order and header flags; Short/Float/Bool/Json, width/precision/nullability and nulls; Z/M/ZM and empty layers; round-trip coordinates; bounded payload/index/reencoding memory; spool collisions, cleanup, disk errors and staged publication. |

Terrio already creates its FGB spool as `<output>.terrio-features`, so no separate
FlatGeobuf-crate spool contribution is needed. The actual gaps are public random
access and metadata, and writer control/fidelity: current writing auto-selects
an index, emits no M, and does not preserve all declared column properties.
Its normal FGB decoder also normalizes polygon closure; the new lossless reader
must preserve stored coordinates rather than relying on geometry equivalence.

The nodata diagnosis is currently source-based: a sentinel such as
`9007199254740993` rounds to `9007199254740992` through `f64`. The first
contribution establishes the end-to-end regression before changing the code.

## Issue and PR screen (2026-11-30)

No exact nodata-mask duplicate or closure candidate was found in indexed
issue/PR text. Reuse the native-integer fixtures from
[#425](https://github.com/opengeos/terrio/pull/425) and cover the public mask API
introduced by [#1202](https://github.com/opengeos/terrio/pull/1202).
The vector work extends, rather than replaces, existing signed-ID
[#1291](https://github.com/opengeos/terrio/pull/1291), indexed FGB
[#1328](https://github.com/opengeos/terrio/pull/1328), streaming filter
[#1393](https://github.com/opengeos/terrio/pull/1393), JSON subtype
[#1405](https://github.com/opengeos/terrio/pull/1405) and ID
[#1430](https://github.com/opengeos/terrio/pull/1430) behavior.
Reuse the write benchmark from
[#1435](https://github.com/opengeos/terrio/pull/1435), which currently excludes
unindexed FGB. The only open PR found was raster-read benchmarking
[#1439](https://github.com/opengeos/terrio/pull/1439); preserve its harness.
Searches do not prove absence of unindexed or unpublished work.

## Scope and delivery

Run nodata, scoped execution and vector lookup in parallel. The vector-reader
work owns the shared declared-schema contract; agree that contract before the
FGB writer implements against it. Reader and writer work can then overlap,
with the shared schema landing first if the writer depends on its new types.
Use separate worktrees/build targets and serialize performance measurements.
Start Sol High workers for nodata, execution and vector reads. Start the writer
when a slot frees and the reader's compiling schema contract is agreed; stack
that PR on the contract if necessary and state the dependency explicitly.
The schema preserves native signedness/types, field metadata and declared
geometry dimensions separately from the inferred `wbvector::Layer` model.
Locators remain reader/source scoped; explicit byte and index limits must fail
before oversized allocations, without claiming constant-memory index sorting.

The execution audit found one dependency boundary: locked `jpeg-decoder` 0.3.2
has no public serial selector, and disabling Rayon selects its own OS workers.
The scoped-budget PR must preserve unrestricted decoding and return an explicit
unsupported error before that fallback under a hard scope; it may not silently
exceed the budget. Baseline JPEG uses Terrio's own decoder. Full MGB codec
equivalence additionally requires a public serial/budget-aware dependency path
for affected fallback JPEGs; record and resolve that concrete follow-up before
vendor deletion. A new pool or retained vendor patch is not the solution.

- [ ] Deliver the nodata mask fix.
- [ ] Deliver common bounded FGB/GeoPackage lookup with declared metadata.
- [ ] Deliver scoped worker budgets, including shared-writer semantics. Two
  commits/PRs are acceptable if the scoped API must land before budget sharing;
  MGB integration still requires both capabilities.
- [ ] Deliver the explicit FlatGeobuf output contract in Terrio.
- [ ] Resolve each contribution's checks/reviews and record the accepted official
  revision or released version. Use independent worktrees where work is independent.

Use [#1382](https://github.com/opengeos/terrio/issues/1382) for scoped execution;
its strict no-default-regression criterion remains separate from MGB's 10%
allowance. [#623](https://github.com/opengeos/terrio/issues/623) concerns generic
stored tables, so the vector feature API must not claim to close that whole
issue. Read current repository guidance before implementation, preserve rules,
and supply the required GDAL comparisons, tests, bindings/WASM/MSRV checks and
attribution. Open regular focused PRs with concise behavior/evidence/limitations,
computing environment and accurate model disclosure: this follow-up batch uses
Sol High; the merged initial batch used Sol XHigh. Do not auto-close #1382 or
broad trackers when their remaining acceptance criteria are incomplete.

Tooling is restored under `/workspace/terrio-tools`: pre-commit, REUSE, maturin
and fixture/test tools; Rustfmt, Clippy, MSRV 1.90 and WASM are installed.
GDAL 3.10.3 is available for independent reference checks (CI uses 3.12.2);
disclose this difference. Commit hooks reject skip environment overrides and
run upstream checks. Workers may not weaken policy, tests or lint settings;
the coordinator reviews all diffs and evidence. Shared filesystem access is
not a security sandbox. Run full pre-commit, workspace checks and applicable
GDAL, MSRV, WASM, documentation and binding checks before publication.

No additional optimization contributions are scheduled. MGB will use public
owned-input rasterization, public transforms, typed-window conversion, the
packed mask cache, Zrip and the ordinary writer. If the complete MGB candidate
fails an acceptance gate because one of those choices is insufficient, add the
specific correction here with its reproducer and target. The failure must be
resolved before vendor removal; the gate stays unchanged.
