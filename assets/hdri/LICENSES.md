# Built-in HDRIs

The three studio HDRIs are from Poly Haven (https://polyhaven.com), released under CC0 (public domain), confirmed by the owner on 2026-12-10:

| Baked file | Original | Author page |
|---|---|---|
| `studio_small_09.bhdr` | `studio_small_09_4k.exr` | https://polyhaven.com/a/studio_small_09 |
| `ferndale_studio_11.bhdr` | `ferndale_studio_11_4k.exr` | https://polyhaven.com/a/ferndale_studio_11 |
| `historic_cloister_passage.bhdr` | `historic_cloister_passage_4k.exr` | https://polyhaven.com/a/historic_cloister_passage |

The originals go in `assets/hdri/src/` (not committed); `cargo xtask hdri` bakes them to 512×256 RGBE `.bhdr` files that ship with the app.
