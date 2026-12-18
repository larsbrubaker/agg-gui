//! Controls shared by mesh previews. The AA choices come from MatterCAD (LICENSE-MatterCAD).
use crate::{
    camera::{OrbitMode, Projection},
    navigation::NavigationDisplay,
    MeshViewer,
};

/// The Anti-aliasing setting's choices, in the order the Settings list offers them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AntiAliasing {
    /// The view's own choice: up to 3x, fewer samples where the device or screen calls for it.
    #[default]
    Auto,
    /// No supersampling (1x).
    Off,
    /// 2x2 samples a pixel.
    X2,
    /// 3x3 samples a pixel.
    X3,
    /// 4x4 samples a pixel.
    X4,
}

impl AntiAliasing {
    /// Every choice, in the Settings list's order.
    pub const ALL: [AntiAliasing; 5] = [
        AntiAliasing::Auto,
        AntiAliasing::Off,
        AntiAliasing::X2,
        AntiAliasing::X3,
        AntiAliasing::X4,
    ];

    /// The text the setting is stored as: "auto", or the factor ("1" to "4").
    pub fn setting_text(self) -> &'static str {
        match self {
            AntiAliasing::Auto => "auto",
            AntiAliasing::Off => "1",
            AntiAliasing::X2 => "2",
            AntiAliasing::X3 => "3",
            AntiAliasing::X4 => "4",
        }
    }

    /// The choice stored as `text` ([`Self::setting_text`], surrounding space ignored); anything
    /// else, a value from a later version or a garbled file included, reads as Auto, the choice
    /// that always draws.
    pub fn from_setting_text(text: &str) -> AntiAliasing {
        match text.trim() {
            "1" => AntiAliasing::Off,
            "2" => AntiAliasing::X2,
            "3" => AntiAliasing::X3,
            "4" => AntiAliasing::X4,
            _ => AntiAliasing::Auto,
        }
    }

    /// The factor an explicit pick asks for, `None` for Auto.
    pub fn factor(self) -> Option<u32> {
        match self {
            AntiAliasing::Auto => None,
            AntiAliasing::Off => Some(1),
            AntiAliasing::X2 => Some(2),
            AntiAliasing::X3 => Some(3),
            AntiAliasing::X4 => Some(4),
        }
    }
}

/// Defaults are a solid, lit surface. Translucent surfaces use six peeled layers.
#[derive(Clone, Copy, Debug)]
pub struct RenderOptions {
    pub lighting: Option<crate::lighting::LightingData>,
    pub anti_aliasing: AntiAliasing,
    /// Zero uses simple alpha blending instead of sorting transparent layers.
    pub peel_layers: i32,
    /// Straight RGBA in display space.
    pub color: [f32; 4],
    /// Opaque viewport background in display space.
    pub background: [f32; 3],
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            lighting: Some(Default::default()),
            anti_aliasing: AntiAliasing::Auto,
            peel_layers: crate::peel::DEFAULT_DEPTH_PEELING_LAYERS,
            color: [0.31, 0.67, 0.78, 1.],
            background: [0.91, 0.94, 0.95],
        }
    }
}

/// Hosts choose which actions to expose. Keyboard and toolbar use the same transitions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewAction {
    Fit,
    Ortho,
    Wire,
    Light,
    Transparent,
    Peel,
    Aa,
    Trackball,
    Navigation,
}

impl ViewAction {
    pub const ALL: [Self; 9] = [
        Self::Fit,
        Self::Ortho,
        Self::Wire,
        Self::Light,
        Self::Transparent,
        Self::Peel,
        Self::Aa,
        Self::Trackball,
        Self::Navigation,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Fit => "Fit",
            Self::Ortho => "Ortho",
            Self::Wire => "Wire",
            Self::Light => "Light",
            Self::Transparent => "X-ray",
            Self::Peel => "Peel",
            Self::Aa => "AA",
            Self::Trackball => "Trackball",
            Self::Navigation => "Nav",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::Fit => "Fit to view (F)",
            Self::Ortho => "Orthographic projection (O)",
            Self::Wire => "Show triangle edges (W)",
            Self::Light => "MatterCAD lighting (L)",
            Self::Transparent => "Make the model transparent (X)",
            Self::Peel => "Dual depth peeling for transparent surfaces (P)",
            Self::Aa => "Automatic supersampling (A)",
            Self::Trackball => "Free rotation (T)",
            Self::Navigation => "Show navigation cube and controls (N)",
        }
    }

    pub fn from_key(key: char) -> Option<Self> {
        Some(match key.to_ascii_lowercase() {
            '0' | 'f' => Self::Fit,
            'o' => Self::Ortho,
            'w' => Self::Wire,
            'l' => Self::Light,
            'x' => Self::Transparent,
            'p' => Self::Peel,
            'a' => Self::Aa,
            't' => Self::Trackball,
            'n' => Self::Navigation,
            _ => return None,
        })
    }

    pub fn active(self, view: &MeshViewer) -> bool {
        match self {
            Self::Fit => false,
            Self::Ortho => view.camera.projection == Projection::Orthographic,
            Self::Wire => view.wireframe,
            Self::Light => view.options.lighting.is_some(),
            Self::Transparent => view.options.color[3] < 1.,
            Self::Peel => view.options.peel_layers > 0,
            Self::Aa => view.options.anti_aliasing != AntiAliasing::Off,
            Self::Navigation => view.navigation.display != NavigationDisplay::Hidden,
            Self::Trackball => view.camera.orbit_mode == OrbitMode::Trackball,
        }
    }

    pub fn apply(self, view: &mut MeshViewer) {
        let on = !self.active(view);
        match self {
            Self::Fit => view.home(),
            Self::Ortho => {
                view.camera.projection = if on {
                    Projection::Orthographic
                } else {
                    Projection::Perspective
                }
            }
            Self::Wire => view.wireframe = on,
            Self::Light => view.options.lighting = on.then(Default::default),
            Self::Transparent => view.options.color[3] = if on { 0.38 } else { 1. },
            Self::Peel => {
                view.options.peel_layers = if on {
                    crate::peel::DEFAULT_DEPTH_PEELING_LAYERS
                } else {
                    0
                }
            }
            Self::Aa => {
                view.options.anti_aliasing = if on {
                    AntiAliasing::Auto
                } else {
                    AntiAliasing::Off
                }
            }
            Self::Navigation => {
                view.navigation.release();
                view.navigation.display = if on {
                    NavigationDisplay::Ring
                } else {
                    NavigationDisplay::Hidden
                };
            }
            Self::Trackball => {
                view.navigation.cancel_turn();
                view.camera.orbit_mode = if on {
                    OrbitMode::Trackball
                } else {
                    OrbitMode::Turntable
                };
                if !on {
                    view.camera.snap_to_turntable_alignment();
                }
            }
        }
    }
}
