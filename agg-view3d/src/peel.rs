//! Dual depth peeling shared by the CAD and mesh renderers. See LICENSE-MatterCAD.
/// The front accumulator's blend: color += dstAlpha * src, alpha *= (1 - srcAlpha).
pub const FRONT_ACCUM_BLEND: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::DstAlpha,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::Zero,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    },
};

/// The back accumulator's blend: plain source-over, front to back.
pub const BACK_ACCUM_BLEND: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::SrcAlpha,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    },
};

/// Each iteration peels two layers (one from the front, one from the back).
pub const fn get_iteration_count(stored_layer_budget: i32) -> i32 {
    if stored_layer_budget <= 0 {
        return 0;
    }
    1 + (stored_layer_budget - 1) / 2
}

pub const DEFAULT_DEPTH_PEELING_LAYERS: i32 = 6;

/// WGSL source for use in a host shader via `concat!`.
#[macro_export]
macro_rules! peel_wgsl {
    () => {
        r#"
struct PeelOutput
{
	@location(0) frontColor : vec4<f32>,
	@location(1) backColor : vec4<f32>,
};

struct PeelRange
{
	front : f32,
	back : f32,
};

fn insidePeelRange(range: PeelRange, z: f32, bias: f32) -> bool {
    return z - bias > range.front && z + bias < range.back;
}

// Strict comparisons keep the two boundary layers out of the next iteration.
fn peelColors(range: PeelRange, currentDepth: f32, bias: f32, shadedColor: vec4f) -> PeelOutput {
	if (currentDepth + bias < range.front || currentDepth - bias > range.back)
	{
		discard;
	}

	if (insidePeelRange(range, currentDepth, bias))
	{
		discard;
	}

	var output : PeelOutput;
	output.frontColor = vec4<f32>(0.0);
	output.backColor = vec4<f32>(0.0);

	if (abs(currentDepth - range.front) <= bias)
	{
		// Premultiplied, because the front accumulation blend weights the source by the destination's
		// remaining transmittance and must not weight it by its own alpha a second time.
		output.frontColor = vec4<f32>(shadedColor.rgb * shadedColor.a, shadedColor.a);
	}
	else
	{
		output.backColor = shadedColor;
	}

	return output;
}
"#
    };
}

/// WGSL source for use in a host shader via `concat!`.
#[macro_export]
macro_rules! resolve_peel_wgsl {
    () => {
        r#"
fn resolvePeel(sceneColor: vec4f, frontAccum: vec4f, backAccum: vec4f) -> vec4f {
	// WGSL has no saturate(); clamp to 0..1 is the same thing.
	let remainingTransmittance = clamp(frontAccum.a * (1.0 - backAccum.a), 0.0, 1.0);
	let transparentAlpha = 1.0 - remainingTransmittance;
	let combinedAlpha = sceneColor.a + (1.0 - sceneColor.a) * transparentAlpha;
	let sceneWeight = sceneColor.a * remainingTransmittance;
	let premultipliedColor = frontAccum.rgb + frontAccum.a * backAccum.rgb + sceneWeight * sceneColor.rgb;
	if (combinedAlpha <= 1e-6)
	{
		return vec4<f32>(0.0);
	}

	return vec4<f32>(premultipliedColor / combinedAlpha, combinedAlpha);
}
"#
    };
}
