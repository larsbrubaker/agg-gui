// The mesh viewer uses the CAD light rig and peel functions in lighting.rs and peel.rs.
struct Camera {
    clip: mat4x4f,
    view: mat4x4f,
    // Wireframe, sRGB framebuffer, supersampling factor, lighting.
    options: vec4f,
    color: vec4f,
    lights: Lights,
    background: vec4f,
}
@group(0) @binding(0) var<uniform> camera: Camera;
struct Vertex {
    @builtin(position) clip: vec4f,
    @location(0) position: vec3f,
    @location(1) bary: vec3f,
}
@vertex fn vertex(@location(0) p: vec3f, @builtin(vertex_index) i: u32) -> Vertex {
    var b = vec3f(0.);
    b[i % 3u] = 1.;
    return Vertex(camera.clip * vec4f(p, 1.), (camera.view * vec4f(p, 1.)).xyz, b);
}

fn surface(v: Vertex) -> vec4f {
    // Evaluate derivatives before any peel discard. Winding can be inconsistent.
    let n = normalize(cross(dpdy(v.position), dpdx(v.position)));
    var color = camera.color.rgb;
    if camera.options.w > 0.5 {
        color = lightSurface(camera.lights, color, n);
    }
    let dist = v.bary / max(fwidth(v.bary),vec3f(1e-7));
    let edge = min(dist.x,min(dist.y,dist.z)) / camera.options.z;
    if camera.options.x > 0.5 {
        color = mix(vec3f(0.04,0.16,0.2), color, smoothstep(0.12,0.95,edge));
    }
    return vec4f(color,camera.color.a);
}

fn encode(color: vec4f) -> vec4f {
    if camera.options.y < 0.5 { return color; }
    let rgb = max(color.rgb, vec3f(0.));
    let high = pow((rgb + vec3f(0.055)) / 1.055, vec3f(2.4));
    return vec4f(select(high, rgb / 12.92, rgb <= vec3f(0.04045)), color.a);
}

@fragment fn shade(v: Vertex) -> @location(0) vec4f {
    return encode(surface(v));
}

// A single translucent mesh has no opaque occluders. The two inputs are
// near/far depths during peeling, front/back accumulators during resolve.
@group(0) @binding(1) var first: texture_2d<f32>;
@group(0) @binding(2) var second: texture_2d<f32>;
@group(0) @binding(3) var nearest: sampler;
const bias = 1e-5;
fn rangeAt(p: vec4f) -> PeelRange {
    let uv = p.xy / vec2f(textureDimensions(first));
    return PeelRange(textureSampleLevel(first,nearest,uv,0.).r, textureSampleLevel(second,nearest,uv,0.).r);
}

@fragment fn narrow(v: Vertex) {
    if !insidePeelRange(rangeAt(v.clip),v.clip.z,bias) { discard; }
}

@fragment fn peel(v: Vertex) -> PeelOutput {
    let color = surface(v);
    return peelColors(rangeAt(v.clip),v.clip.z,bias,color);
}

@vertex fn fullscreen(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4f(corner * 2. - 1., 0., 1.);
}

@fragment fn resolve(@builtin(position) p: vec4f) -> @location(0) vec4f {
    let uv = p.xy / vec2f(textureDimensions(first));
    let front = textureSampleLevel(first,nearest,uv,0.);
    let back = textureSampleLevel(second,nearest,uv,0.);
    return encode(resolvePeel(vec4f(camera.background.rgb,1.),front,back));
}
