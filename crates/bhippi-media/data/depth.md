# depth.bin

The numbers a network has learned to tell how near each place of a picture is:
**Depth Anything V2 Small**, by Lihe Yang, Bingyi Kang, Zilong Huang, Zhen Zhao,
Xiaogang Xu, Jiashi Feng and Hengshuang Zhao (2024), whose eye began as DINOv2
by Meta AI. Source: <https://github.com/DepthAnything/Depth-Anything-V2>, the
file `model.safetensors` of `Depth-Anything-V2-Small-hf`.

Licence: Apache License 2.0; its text is in `vendor/gpui/LICENSE-APACHE`. Only
the Small model has this licence. The larger ones may not be used for a product.

**Changed by Bhippi:** packed from 99 MB to 17.9 MB. Each number of the large
tables has five bits, with one 16-bit scale for every 32 of them; all other
numbers have 16 bits. Nothing was trained anew. How it was made:

    cargo run -p bhippi-media --example pack_depth -- <model.safetensors> <depth.bin>

What reckons with it is our own Rust, `src/guess.rs`. How exact both are is in
`docs/media-tools-plan.md` §5.
