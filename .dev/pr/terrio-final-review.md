# Terrio final code and performance review

Status: final source review, local correctness and controlled performance checks
complete. All four regular upstream PRs are open (#1446, #1447, #1448 and #1450);
upstream approval and CI remain separate gates. See
[delivery plan](upstream-spatial-contributions.md) for contribution ownership and
the separate MGB vendor-removal work.

## Code reuse decisions

- Nodata reuses the native TIFF sentinel lookup, existing mask semantics and typed
  fill machinery. Review found two performance problems: capture by reference
  prevented mask SIMD, and wide-integer empty windows filled the buffer twice.
  Commit `d72d4da` captures scalar constants by value and supplies the exact
  sentinel during the existing typed fill. The correction adds eight net lines.
- Vector cursors reuse the SQLite page/value machinery, existing FGB feature
  conversion and one WKB parser. Their bounded record traversal and stored-schema
  handling differ from the older materializing/coercing readers. Replacing them
  with those older paths would lose the required memory or fidelity contract.
- Fixed-schema writing shares geometry construction, property encoding and index
  sorting. Strict declaration/value admission differs from the inferred writer's
  coercion rules. A small common header-assembly helper remains an optional
  cleanup; no substantial safe deletion was identified.
- The executor reuses the existing Rayon pool, fork gates and foreign-pool wait
  bridge. The 656-line scoped module includes 250 test lines and about 100 API
  documentation lines. Roughly 60 lines of iterator shape repeat the unlimited
  paths deliberately: the separate cold, type-erased paths avoid the earlier
  measured code-growth/LZW regression. A new pool is not introduced.

These are source-review conclusions, not a blanket assertion that every helper
is minimal. Keep optional header/iterator consolidation separate from functional
or performance fixes unless it has a concrete measured benefit.

## Performance decisions

Official baseline: `6c353157`; current combined commit `6d7ca0d`, source tree
`7e4a99d4e9ef5a8978cf44184b79e023e67d3343`. Matched release wheels use the
same host, toolchain and flags; fixed CPU affinity 0–7, four Rayon threads,
warmups and alternating process pairs. The other Terrio job was allowed to
finish, then an idle watcher required 60 quiet seconds before final timings.
Build/test guards ran before and after probes. Raw results are under
`/workspace/terrio-tools/evidence/final-review-*`.

The expanded 40-case mask benchmark preserved every output checksum but exposed
meaningful costs not covered by the earlier plain-raster-read matrix. Examples:
Float32 full masks +62%, Byte full masks +42%, and wide-integer empty-window
combined reads about +11–13%. Disassembly showed Float32 conversion inside a
scalar loop and Byte processing fewer samples per SIMD iteration. These
regressions were corrected in `d72d4da`, not accepted as the first-pass result.

The corrected binary restores Float32 conversion before a four-sample SIMD
loop and a 32-byte Byte loop. All 40 final mask controls return identical arrays;
nine paired rounds give changes from −7.1% to +2.6%, with process peak RSS within
2%. Both full Float32 cases were repeated for 31 pairs: +0.91% and +0.64%, with
16/31 and 17/31 slower pairs respectively. No reproducible slowdown remained in
those repeats. Controls use representable sentinels so the baseline can return
correct outputs; above-2^53 correctness is covered by the failing-baseline
regressions and independent GDAL comparisons. Contaminated attempts remain
labelled `high-load` and are excluded.

True default streaming creation, with removal of the previous destination
outside the timed section, is byte-identical in every paired run:

| Source | Paired wall-time change | Paired CPU-time change | Peak RSS change |
| --- | ---: | ---: | ---: |
| US counties, 3,221 features | −5.06% | −4.52% | +0.93% |
| 70,000 points, JSONL | −0.62% | +0.55% | +0.92% |
| 70,000 rows, late type widening | +1.68% | −0.39% | +0.12% |

These are nine alternating process pairs, each with a warmup and five timed
operations. No meaningful streaming regression was observed on these fixtures.

An initial writer harness used `overwrite=True`, which exercises destination
reread/replacement rather than streaming creation. Its distinct output paths
showed +9.2% whole-write and +53.5% conversion costs. Preserve those results;
their mechanism is not established. With the exact same destination for both
builds, 31-pair replacement repeats instead measured −8.33% and −9.37% wall time
(only 5/31 and 4/31 slower), and −36.0% and −37.0% CPU time. Nine-pair disk and
tmpfs controls also failed to reproduce the slowdown. The initial runs do not
establish a new spool/encoding regression; no speculative production change
was made from them.

Native vector comparisons use the existing streaming API and new APIs in the
same candidate library; they are not a before/after regression comparison.
The vector binary was built from tree `7d9e0b7`; its vector source is identical
to the corrected tree. Scans consume features through `black_box`.

| Source | Full cursor vs stream | Attributes only vs stream | Peak RSS, stream / cursor |
| --- | ---: | ---: | ---: |
| US counties, 3,221 features | -30.3% | -67.5% | 31.7 / 12.6 MiB |
| Countries GeoPackage, 176 features | -39.0% | -48.3% | 22.4 / 12.8 MiB |
| Indexed FGB, 70,000 points | -71.9% | -78.5% | 23.0 / 12.8 MiB |
| Unindexed FGB, 70,000 points | -71.2% | -75.7% | 23.1 / 12.9 MiB |
| GeoPackage, 70,000 points | -60.5% | -65.7% | 20.2 / 13.3 MiB |

On those same candidate APIs, fixed indexed output was 4.8% faster for counties
and 4.4% slower for points than inferred output. Disabled indexing was 8.0%
faster and used about 7% less process peak RSS for points. Writer measurements
include preloaded input chunks; they do not isolate writer-only memory.
GDAL independently matched attributes, exact ISO WKB and CRS for all six writer
outputs, including all 70,000 synthetic points per policy.

The scoped executor's separate 21-case plain-raster matrix remains exact, with
median change +0.39%; six targeted 31-pair repeats found no reproducible default
slowdown. Explicit caps trade throughput for admission/latency: the overlap
case reduced small-read p95 from 16.6 to 5.7 ms while increasing the capped
large-read median from 59.6 to 169.5 ms. This is a material cost when choosing
that cap, not an unrestricted-execution regression.

These selected local comparisons do not qualify every format, remote I/O,
contention pattern or machine, or MGB's scientific and per-stage 10% gates.

## Reproduction and environment

Debian 13/Linux x86_64, Xeon w3-2535 (10 physical/20 logical cores), about 60 GiB
RAM, Rust 1.100.0, Python 3.13.5 and GDAL 3.10.3; upstream CI's reference is
3.12.2. Baseline wheel hashes are in `baseline-wheels/SHA256SUMS`; the corrected
wheel SHA256 is `c06d91c07c79193aaff770f16e3698ff34544ef91d9dbbf157dc9754e078c0df`.

Evidence runners and JSON/JSONL results include `final_review_tuned_pairs.py`,
`final_review_tuned_repeat.py`, `final_review_create_pairs.py`,
`final_review_writer_cpu.py`, `final_review_writer_repeat.py`,
`final_review_native.py` and `final_review_large_gpkg.py`. Fixture hashes,
native-binary hashes, source hashes and unsuccessful logs are retained beside
them. Shared-output controls and CPU measurements supplement wall time; no
benchmark was run concurrently with another benchmark.

## Correctness and merge gates

The nodata correction passed 16 focused resampling tests, 71 VRT tests, all
5,061 reported workspace passes (61 ignored), five explicit GDAL comparisons,
two targeted Node/WASM tests, full pre-commit, Clippy, Rust 1.90, WASM, REUSE
and warning-denying Rustdoc.

Current four branches merge in all 24 ordinary and 24 squash orders to
`7e4a99d4e9ef5a8978cf44184b79e023e67d3343`, matching the actual integration.
No policy, lockfile or changelog weakening was introduced. PR descriptions
omit model attribution and cross-PR references and retain evidence, environment
and material scope limits.

Upstream requires approval, ten named CI checks and a squash merge queue.
Fork Actions have no runs. The corrected combined tree passed the complete
workspace suite serialized (5,098 passes, 62 ignored, zero failures), while
earlier default parallel runs exposed unchanged GRIB
and CRS cache tests; the CRS failure reproduced in the unchanged component.
These limits remain visible. JPEG fallback support and the MGB adaptation/
scientific gates still precede complete vendor removal.

## Submission wording and current issue screen

The submission review simplified all four fork bodies: changelog paragraph
first, then supported scope, local validation, a small performance summary and
the computing environment. Large workspace-pass counts and secondary audit
details stay in this report. The execution body distinguishes Rust/Python
scopes from CLI/MCP child-command environment controls and explicitly discloses
that the complete optional-GDAL real-data suite was not run. No additional
tests or builds were run for this wording review.

No direct issue or duplicate PR was found for the nodata or vector APIs.
Execution is labelled **Part of opengeos/terrio#1382**, without closing the
broader acceptance tracker. The weak #623 reference was removed: that issue
asks for raw GeoPackage catalog/extension tables, not feature-layer cursors.
The broader lifecycle audit #1402 also remains open.

All four were submitted upstream against current `cb7c709` following user
approval; their branch heads and reviewed bodies were verified after creation.
Approval and CI remain merge gates. The overlap screen found NetCDF #1443
conflicts with our
execution branch: `docs/testing.md`, `python/python/terrio/__init__.py` and
`python/python/terrio/_terrio.pyi` conflict in read-only merge analysis. The
other open PRs (#1441, #1442 and #1445) merge cleanly with each feature branch
and the combined tree. Preserve `pr-body-open-pr-overlap.json`; no source was
changed to preempt these unmerged contributions. The user owns NetCDF work with
another agent; no NetCDF follow-up is assigned here. No additional local tests
were run during submission.

MGB changes in this review are these development documents only. Its required
formatting, warning-denying all-target Clippy and locked all-target tests passed;
scientific products and source code were not changed. Validation logs are
retained under `mgb-final-review-docs-*`.
