struct Camera {
    clip: mat4x4f,
    // wireframe, sRGB framebuffer, supersampling factor
    options: vec4f,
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
    return Vertex(camera.clip * vec4f(p, 1.), p, b);
}

@fragment fn shade(v: Vertex) -> @location(0) vec4f {
    // Screen derivatives give consistent flat normals even for bad winding.
    let n = normalize(cross(dpdy(v.position), dpdx(v.position)));
    let light = normalize(vec3f(-0.45, -0.6, 0.85));
    let fill = normalize(vec3f(0.6, 0.7, 0.5));
    let key = max(dot(n,light),0.);
    let bounce = max(dot(n,fill),0.);
    var color = vec3f(0.31,0.67,0.78) * (0.47 + key * 0.68 + bounce * 0.43)
                + vec3f(0.17) * pow(key,14.);
    let dist = v.bary / max(fwidth(v.bary),vec3f(1e-7));
    let edge = min(dist.x,min(dist.y,dist.z)) / camera.options.z;
    if camera.options.x > 0.5 {
        color = mix(vec3f(0.04,0.16,0.2), color, smoothstep(0.12,0.95,edge));
    }
    if camera.options.y > 0.5 { color = pow(color,vec3f(2.2)); }
    return vec4f(color,1.);
}
