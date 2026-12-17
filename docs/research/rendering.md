# How other renderers do it, and what we take from them

Research for the two Bhippi renderers: **Bhippi Renderer** (CPU path tracer, `render/probes.rs` + `render/film.rs`) and **Bhippi Eevee Plus** (the wgpu viewport, `render/mod.rs` + `render/game.wgsl`). Written 2026-12-17.

Sources are public papers, talks and product manuals. No code was taken from any of them (plan §13A.0). V-Ray, Redshift and Arnold are closed products, so this covers what their makers publish, not their internals.

## Summary

| Topic | What the others do | What we do with it |
|---|---|---|
| Light size | Sun and lamps have a size; size sets shadow softness, not brightness | `Light.size` (degrees for the sun, metres for lamps) |
| Soft shadows, offline | Sample points over the light, combined with surface samples (MIS) | Same, in the film path |
| Soft shadows, real time | Blocker distance sets blur width (PCSS), or several short rays per pixel (Unreal SMRT) | PCSS-style; width should follow the light's size |
| Choosing lights | Light trees, light caches, learned choice | Not needed at our scene sizes yet; first thing to add for many lights |
| Noise control | Adaptive sampling: spend samples where the error is | Not done yet |
| Fireflies | Clamp bounced light; widen roughness along a path | Both, in the film path |
| Glass shadows | Often approximated: shadow rays ignore refraction | Light is traced through solid glass first (photon mapping); thin panes keep the approximation |

## V-Ray (Chaos)

- The sun's size multiplier changes the visible disc and how blurred shadows are, while brightness stays the same. Larger area lights give blurrier shadows.
- Subdivision settings are squared to get the sample count, and a noise threshold decides when to stop.
- Adaptive Lights picks lights using information gathered in the Light Cache. In Chaos's own 168-light tests, full / probabilistic / adaptive took 110 / 166 / 45 s, 56 / 72 / 25 s and 84 / 43 / 30 s. These are the vendor's numbers.
- Related paper: Bayesian light sampling learns which lights matter at a place, including whether they are blocked. Its authors are from Charles University and Render Legion. Whether V-Ray uses this exact method: `[unverified]`.

Sources: [sun](https://documentation.chaos.com/space/VMAX/113587755.md), [area lights](https://documentation.chaos.com/space/VMAX/113587751.md), [samplers](https://documentation.chaos.com/space/VMAX/113587677.md), [noise threshold](https://documentation.chaos.com/space/VMAX/113575647.md), [adaptive lights](https://www.chaos.com/blog/understanding-adaptive-lights), [Vévoda 2018](https://cgg.mff.cuni.cz/~jaroslav/papers/2018-bayesianlighting/2018-vevoda-bayesianlighting-paper.pdf).

## Redshift (Maxon)

- Unified Sampling takes between a minimum and maximum number of samples per pixel and stops at an error threshold: 0.01 by default, 0.003 suggested for production. Automatic Sampling has existed since 3.0.11.
- Sun Disk Scale (0–30) controls shadow blur.

Sources: [Unified Sampling](https://help.maxon.net/c4d/en-us/Content/_REDSHIFT_/html/Unified+Sampling.html), [Sun and Sky](https://help.maxon.net/r3d/3dsmax/en-us/Content/html/Sun+and+Sky.html).

## Arnold (Autodesk, and Sony Imageworks' own version)

- Lights are normalised by default: changing size changes softness, not brightness. Shadow rays per light are samples² × camera samples. MIS is on by default.
- The Imageworks paper describes a light tree that splits where needed (typically 1–20 lights sampled), clamping after the first bounce, widening roughness along a path, shadow rays that ignore refraction, and adaptive sampling driven by the variance of the mean with neighbouring pixels considered.
- The Autodesk Arnold paper (Georgiev 2018) could not be downloaded, so nothing here comes from it.

Sources: [Arnold lights](https://help.autodesk.com/cloudhelp/ENU/AR-Core/files/arnold_user_guide_ac_lights_html.html), [Imageworks Arnold, 2018](https://fpsunflower.github.io/ckulla/data/2018_tog_spi_arnold.pdf).

## Unreal Engine

- **Virtual Shadow Maps:** 16k virtual maps split into 128×128 pages. Softness comes from Shadow Map Ray Tracing: 8 rays with 4–8 samples each, driven by Source Radius or Source Angle, with the penumbra clamped.
- **MegaLights:** a fixed number of rays per pixel however many lights there are, visible-light lists per 8×8 tile, at most 20 % of samples to hidden lights, blue noise over space and time, one denoiser, and screen traces for contact shadows.
- **Lumen:** screen probes at 1/16 resolution backed by a world radiance cache, importance sampling of light and surface together, plus contact occlusion.

Sources: [Virtual Shadow Maps](https://dev.epicgames.com/documentation/en-us/unreal-engine/virtual-shadow-maps-in-unreal-engine), [MegaLights, SIGGRAPH 2025](https://www.advances.realtimerendering.com/s2025/content/MegaLights_Stochastic_Direct_Lighting_2025.pdf), [Lumen, SIGGRAPH 2022](https://advances.realtimerendering.com/s2022/SIGGRAPH2022-Advances-Lumen-Wright%20et%20al.pdf).

## Percentage-closer soft shadows (NVIDIA, 2005)

`penumbra = (receiver − blocker) × light size / blocker`. Shadows are sharp at the contact point and widen with distance. The paper's example uses 36 blocker and 64 filter samples.

Source: [Fernando 2005](https://developer.download.nvidia.com/shaderlibrary/docs/shadow_PCSS.pdf).

The real sun is about 0.53° across, which is also the [USD distant light default](https://openusd.org/release/user_guides/schemas/usdLux/DistantLight.html).

## Why our shadows looked like flat vector shapes

Compared with Cycles on the fox scene, the old Bhippi Renderer had three faults:

1. No glossy reflection on surfaces, so a shadowed floor was one flat colour.
2. Lamps were treated as points, so only the sun had a soft edge.
3. The display curve crushed dark tones, removing the detail inside shadows.

After that, glass still had almost no shadow, because shadow rays went straight through it. `probes/focus.rs` now sends light through each piece of solid glass before the picture starts (Jensen 1996), and shadow rays stop at that glass.

All three are changed in `film.rs` and the film branch of `probes.rs`. At 960×720 and 64 samples the fox went from 10.9 s to 13.9 s (one run each, owner's PC). Cycles at 256 samples took 271 s; the sample counts differ, so that is not a speed comparison.

## Next, in order

1. Adaptive sampling with an error threshold, as Redshift, V-Ray and Arnold all have.
2. A light tree, once scenes have dozens of lights.
3. Several short shadow rays per pixel in Eevee Plus, if PCSS stays too coarse at wide penumbras.
