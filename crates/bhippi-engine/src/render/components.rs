//! Scene components the game renderer draws (engine plan G2.15).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::world::{Registry, SceneComponent};

/// A built-in shape, 1 unit across before the entity's scale.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Primitive {
    Cube,
    Sphere,
    /// Flat, facing up (Y), 1 × 1.
    Plane,
    Cylinder,
    Capsule,
    /// Point up, standing on a round base.
    Cone,
    /// A ring lying flat.
    Torus,
    /// Flat and round, facing up (Y).
    Disc,
    /// An upright tube, open at both ends.
    Pipe,
}

impl Primitive {
    pub const ALL: [Primitive; 9] = [
        Primitive::Cube,
        Primitive::Sphere,
        Primitive::Plane,
        Primitive::Cylinder,
        Primitive::Capsule,
        Primitive::Cone,
        Primitive::Torus,
        Primitive::Disc,
        Primitive::Pipe,
    ];

    /// A sheet with one side only.
    pub fn is_flat(self) -> bool {
        matches!(self, Primitive::Plane | Primitive::Disc)
    }
}

/// Surface look (metallic-roughness PBR).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Surface {
    /// sRGB RGBA, 0–1.
    pub color: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
    /// Glow, linear RGB (can exceed 1).
    pub emissive: [f32; 3],
    /// Glass: how much of the light that is not reflected goes through, 0–1.
    /// `color` tints it, `roughness` frosts it. A closed shape bends light as
    /// a solid, an open sheet (plane, disc) is a thin pane. Above 0, the
    /// alpha of `color` is not used.
    #[serde(skip_serializing_if = "is_zero")]
    pub transmission: f32,
    /// Index of refraction, 1–3: water 1.33, glass 1.5, diamond 2.42.
    #[serde(skip_serializing_if = "is_glass_index")]
    pub ior: f32,
}

// Left out of files at their defaults, so scenes and light files made before
// glass existed stay byte for byte the same.
#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero(v: &f32) -> bool {
    *v == 0.0
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_glass_index(v: &f32) -> bool {
    *v == 1.5
}

impl Default for Surface {
    fn default() -> Self {
        Self {
            color: [0.8, 0.8, 0.8, 1.0],
            metallic: 0.0,
            roughness: 0.6,
            emissive: [0.0; 3],
            transmission: 0.0,
            ior: 1.5,
        }
    }
}

/// Draws a model file or a built-in shape at the entity.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct MeshRenderer {
    /// A model file relative to the project (`.glb`, `.gltf`, `.fbx`, `.obj`…).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// A built-in shape, when there is no model.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub primitive: Option<Primitive>,
    /// For primitives; models use their own materials unless `tint` is set.
    pub surface: Surface,
    /// One-metre world grid on a ground plane, with stronger lines every five metres.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub ground_grid: bool,
    /// Multiplies a model's own colours.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tint: Option<[f32; 4]>,
    /// Another colour for what a vehicle is painted with (its file says which
    /// materials are paint). Glass, lamps, trim and a second colour keep
    /// theirs, and so does dirt that the file's pictures show.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paint: Option<[f32; 3]>,
    pub cast_shadows: bool,
    pub visible: bool,
}

impl Default for MeshRenderer {
    fn default() -> Self {
        Self {
            model: None,
            primitive: Some(Primitive::Cube),
            surface: Surface::default(),
            ground_grid: false,
            tint: None,
            paint: None,
            cast_shadows: true,
            visible: true,
        }
    }
}

impl SceneComponent for MeshRenderer {
    fn check(&self) -> Result<(), String> {
        if self.model.is_none() && self.primitive.is_none() {
            return Err(
                "give a model file (\"model\") or a built-in shape (\"primitive\": \"cube\")"
                    .into(),
            );
        }
        let s = &self.surface;
        if !(0.0..=1.0).contains(&s.metallic) || !(0.0..=1.0).contains(&s.roughness) {
            return Err("metallic and roughness are 0 to 1".into());
        }
        if !(0.0..=1.0).contains(&s.transmission) {
            return Err("transmission is 0 (solid) to 1 (glass)".into());
        }
        if !(1.0..=3.0).contains(&s.ior) {
            return Err("ior is 1 to 3 (water 1.33, glass 1.5, diamond 2.42)".into());
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LightKind {
    /// The sun: parallel rays along the entity's −Z.
    Directional,
    /// A bulb: every way from the entity, fading to nothing at `range`.
    Point,
    /// A cone along the entity's −Z.
    Spot,
}

/// A light at the entity.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Light {
    pub kind: LightKind,
    /// Linear RGB, 0–1.
    pub color: [f32; 3],
    /// Directional: lux-like scale (3 is bright daylight). Point and spot:
    /// brightness at 1 m.
    pub intensity: f32,
    /// Point and spot: metres to fade out.
    pub range: f32,
    /// Spot: full brightness inside `inner_angle`, none past `outer_angle` (degrees, half-angles).
    pub inner_angle: f32,
    pub outer_angle: f32,
    /// Suns and spots always; in Eevee Plus a point light casts one once its
    /// `size` is set and the shadow atlas has room.
    pub shadows: bool,
    /// How big the light is: what makes its shadows soft. Directional: how
    /// wide the sun looks, in degrees (0.53 is the real sun in clear air).
    /// Point and spot: the bulb's radius in metres. 0 is perfectly sharp.
    /// Left out: 2 degrees, or 0.08 metres. The brightness stays the same.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<f32>,
    /// Point and spot: keep it out of baked light, for one that moves,
    /// flickers or is switched by a script. Without baked light every light
    /// is live anyway.
    pub live: bool,
}

impl Default for Light {
    fn default() -> Self {
        Self {
            kind: LightKind::Point,
            color: [1.0, 1.0, 1.0],
            intensity: 5.0,
            range: 10.0,
            inner_angle: 20.0,
            outer_angle: 30.0,
            shadows: true,
            size: None,
            live: false,
        }
    }
}

impl Light {
    /// Directional: the tangent of half the angle the light fills. Point and
    /// spot: its radius in metres.
    pub(crate) fn radius(&self) -> f32 {
        match self.kind {
            LightKind::Directional => (self.size.unwrap_or(2.0) * 0.5).to_radians().tan(),
            _ => self.size.unwrap_or(0.08),
        }
    }
}

impl SceneComponent for Light {
    fn check(&self) -> Result<(), String> {
        if !(self.intensity.is_finite() && self.intensity >= 0.0) {
            return Err("intensity must be 0 or more".into());
        }
        if self.kind != LightKind::Directional && !(self.range.is_finite() && self.range > 0.0) {
            return Err("range must be above 0 metres".into());
        }
        let most = if self.kind == LightKind::Directional { 90.0 } else { 100.0 };
        if self.size.is_some_and(|s| !(0.0..=most).contains(&s)) {
            return Err("size is 0 to 90 degrees for a directional light, 0 to 100 metres for a point or spot".into());
        }
        if self.kind == LightKind::Spot
            && !(0.0 < self.inner_angle
                && self.inner_angle <= self.outer_angle
                && self.outer_angle < 90.0)
        {
            return Err("spot angles: 0 < inner_angle ≤ outer_angle < 90 degrees".into());
        }
        Ok(())
    }
}

/// The 3D view, looking along the entity's −Z.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Camera {
    /// Vertical field of view, degrees.
    pub fov: f32,
    pub near: f32,
    pub far: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self { fov: 60.0, near: 0.1, far: 500.0 }
    }
}

impl SceneComponent for Camera {
    fn check(&self) -> Result<(), String> {
        if !(1.0..=170.0).contains(&self.fov) {
            return Err("fov is 1 to 170 degrees".into());
        }
        if !(self.near > 0.0 && self.far > self.near) {
            return Err("near must be above 0 and far above near".into());
        }
        Ok(())
    }
}

/// The background and soft ambient light (a static sky, tier A).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Sky {
    /// sRGB colours overhead, at the horizon and below it.
    pub top: [f32; 3],
    pub horizon: [f32; 3],
    pub ground: [f32; 3],
    /// How much the sky lights the scene (0 = black shadows).
    pub ambient: f32,
    /// Draw the sun's disc in the direction of the directional light.
    pub sun_disc: bool,
}

impl Default for Sky {
    fn default() -> Self {
        Self {
            top: [0.30, 0.50, 0.85],
            horizon: [0.75, 0.82, 0.90],
            ground: [0.30, 0.28, 0.26],
            ambient: 0.35,
            sun_disc: true,
        }
    }
}

impl SceneComponent for Sky {}

/// Where the soft light on things comes from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EnvironmentMode {
    /// The sky lights everything evenly, every frame.
    #[default]
    Live,
    /// From the file in `baked` (made by `lighting_bake`): the sky shadowed
    /// by the scene, light bounced off surfaces, and the still lamps.
    Baked,
    /// None: only the lights in the scene. What they do not reach is black.
    None,
}

/// How the scene is lit beside its lights, and what is behind it. A scene
/// without one is live with the sky shown.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Environment {
    pub mode: EnvironmentMode,
    /// Show the sky behind the scene; else the `background` colour.
    pub show_sky: bool,
    /// Add cloud layers, sun haze, distance fog and sky reflections to live outdoor scenes.
    pub atmosphere: bool,
    /// Metres beyond the near field at which haze hides 99 percent of the scene.
    pub haze_distance: f32,
    /// sRGB, 0–1.
    pub background: [f32; 3],
    /// The baked light, `assets/light/<name>.light`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub baked: Option<String>,
}

impl Default for Environment {
    fn default() -> Self {
        Self {
            mode: EnvironmentMode::Live,
            show_sky: true,
            atmosphere: false,
            haze_distance: 66.0,
            background: [0.05, 0.05, 0.06],
            baked: None,
        }
    }
}

impl SceneComponent for Environment {
    fn check(&self) -> Result<(), String> {
        if !self.haze_distance.is_finite() || self.haze_distance < 1. {
            return Err("haze_distance must be at least one metre".into());
        }
        if self.mode == EnvironmentMode::Baked && self.baked.is_none() {
            return Err("baked light needs its file in \"baked\": run lighting_bake".into());
        }
        if self.background.iter().any(|c| !(0.0..=1.0).contains(c)) {
            return Err("background is three numbers from 0 to 1".into());
        }
        Ok(())
    }
}

pub fn register(registry: &mut Registry) {
    registry.register::<MeshRenderer>("mesh");
    registry.register::<Light>("light");
    registry.register::<Camera>("camera");
    registry.register::<Sky>("sky");
    registry.register::<Environment>("environment");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glass_fields_have_defaults_and_limits_and_stay_out_of_old_files() {
        let old = r#"{"color":[1.0,1.0,1.0,1.0],"metallic":0.0,"roughness":0.5,"emissive":[0.0,0.0,0.0]}"#;
        let surface: Surface = serde_json::from_str(old).unwrap();
        assert_eq!((surface.transmission, surface.ior), (0.0, 1.5));
        assert_eq!(serde_json::to_string(&surface).unwrap(), old);
        let check = |transmission, ior| {
            let surface = Surface { transmission, ior, ..Default::default() };
            MeshRenderer { surface, ..Default::default() }.check()
        };
        assert!(check(1.0, 1.0).is_ok() && check(0.5, 3.0).is_ok());
        for (t, i) in [(-0.1, 1.5), (1.1, 1.5), (f32::NAN, 1.5), (1.0, 0.9), (1.0, 3.1)] {
            assert!(check(t, i).is_err(), "{t} {i}");
        }
    }
}
