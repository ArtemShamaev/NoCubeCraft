import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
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
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    let p = in.world_position.xz;
    let t = globals.time * 0.15;
    // Two layers of crust drifting past each other; the cracks between them glow.
    let a = noise(p * 0.5 + vec2(t, t * 0.6));
    let b = noise(p * 1.3 - vec2(t * 0.7, -t));
    let heat = smoothstep(0.35, 0.9, a * 0.6 + b * 0.4);
    let crust = vec3(0.35, 0.06, 0.01);
    let hot = vec3(1.0, 0.55, 0.08);
    pbr_input.material.base_color = vec4(mix(crust, hot, heat), 1.0);
    pbr_input.material.emissive = vec4(mix(vec3(0.8, 0.15, 0.01), vec3(2.2, 0.8, 0.1), heat), 0.0);
    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
