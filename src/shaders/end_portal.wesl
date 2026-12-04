import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    mesh_view_bindings::{view, globals},
};

fn hash(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2(123.34, 456.21));
    let r = q + dot(q, q + 45.32);
    return fract(r.x * r.y);
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    let t = globals.time;
    let eye = normalize(in.world_position.xyz - view.world_position);
    // Layers of stars at growing depths below the sheet, each shifting with the view.
    var color = vec3(0.01, 0.025, 0.03);
    for (var i = 0; i < 6; i++) {
        let k = f32(i);
        let depth = 0.5 + k * 0.8;
        let q = (in.world_position.xz + eye.xz * (depth / max(abs(eye.y), 0.25)) + vec2(k * 7.3, k * 3.1) + vec2(t * 0.03, 0.0)) * (2.5 + k * 0.9);
        let cell = floor(q);
        let h = hash(cell + k);
        let f = fract(q) - 0.5;
        let star = smoothstep(0.14, 0.0, length(f)) * step(0.78, h);
        let twinkle = 0.6 + 0.4 * sin(t * 2.0 + h * 40.0);
        let tint = mix(vec3(0.2, 0.9, 0.8), vec3(0.7, 0.4, 1.0), fract(h * 13.7));
        color += tint * star * twinkle * (1.6 - k * 0.2);
    }
    var out: FragmentOutput;
    out.color = vec4(color, 1.0);
    return out;
}
