# Fix input validation, establish a private spatial boundary, and require CI for merging

**Status:** Plan only. No implementation or repository-setting changes are authorized by this document alone.

## Summary and constraints

Complete three tasks, in order:

1. Fix the three reproduced input-validation and path-handling bugs.
2. Move production GDAL and GEOS interaction into a private spatial module, simplifying ownership and dependencies.
3. Enforce the resulting boundaries, safety practices, formatting, linting, and tests through mandatory CI and repository merge rules.

Keep one Cargo package and the five existing scientific stage modules. Preserve public stage specifications, reports, entry points, progress interfaces, CLI commands, and valid-input scientific behavior.

The spatial extraction must remove duplicated behavior and misplaced responsibilities. It must preserve bounded processing, native-handle lifetimes, worker concurrency, and existing memory accounting.

Every PR will require self-contained CI. Full captured Jacui regression is required to validate this refactor, but remains opt-in for routine PRs, as selected by the user.

Excluded work: new scientific capabilities, a separate spatial crate, backend plugins, a generic GIS framework, scheduler redesign, unrelated CLI restructuring, scratch-tool changes, and expected-product refreshes.

## Task 1 — Fix the three confirmed bugs

Land these corrections with focused tests before moving their implementations. This gives the subsequent extraction a corrected behavioral baseline.

### 1.1 Reject absent required sampling attributes

**Confirmed behavior:** Sampling accepts FlatGeobuf inputs with an absent `upstream_area` property in both mini vectors and publishes `0.0`. GDAL’s typed getters return zero for unset properties, bypassing the intended missing-value checks.

**Implementation:**

- Read required attributes through the existing presence-aware vector helpers.
- Preserve the distinction between missing values and valid numeric zero.
- Retain exact integer handling; do not read integer attributes through floating-point conversions.
- Keep schema checks, catchment/segment consistency checks, finite-value checks, and reach-length validation.
- Report the input, mini ID when available, and offending field in the error.
- Fail before publishing sampling products. Preserve existing products on an unsuccessful overwrite attempt.

**Tests:**

- Omit a required metric from both vectors; sampling must reject it.
- Omit a required integer attribute other than the ID; sampling must reject it.
- Cover explicitly null and unset properties.
- Verify that legitimate zero values remain accepted where the existing contract permits zero.
- Verify that existing output files remain unchanged after failure.

**Acceptance:** Missing required attributes cannot become valid zero-valued output attributes.

### 1.2 Validate original schemas before temporary indexing

**Confirmed behavior:** Preparation accepts Boolean mini IDs in unindexed FlatGeobuf inputs because its temporary indexed copy drops the field subtype. The equivalent indexed input is correctly rejected.

**Implementation:**

- Validate required ID field definitions on the original input before creating an indexed copy.
- Require the existing integer base types and absence of an incompatible subtype for mini IDs and downstream targets.
- Preserve relevant field definitions when copying selected fields: base type, subtype, width, precision, and nullability where supported by the driver.
- Preserve CRS and geometry type, including dimensional information.
- Continue checking the resulting temporary file for random-read capability.
- Keep temporary products separate from source inputs and published stage products.
- Use the installed GDAL crate’s safe setters where available. Isolate any remaining subtype operation during Task 2.

**Tests:**

- Reject Boolean ID fields with and without a FlatGeobuf spatial index.
- Reject Boolean downstream fields with and without an index.
- Accept valid integer inputs in both storage layouts.
- Verify that temporary copying preserves the selected schema, attribute values, null/unset semantics, CRS, and geometry.
- Verify that failed validation preserves inputs and existing outputs.

**Acceptance:** Index availability cannot change whether an input schema is accepted.

### 1.3 Resolve output-directory identity consistently

**Confirmed behavior:** Repeating preparation through a directory symlink fails when optional outputs are recorded under the canonical directory in the previous manifest.

**Implementation:**

- Establish one execution helper for output-directory identity.
- For an existing directory, canonicalize it before manifest ownership checks.
- For a missing directory, retain an absolute path without creating it during preflight validation.
- After directory creation, use its canonical path for publication and recorded output paths.
- Apply the same resolution in preparation’s CLI preflight and library entry point.
- Compare manifest records against the resolved directory while retaining strict filename and parent-directory checks.
- Resolve directory identity only; preserve the existing behavior that replaces output-file symlink entries without following their targets.
- Preserve legacy preparation-manifest support and rejection of symlink manifests that claim ownership of optional products.

**Tests:**

- Create outputs containing an optional raster, then overwrite through a directory symlink.
- Repeat with an existing directory path containing `.` or `..`.
- Verify CLI and library behavior.
- Reject manifest records pointing outside the resolved output directory or naming the wrong file.
- Verify that unrelated files, input files, and output-file symlink targets remain protected.

**Acceptance:** Equivalent directory paths behave identically without weakening ownership checks.

## Task 2 — Simplify the architecture around spatial ownership

### 2.1 Establish a single private subsystem

Add a private root-level `spatial` module. Expose its supported internal interface through `pub(crate)` items; keep implementation submodules private.

Use five implementation areas beneath its facade:

| Area | Responsibility |
|---|---|
| Raster | Dataset access, window reads/writes, masks, metadata, staging rasters, rasterization, and COG conversion |
| Vector | Layer access, schema metadata, field presence, feature access, streaming writes, and temporary indexing |
| Geometry | Validation, predicates, spatial indexes, unions, representative points, and geometry conversion |
| CRS | Coordinate transforms, axis conventions, source-ellipsoid initialization, and reusable spatial measurements |
| Native calls | The small set of direct GDAL-sys operations unavailable through suitable safe APIs |

Move existing implementations into these owners. Do not maintain a second implementation behind forwarding helpers in the former I/O module.

The dependency direction is:

```mermaid
flowchart LR
    CLI --> Stages["Five preprocessing stages"]
    Stages --> Spatial["Private spatial facade"]
    Stages --> Execution["Execution and publication"]
    Spatial --> Native["GDAL / GEOS"]
```

Spatial must not import preprocessing stages, stage specifications, stage reports, CLI code, manifests, progress reporting, or scheduling machinery.

### 2.2 Define the boundary without leaking native types

Stage-facing signatures must not expose GDAL or GEOS datasets, layers, features, geometries, buffers, traits, pointers, or enum types.

Use concrete internal handles only where ownership or reuse requires them:

- Raster handles own datasets and perform bounded reads and writes.
- Vector readers and writers own dataset access and expose borrowed row operations.
- Geometry and index handles retain reusable native objects.
- CRS/measurement handles retain reusable transforms and ellipsoid state.
- The cache guard owns process-wide native-cache changes and restoration.

Use ordinary Rust values for coordinates, bounds, windows, grids, masks, numeric buffers, field metadata, and scalar field values.

Retain field-type distinctions needed by current contracts, including integer width and subtype. Do not normalize source IDs or replace missing values inside the spatial reader; preprocessing remains responsible for those scientific rules.

Move `Grid` and `Window` into spatial because they describe spatial data. Keep mini attributes, source-ID conventions, network topology, and topological ordering in preprocessing.

Raster interfaces must support the data types currently used without exposing `GdalType` bounds. Implement only the required concrete operations or supported-type dispatch; do not introduce a general raster type system.

### 2.3 Keep scientific decisions in their stages

| Spatial operation | Decision retained in the stage |
|---|---|
| Read field values and definitions | Which fields the stage requires and which values are scientifically valid |
| Report containment and boundary relationships | Ownership precedence, overlap rejection, and boundary ties |
| Rasterize supplied geometries and labels | Label order, touched-cell policy, and drainage collision rules |
| Union supplied geometries | Membership of each aggregated mini |
| Transform coordinates and measure spatial distances | Routing decisions, HAND/LTND calculations, and sampling statistics |

Spatial may validate native-operation preconditions and report spatial facts. It must not select outlets, assign mini IDs, choose aggregation members, resolve network ancestry, or apply sampling failure policy.

Retain stage-level error context when wrapping spatial failures.

### 2.4 Remove misplaced shared responsibilities

- Move generic path, publication, manifest-envelope, and worker helpers out of vector I/O into execution.
- Move `VectorBudget` into execution without changing its allocation formula or worker-admission behavior.
- Move the GDAL cache guard into spatial without changing its lock lifetime, resizing rules, poison recovery, or restoration on success, error, and panic.
- Move preparation-specific previous-output discovery and raster-name validation into preparation. Share these between its CLI and library paths.
- Keep preparation-specific removal of named-raster paths from manifest parameters in preparation. Execution remains responsible for generic envelope serialization, hashing, runtime capture, and publication.
- Keep existing public stage and progress paths working. Preserve the currently exposed empty plumbing namespaces where necessary without retaining duplicate implementations.

Do not split execution into additional layers during this task.

### 2.5 Preserve native ownership and performance

- Keep per-worker dataset opening and existing synchronized shared-dataset access patterns.
- Do not add a global lock around all spatial operations.
- Preserve the process-wide lock specifically required for GDAL cache configuration.
- Do not add `unsafe impl Send` or `Sync` to make the extraction compile.
- Make geometry-index handles own the backing objects they require and destroy native indexes before dependent backing state.
- Preserve bounded geometry caches and existing retained-memory accounting.
- Keep geometry encoded as WKB at existing serialization or ownership-transfer boundaries; do not introduce extra encode/decode cycles between internal method calls.
- Avoid new whole-raster reads, additional dataset scans, retained dataset-sized buffers, or dynamic dispatch inside cell-processing loops.
- Consolidate the three source-ellipsoid/degree-normalization implementations into one shared initialization path.

### 2.6 Acceptance criteria for simplification

The extraction is complete only when:

- Production GDAL, GDAL-sys, and GEOS references outside spatial are zero.
- Spatial references to preprocessing or execution namespaces are zero.
- Scientific stages use only the spatial facade, not its implementation modules.
- Generic publication code no longer lives in vector I/O.
- Source-ellipsoid initialization has one implementation.
- Old implementations and unnecessary forwarding helpers are removed.
- No dependency, Cargo package, runtime flag, generic backend interface, or additional scheduling layer is introduced.
- A before/after production-line-count report explains any growth in terms of necessary ownership, validation, or boundary interfaces.

## Task 3 — Enforce practices and require CI for merging

### 3.1 Compiler and lint policy

Set the default Cargo unsafe-code lint to `deny` for all targets.

Add `forbid(unsafe_code)` to preprocessing so nested modules cannot introduce exceptions. Production unsafe-code allowances are permitted only inside spatial’s native-call implementation.

Require:

- `clippy::undocumented_unsafe_blocks`
- `clippy::allow_attributes_without_reason`
- The standard Clippy checks with warnings treated as errors

Every remaining unsafe block must explain the actual safety conditions: live owners, valid pointers and indices, string lifetimes, exclusive access where required, and ownership transfer where applicable. Comments must substantiate the call, not merely identify the foreign function.

Retain narrow, justified lint exceptions where appropriate. Do not enable all pedantic or restriction lints globally.

### 3.2 Test-only exceptions

Keep integration fixtures and scientific comparators independent of the production spatial implementation where this helps detect mistakes.

Safe GDAL/GEOS calls remain permitted in integration tests and Jacui comparison support.

Concentrate test-only unsafe operations in two support modules:

- A native fixture helper for raster-unit setters, field-subtype setup/query, and cache inspection.
- A Unix terminal helper for pseudoterminal creation, descriptor ownership, and nonblocking configuration.

Remove corresponding unsafe blocks from test bodies and comparison code. Apply the same safety-comment and lint-reason requirements to these helpers.

Production native-call helpers and these two test helpers are the complete unsafe-exception list. Do not add broad exceptions for whole test suites, examples, stages, or the spatial subsystem.

### 3.3 Add a small architecture policy check

Add one dependency-free Python check, using the standard library, with focused self-tests.

Enforce:

- Native crate imports and qualified references occur only under spatial in production source, including aliases and grouped imports.
- Spatial does not refer to preprocessing or execution namespaces.
- Unsafe-code suppression attributes occur only in the three approved implementation/helper files.
- Native dependencies are not renamed or re-exported to evade the boundary.
- Spatial implementation modules remain private and no native type is re-exported through the facade.
- No external module file is attached to spatial from outside its directory.

Use conservative source checks and compiler privacy rules. Do not build a Rust parser, introduce a new lint framework, or add dependencies.

The check is a maintainability guard for ordinary source changes; it is not a compiler-level dependency firewall.

Self-tests must cover valid layouts and violations involving direct imports, aliases, grouped imports, fully qualified references, multiline attributes, reverse dependencies, and unauthorized module exposure.

### 3.4 Implement GitHub Actions CI

Create one workflow with a single stable required job named **`mgb-quality`**.

Run it for:

- Every pull request, without path filters.
- Pushes to `main` and the active `refactor/rust-architecture` integration branch.
- Manual dispatch.

Do not use `pull_request_target`, job-level skip conditions, or `continue-on-error` for required checks.

Use a GitHub-hosted Linux runner with a Debian trixie container, matching the distribution used by the existing devcontainer. Install the existing native dependencies plus Python, Git, curl, and certificate support. Install Rust and its components from the committed toolchain configuration.

Keep one environment and one job. Do not add an operating-system matrix, published CI image, fixture-download service, or dependency-update automation.

Set workflow permissions to `contents: read`. Record resolved Rust, GDAL, GEOS, and PROJ versions in the build log.

Run these checks sequentially:

```bash
python3 -m unittest discover -s tools -p 'test_*.py'
python3 tools/check_architecture.py
cargo fmt --all -- --check
cargo clippy --all-targets --locked -- \
  -D warnings \
  -D clippy::undocumented_unsafe_blocks \
  -D clippy::allow_attributes_without_reason
cargo test --all-targets --locked
```

Use the repository root as the workflow working directory; `mgb_builder` is the local checkout directory, not a directory inside the GitHub repository.

Set a 30-minute job timeout. A failed check must fail the job. Superseded runs for the same PR may be cancelled; cancellation must never produce a successful required result.

### 3.5 Configure merge enforcement

Workflow YAML alone does not make checks mandatory.

After the job has produced a check result, configure repository rules for `main` and for `refactor/rust-architecture` while it accepts implementation PRs:

- Require `mgb-quality`, with GitHub Actions as the expected source.
- Require branches to be up to date before merging.
- Apply requirements to administrators and leave no routine bypass.
- Block force pushes and branch deletion.

Preserve existing review requirements; adding reviewer-count, signing, deployment, or merge-queue policies is outside this task.

Verify that the actual repository settings enforce the required check. GitHub documents status-source selection, strict status checks, and administrator bypass behavior in its [protected-branch guidance](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-protected-branches/about-protected-branches#require-status-checks-before-merging).

If repository permissions prevent applying these settings, mark merge enforcement outstanding. Do not describe Task 3 as complete merely because the workflow passes.

### 3.6 Document the policy

Update repository guidance with:

- Allowed dependency directions and spatial ownership.
- The unsafe-exception list and required safety explanations.
- Local equivalents of all CI commands.
- Required-check name and merge-rule requirements.
- The distinction between ordinary CI and explicit captured regression.

Keep stable rules in repository guidance. Remove the implementation plan from `.dev/pr` once all three tasks are implemented and verified, following existing repository conventions.

## Validation, rollout, and completion

### Implementation sequence

1. Commit focused reproductions and Task 1 corrections.
2. Record a corrected baseline using existing release-build Jacui tools.
3. Extract spatial operations incrementally, keeping builds and relevant tests passing.
4. Remove old implementations and consolidate duplicated spatial setup.
5. Enable lint and architecture policies once the source conforms.
6. Add the CI workflow, verify its failure behavior, and apply merge rules.
7. Run final scientific and performance comparisons and attach the evidence to the implementation review.

Each implementation commit must compile. Temporary allowances or forwarding helpers used during extraction must be removed before completion.

### Scientific verification

- Verify captured fixture checksums before candidate runs.
- Run all five stages for BHAE, TDXHydro, and HydroSHEDS.
- Compare decoded products with existing references using the established exact checks and numerical tolerances.
- Exercise serial and parallel execution, existing cache-restoration tests, worker error/panic handling, publication rollback, masks, geometry ordering, CRS variants, and memory admission.
- Keep candidate outputs in fresh directories outside inputs, expected products, and scratch.
- Do not regenerate expected products to accommodate differences introduced by the extraction.

Full captured regression remains explicitly invoked. Missing fixtures must fail the requested run rather than silently skip it.

### Performance verification

Use the same release toolchain, native libraries, machine, inputs, worker limits, I/O slots, and memory budget before and after extraction.

For each network, perform one warm-up and three measured full-pipeline runs. Compare median elapsed time and peak RAM from existing stage manifests.

Investigate and resolve a regression exceeding 10% in a stage’s median elapsed time or measured peak RAM before completing the refactor. Do not compare fresh results against historical runtime measurements from a different environment.

Also inspect the implementation for additional geometry conversions, raster scans, or retained buffers; timing alone cannot establish that overhead was avoided.

### CI and merge-rule verification

Use disposable checks or test branches to demonstrate that each of the following makes `mgb-quality` fail:

- A forbidden native import.
- An unauthorized unsafe allowance.
- An unsafe block without its safety explanation.
- A lint violation.
- Incorrect formatting.
- A failing test.

Verify that a PR cannot merge while the required result is failing or pending. Restore a passing branch and verify that the check becomes green. Never merge the deliberately failing changes.

### Completion checklist

- All three reproduced bugs have regression coverage.
- Valid-input scientific outputs retain their existing contracts.
- Production spatial access has one private owner.
- Native lifetimes, concurrency, cache restoration, and bounded processing are preserved.
- Architecture checks and focused checker tests pass.
- Formatting, Clippy, and ordinary tests pass locally and in CI.
- Full Jacui comparisons and performance evidence are recorded.
- Required merge checks are confirmed in repository settings.
- No temporary bypass, duplicate implementation, or unneeded dependency remains.

**Not performed:** implementation, full Jacui execution, performance measurements, or remote merge-rule inspection and changes.

**Risks for future implementation:** extraction can introduce geometry copies or change handle lifetimes; mandatory merging also depends on repository permissions to apply the rules.
