import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    mesh_view_bindings::globals,
};

fn hash(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2(123.34, 456.21));
    let r = q + dot(q, q + 45.32);
    return fract(r.x * r.y);
}

fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash(i), hash(i + vec2(1.0, 0.0)), u.x), mix(hash(i + vec2(0.0, 1.0)), hash(i + vec2(1.0, 1.0)), u.x), u.y);
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    let p = in.world_position.xyz;
    let t = globals.time;
    // Streaks drifting upwards and swirling, over a deep violet.
    let uv = vec2(p.x + p.z, p.y);
    let swirl = noise(uv * 2.0 + vec2(sin(t * 0.7) * 0.6, -t * 0.8)) * 0.6 + noise(uv * 5.0 + vec2(t * 0.4, -t * 1.6)) * 0.4;
    let bright = smoothstep(0.45, 0.95, swirl);
    let color = mix(vec3(0.25, 0.04, 0.55), vec3(0.95, 0.6, 1.0), bright);
    var out: FragmentOutput;
    out.color = vec4(color * 2.0, 0.55 + 0.35 * bright);
    return out;
}
