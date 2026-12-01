# Upstream contributions for MGB vendor removal

Status: the initial four contributions are merged; the follow-up batch is
submitted as four regular upstream PRs, with local qualification below.
This file owns dependency contributions.
The [MGB adaptation plan](../plan/remove-vendored-spatial-dependencies.md) owns
our adapters, dependency selection, vendor deletion and scientific qualification.

## Delivery decisions

| Contribution | Public contract and scope | Upstream review |
| --- | --- | --- |
| Exact integer nodata masks | Native Int64/UInt64 comparison before floating conversion, including resampling and empty fills; preserve override and explicit-mask precedence. | [#1446](https://github.com/opengeos/terrio/pull/1446), `d72d4da` |
| Bounded vector lookup | `vector::cursor::FeatureCursor`, geometry-optional batches and source-scoped locator rereads; declared schema, signed physical IDs and exact stored XYZM coordinates. | [#1448](https://github.com/opengeos/terrio/pull/1448), `e3003b0` |
| Explicit FlatGeobuf output | `FeatureWriter::create_flatgeobuf` with `DeclaredSchema` and `FlatGeobufIndex::{Auto,Required,Disabled}`; native fields/ZM, adjacent unique spool and staged publication. | [#1447](https://github.com/opengeos/terrio/pull/1447), `d22d45b` |
| Scoped execution | `with_serial_execution`, `with_thread_limit` and shareable `ThreadBudget::run`; caller-plus-helper admission using the existing fork-safe pool. | [#1450](https://github.com/opengeos/terrio/pull/1450), `57e976e` |

The fork review copies remain #5, #7, #6 and #8 respectively.

Each contribution has its own worktree. Reader and writer
share the exact schema-foundation commit `59876e6`; ordinary merges deduplicate
it. No MGB private implementation was copied into Terrio. No feature PR edits
the changelog, dependency lock, check policy or CI rules. Hooks remain enabled;
workers cannot use skip overrides. Shared filesystem access is not a sandbox.
The upstream PRs were opened with user approval on 2026-12-01; merging remains
a separate action. Descriptions state the user benefits, evidence, limitations
and computing environment. Omit model attribution and cross-PR references.

The implementation and performance baseline is official Terrio
[`6c353157`](https://github.com/opengeos/terrio/commit/6c3531572e064612ec1de566726ed1f2f0ee9ebf).
On 2026-12-01 the fork's main fast-forwarded to official
[`cb7c709`](https://github.com/opengeos/terrio/commit/cb7c7099078be92e72a3ac197d7da5fb7d72148e),
the merged 0.11.0 release commit (Terrio CRS 0.3.1). Registry publication is not
assumed. The intervening changes are benchmark/release metadata and documents;
the comparison baseline remains explicit. Existing feature branches are retained.

## Issue and PR screen

The delegate-research screen, refreshed on 2026-12-01 for submission wording,
found no duplicate open PR. No direct issue was found for nodata or either
vector API; scoped execution directly advances open issue #1382 without
completing its acceptance matrix. Searches cannot establish the absence of
unpublished work.

Before submission, the overlap screen inspected open PRs #1441 (CRS), #1442
(JP2), #1443 (NetCDF) and #1445 (warp alpha). Read-only merge analysis found clean merges with each of the
first, second and fourth. NetCDF #1443 conflicts with our scoped-execution
branch in `docs/testing.md` and the Python `__init__.py`/`_terrio.pyi` additions.
Both remain clean against current main. The user is handling NetCDF with another
agent; no NetCDF follow-up is assigned here. This is not a duplicate implementation.

- Nodata extends native-integer handling from
  [#425](https://github.com/opengeos/terrio/pull/425) through the mask API from
  [#1202](https://github.com/opengeos/terrio/pull/1202). Packed mask caching in
  [#1419](https://github.com/opengeos/terrio/pull/1419) is separate.
- Cursor work preserves signed IDs, indexed FGB and streaming filter behavior
  from [#1291](https://github.com/opengeos/terrio/pull/1291),
  [#1328](https://github.com/opengeos/terrio/pull/1328) and
  [#1393](https://github.com/opengeos/terrio/pull/1393).
  [#623](https://github.com/opengeos/terrio/issues/623) requests raw stored
  catalog/extension-table access; the relationship is too weak to include in
  the feature-layer cursor's PR body. Do not imply it is addressed or closed.
- Writer work preserves JSON subtype and ID behavior from
  [#1405](https://github.com/opengeos/terrio/pull/1405) and
  [#1430](https://github.com/opengeos/terrio/pull/1430). Existing write benchmarks
  [#1435](https://github.com/opengeos/terrio/pull/1435) do not supply fixed-schema
  or unindexed streaming output; retain their harness.
- Scoped execution extends the startup limit in
  [#1417](https://github.com/opengeos/terrio/pull/1417). Reference
  [#1382](https://github.com/opengeos/terrio/issues/1382) as a partial contribution,
  keeping its broad performance matrix open. Preserve the lifecycle requirements of
  [#1402](https://github.com/opengeos/terrio/issues/1402). Upstream's strict
  no-default-regression criterion remains separate from MGB's 10% first-pass gate.

## Validation and remaining boundaries

All four branches have regressions, registered GDAL comparisons, workspace tests,
formatting, Clippy with warnings denied, full pre-commit, REUSE, Rust 1.90, WASM
and Rustdoc checks. Affected Python/JavaScript surfaces are exercised. Full test
runs use the standard fixture environment; selected downloaded real-data runs
are explicit. Do not describe the small local collection as the full conformance
dataset or local checks as passing GitHub Actions.

Evidence lives under `/workspace/terrio-tools/evidence/`, with source revisions,
artifact/input hashes, commands and preserved unsuccessful runs. References use
GDAL 3.10.3; upstream CI uses 3.12.2. Host: Debian 13, Linux x86_64, Xeon w3-2535
(10 physical/20 logical CPUs), approximately 60 GiB RAM, Rust 1.100.0 and Python
3.13.5. Worktree targets and bounded build jobs are separate. Timings use matched
release artifacts, fixed affinity, warmups, alternating samples and an exclusive
quiet window; builds do not overlap timing.

All 24 ordinary and 24 squash merge orders against `cb7c709` are clean and
produce the same source tree, `7e4a99d4e9ef5a8978cf44184b79e023e67d3343`, matching
the actual local integration. A declaration-layout correction in `e3003b0`
resolved the squash-only shared-schema conflict without changing the API.
The final review added `57e976e`, an optional-GDAL regression covering one/two-slot
refusal, destination preservation and restored unrestricted access. That test,
three existing GDAL backend regressions, GDAL-enabled Clippy and ordinary commit
hooks passed. This execution-branch change affects tests only, so its existing
production-performance measurements remain applicable.
The expanded [final code/performance review](terrio-final-review.md) also found
and corrected mask-path costs in `d72d4da`. That production change passed fresh
correctness, compatibility and idle-host timing checks. All 40 mask controls
are exact, with paired changes −7.1% to +2.6%; 31-pair Float32 repeats found no
reproducible slowdown. True default streaming output is byte-identical across
three fixtures, with changes −5.1% to +1.7%. The review records code reuse,
large FGB/GeoPackage cursor gains, optional index-policy costs and the initial
replacement-mode timing discrepancy with its controlled repeats. The complete
serialized workspace suite was rerun after both corrections on current tree
`7e4a99d4e9ef5a8978cf44184b79e023e67d3343`.
The final execution matrix has 21/21 exact cases, median timing change +0.39%
and geometric mean +0.21%. Six targeted 31-pair checks did not reproduce slower
default execution. Matched two-slot full reads improved 2.61%; the overlap case
reduced small-read p95 from 16.7 to 5.7 ms while slowing the capped large read
from 64 to 169 ms. The full matrix in #1382 remains unqualified; these figures
do not establish MGB's scientific or stage-performance gates.

The final combined source also compiles and runs with only `geotiff`, `sqlite`
and `flatgeobuf` enabled. A standalone public-API example exercises shared
two-slot execution, 3,221 FGB attribute scans/locator rereads, 176 GeoPackage
rows, declared unindexed output and exact UInt64 masks. Independent GDAL checks
match all 3,221 output rows' attributes, stored geometry bytes, order and CRS.

The final combined main library passed 3,017 tests with default concurrency.
Complete default-concurrency workspace qualification remains limited by observed
GRIB block-cache and CRS cached-warning test failures. The GRIB test passed ten
isolated runs and the normal combined rerun; its exact evicting interleaving is
unproven. The CRS failure reproduced in the unchanged 0.3.0 component, whose
cache-reset tests can invalidate the cached refusal. Preserve both failing logs
and `integration-parallel-investigation.md`; do not claim parallel CI is green.
The complete final workspace passed with `RUST_TEST_THREADS=1`: 5,098 reported
passes, 62 ignored and no failures. All assertions and each test's internal
writer/pool/fork concurrency remain enabled. Final formatting, workspace Clippy,
full pre-commit, REUSE and warning-denying Rustdoc passed. No test, cache
implementation, hook or CI policy was weakened. Fork Actions report no runs;
the PR descriptions distinguish these local results from upstream CI.
The active upstream ruleset requires approval (including its conditional
attribution-review policy), ten named CI checks and a squash merge queue.
Latest fork PRs have no review submissions or unresolved review threads, and
no workflow runs. Conflict-free merging is verified; full upstream merge
clearance awaits those approval and CI gates. No repository rule requires the
removed implementation-model boilerplate in PR descriptions.
The enabled production dependency graph for the minimal feature set contains
no GDAL/GEOS packages. Fresh MGB linkage qualification remains in its own plan.

Important limits remain explicit:

- Cursor sources must be unchanged local regular files; GeoPackage must be
  checkpointed. UInt64 values above `i64::MAX` and unsupported encodings fail.
  Compact shared-reference geometry is bounded before decoded allocation.
- Indexed output uses accounted O(n) finalization with an explicit memory cap;
  disabled indexing retains no per-feature index arrays. The fixed writer
  rejects unsupported declarations. MGB must project SQL-only hints and its
  existing date/ID conventions deliberately rather than drop them silently.
- Locked `jpeg-decoder` 0.3.2 has no public serial selector; disabling its Rayon
  feature starts its own OS workers. Hard scopes therefore reject affected
  fallback JPEGs before decoding. Full MGB codec equivalence needs a public
  serial/budget-aware dependency path. This concrete additional contribution
  remains required before vendor removal; a new pool or retained vendor patch
  does not resolve it. Prior selector request
  [jpeg-decoder #290](https://github.com/image-rs/jpeg-decoder/issues/290) was
  closed under that repository's ML policy, without an implemented selector.
  Use a human maintainer discussion for that repository, or a separately
  qualified public decoder replacement in Terrio; do not assign an AI patch
  there. Other hard-scope unsupported backends are documented.

The initial [#1417](https://github.com/opengeos/terrio/pull/1417),
[#1418](https://github.com/opengeos/terrio/pull/1418),
[#1419](https://github.com/opengeos/terrio/pull/1419) and
[#1420](https://github.com/opengeos/terrio/pull/1420) are merged and included in
the release source. The new four PRs still need accepted official revisions.
MGB then follows its separate adapter/removal plan and unchanged scientific,
per-stage runtime and peak-memory gates. No further speculative optimization
projects are scheduled; a failed gate requires a focused reproducer and fix.
