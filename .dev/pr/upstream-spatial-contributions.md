# Upstream contributions for MGB vendor removal

Status: the initial four contributions are merged; the follow-up batch is in
fork review and final combined validation. This file owns dependency contributions.
The [MGB adaptation plan](../plan/remove-vendored-spatial-dependencies.md) owns
our adapters, dependency selection, vendor deletion and scientific qualification.

## Delivery decisions

| Contribution | Public contract and scope | Fork review |
| --- | --- | --- |
| Exact integer nodata masks | Native Int64/UInt64 comparison before floating conversion, including resampling and empty fills; preserve override and explicit-mask precedence. | [#5](https://github.com/gisflw/terrio/pull/5), `881100d` |
| Bounded vector lookup | `vector::cursor::FeatureCursor`, geometry-optional batches and source-scoped locator rereads; declared schema, signed physical IDs and exact stored XYZM coordinates. | [#7](https://github.com/gisflw/terrio/pull/7), `e2ea87d` |
| Explicit FlatGeobuf output | `FeatureWriter::create_flatgeobuf` with `DeclaredSchema` and `FlatGeobufIndex::{Auto,Required,Disabled}`; native fields/ZM, adjacent unique spool and staged publication. | [#6](https://github.com/gisflw/terrio/pull/6), `d22d45b` |
| Scoped execution | `with_serial_execution`, `with_thread_limit` and shareable `ThreadBudget::run`; caller-plus-helper admission using the existing fork-safe pool. | Final validation of `f1b7540`; fork PR pending. |

Each contribution has its own Sol High worker and worktree. Reader and writer
share the exact schema-foundation commit `59876e6`; ordinary merges deduplicate
it. No MGB private implementation was copied into Terrio. No feature PR edits
the changelog, dependency lock, check policy or CI rules. Hooks remain enabled;
workers cannot use skip overrides. Shared filesystem access is not a sandbox.
Open regular PRs in our fork for review; upstream submission and merging are
separate actions. This batch uses GPT-6.2 Sol High; the initial batch used Sol
XHigh. Descriptions disclose the model and computing environment.

The implementation and performance baseline is official Terrio
[`6c353157`](https://github.com/opengeos/terrio/commit/6c3531572e064612ec1de566726ed1f2f0ee9ebf).
On 2026-12-01 the fork's main fast-forwarded to official
[`cb7c709`](https://github.com/opengeos/terrio/commit/cb7c7099078be92e72a3ac197d7da5fb7d72148e),
the merged 0.11.0 release commit (Terrio CRS 0.3.1). Registry publication is not
assumed. The intervening changes are benchmark/release metadata and documents;
the comparison baseline remains explicit. Existing feature branches are retained.

## Issue and PR screen

The delegate-research screen, refreshed on 2026-12-01, found no duplicate open
PRs or dedicated open issues for these four scopes. Upstream had no open PRs
after [release #1440](https://github.com/opengeos/terrio/pull/1440) merged.
Searches cannot establish the absence of unpublished work.

- Nodata extends native-integer handling from
  [#425](https://github.com/opengeos/terrio/pull/425) through the mask API from
  [#1202](https://github.com/opengeos/terrio/pull/1202). Packed mask caching in
  [#1419](https://github.com/opengeos/terrio/pull/1419) is separate.
- Cursor work preserves signed IDs, indexed FGB and streaming filter behavior
  from [#1291](https://github.com/opengeos/terrio/pull/1291),
  [#1328](https://github.com/opengeos/terrio/pull/1328) and
  [#1393](https://github.com/opengeos/terrio/pull/1393). Reference
  [#623](https://github.com/opengeos/terrio/issues/623) without closing its
  broader stored-table/catalog requirements.
- Writer work preserves JSON subtype and ID behavior from
  [#1405](https://github.com/opengeos/terrio/pull/1405) and
  [#1430](https://github.com/opengeos/terrio/pull/1430). Existing write benchmarks
  [#1435](https://github.com/opengeos/terrio/pull/1435) do not supply fixed-schema
  or unindexed streaming output; retain their harness.
- Scoped execution extends the startup limit in
  [#1417](https://github.com/opengeos/terrio/pull/1417). Reference
  [#1382](https://github.com/opengeos/terrio/issues/1382), keeping its broad
  performance matrix open. Preserve the lifecycle requirements of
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
  does not resolve it. Other hard-scope unsupported backends are documented.

The initial [#1417](https://github.com/opengeos/terrio/pull/1417),
[#1418](https://github.com/opengeos/terrio/pull/1418),
[#1419](https://github.com/opengeos/terrio/pull/1419) and
[#1420](https://github.com/opengeos/terrio/pull/1420) are merged and included in
the release source. The new four PRs still need accepted official revisions.
MGB then follows its separate adapter/removal plan and unchanged scientific,
per-stage runtime and peak-memory gates. No further speculative optimization
projects are scheduled; a failed gate requires a focused reproducer and fix.
