# Remaining capabilities

The frozen preprocessing reference defines [ROI selection](../../docs/stage1_roi_cli.md),
[mini-basin aggregation](../../docs/stage2_aggregation_cli.md),
[raster preparation](../../docs/stage3_prepare_data.md),
[terrain products](../../docs/stage4_terrain_cli.md), and
[mini-basin sampling](../../docs/stage5_mini_sampling_cli.md).

The five preprocessing stages are implemented under `mgb::prepro`.
Two additional capabilities remain planned:

| Capability                    | Intended result                                         |
| ----------------------------- | ------------------------------------------------------- |
| [HRU mapping](hru_mapping.md) | HRU classes derived from terrain and land-cover inputs. |

These documents describe intended capabilities, not frozen reference
contracts. Unsettled scientific definitions and file details are identified
in each document. Active implementation plans belong in `.dev/` and are
removed once applied.

## Dependency maintenance

| Plan | Work owned here |
| --- | --- |
| [Active upstream contributions](../pr/upstream-spatial-contributions.md) | Four Terrio capabilities being implemented, including shared FGB/GeoPackage I/O. |
| [MGB adaptations and vendor removal](remove-vendored-spatial-dependencies.md) | Public-API adapters, dependency/test/docs cleanup, removal and qualification. |
