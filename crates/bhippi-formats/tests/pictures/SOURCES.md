# Picture test files

Most picture tests make their sample files in code (`tests/pictures.rs`).
These few come from other projects, unchanged, with their licences:

| File | From | Licence |
|---|---|---|
| `yuv420p-lossy.avif` | `avif-rust` 0.3.0, `tests/native-pixel/` (synthetic test pattern, see its `tests/FIXTURES.md`) | MIT |
| `gray10le-lossy.avif` | `avif-rust` 0.3.0, `tests/native-pixel/` (synthetic, 10-bit grey) | MIT |
| `two-layers-red-green-1x1.psd` | `psd` 0.3.5, `tests/fixtures/` (green layer under a red one) | MIT OR Apache-2.0 |
| `transparent-top-layer-2x1.psd` | `psd` 0.3.5, `tests/fixtures/` (three layers, top one half transparent) | MIT OR Apache-2.0 |

Still missing (no permissive sample on this PC and no pure-Rust encoder to
make one): a HEIC photo and a Basis Universal (ETC1S/UASTC) texture. Their
tests are written against `BHIPPI_PICTURE_SAMPLES` (a folder holding
`sample.heic` and `sample.ktx2`) and say so when it is not set.
