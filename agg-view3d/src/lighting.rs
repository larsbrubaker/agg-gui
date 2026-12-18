//! MatterCAD's eye-space light rig and its uniform layout. See LICENSE-MatterCAD.
/// The light rig's values. Colors are RGB.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightingData {
    /// A flat ambient added to both hemisphere halves.
    pub ambient_light: [f32; 3],
    /// Ambient a face pointing up the screen receives.
    pub sky_ambient: [f32; 3],
    /// Ambient a face pointing down the screen receives.
    pub ground_ambient: [f32; 3],
    pub diffuse_light0: [f32; 3],
    pub light_direction0: [f32; 3],
    pub diffuse_light1: [f32; 3],
    pub light_direction1: [f32; 3],
    /// Brightness of the untinted highlight off light 0; 0 turns it off.
    pub specular_strength: f32,
    /// Blinn-Phong exponent.
    pub specular_power: f32,
    /// Brightness of the untinted rim on faces edge-on to the viewer; 0 turns it off.
    pub rim_strength: f32,
}

impl Default for LightingData {
    /// MatterCAD's one light rig: a cool-sky / warm-ground hemisphere, a key light from the upper
    /// left, a faint fill from the right and a faint tight highlight. It puts a white box's faces
    /// at about 0.88 top, 0.76 keyed side and 0.60 far side. Every view, thumbnail, the About
    /// logo, the controls and the node designer draw with it.
    fn default() -> Self {
        LightingData {
            ambient_light: [0.0; 3],
            sky_ambient: [0.44, 0.46, 0.50],
            ground_ambient: [0.33, 0.31, 0.29],
            diffuse_light0: [0.58; 3],
            light_direction0: [-0.6, 0.65, 1.0],
            diffuse_light1: [0.2; 3],
            light_direction1: [1.0, -0.3, 0.6],
            specular_strength: 0.1,
            specular_power: 60.0,
            rim_strength: 0.0,
        }
    }
}

/// The light uniform (b1, `Lights`): light 0's direction, the sky half of the hemisphere
/// ambient plus the flat ambient, light 0's diffuse; the same for light 1 with the ground half;
/// both lights on; then specular strength, specular power, rim strength. Directions are eye space
/// already (the lights are fixed to the camera), with w = 0.
pub fn light_uniform(lighting: &LightingData) -> [f32; 32] {
    let l = lighting;
    let a = l.ambient_light;
    let dir = |d: [f32; 3]| [d[0], d[1], d[2], 0.0];
    let diffuse = |d: [f32; 3]| [d[0], d[1], d[2], 1.0];
    let ambient = |h: [f32; 3]| [h[0] + a[0], h[1] + a[1], h[2] + a[2], 1.0];
    let rows = [
        dir(l.light_direction0),
        ambient(l.sky_ambient),
        diffuse(l.diffuse_light0),
        dir(l.light_direction1),
        ambient(l.ground_ambient),
        diffuse(l.diffuse_light1),
        [1.0, 1.0, 0.0, 0.0],
        [l.specular_strength, l.specular_power, l.rim_strength, 0.0],
    ];
    let mut out = [0.0; 32];
    for (i, r) in rows.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(r);
    }
    out
}

/// WGSL source for use in a host shader via `concat!`.
#[macro_export]
macro_rules! lighting_wgsl {
    () => {
        r#"
struct Lights
{
	// 8 float4s = 128 bytes. Positions are already in eye space: the lights are fixed to the camera,
	// so the shader applies no modelview to them.
	light0Position : vec4<f32>,
	// The sky half of the hemisphere ambient: what a face pointing straight up the screen receives.
	light0Ambient : vec4<f32>,
	light0Diffuse : vec4<f32>,
	light1Position : vec4<f32>,
	// The ground half of the hemisphere ambient: what a face pointing straight down receives.
	light1Ambient : vec4<f32>,
	light1Diffuse : vec4<f32>,
	// x = light 0 enabled, y = light 1 enabled.
	flags : vec4<f32>,
	// x = specular strength, y = specular power, z = rim strength (0 turns a term off).
	surface : vec4<f32>,
};

// A light rig expressed entirely as data (LightingData): a sky/ground hemisphere
// ambient, two directional diffuse lights, an untinted Blinn-Phong highlight off light 0 and an
// untinted rim that brightens faces turned edge-on to the viewer. Everything is in eye space: "up" is
// the screen's up, and the view direction is taken as +z for every fragment - exact for the
// orthographic view and close enough under perspective for terms this soft.
fn lightSurface(lights : Lights, baseColor : vec3<f32>, viewNormal : vec3<f32>) -> vec3<f32>
{
	let normal = normalize(viewNormal);
	let hemisphere = mix(lights.light1Ambient.rgb, lights.light0Ambient.rgb, normal.y * 0.5 + 0.5);
	var litColor = baseColor * hemisphere;
	var sheen = 0.0;

	if (lights.flags.x > 0.5)
	{
		let keyDirection = normalize(lights.light0Position.xyz);
		let diffuse = max(0.0, dot(normal, keyDirection));
		litColor = litColor + baseColor * lights.light0Diffuse.rgb * diffuse;

		if (lights.surface.x > 0.0 && diffuse > 0.0)
		{
			let halfVector = normalize(keyDirection + vec3<f32>(0.0, 0.0, 1.0));
			sheen = sheen + lights.surface.x * pow(max(0.0, dot(normal, halfVector)), lights.surface.y);
		}
	}

	if (lights.flags.y > 0.5)
	{
		let diffuse = max(0.0, dot(normal, normalize(lights.light1Position.xyz)));
		litColor = litColor + baseColor * lights.light1Diffuse.rgb * diffuse;
	}

	if (lights.surface.z > 0.0)
	{
		sheen = sheen + lights.surface.z * pow(1.0 - abs(normal.z), 3.0);
	}

	return clamp(litColor + vec3<f32>(sheen), vec3<f32>(0.0), vec3<f32>(1.0));
}
"#
    };
}
