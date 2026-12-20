// Crossfade: the plainest cut there is - one picture dissolving into the
// next, halfway through being half of each, mixed in light as a dissolve
// between two exposures is.
fn blend(a: vec4<f32>, b: vec4<f32>, w: f32) -> vec4<f32> {
    let alpha = mix(a.a, b.a, w);
    let rgb = mix(a.rgb * a.a, b.rgb * b.a, w);
    return vec4<f32>(rgb / max(alpha, 1e-6), alpha);
}

fn transition(uv: vec2<f32>, progress: f32) -> vec4<f32> {
    return blend(from_at(uv), to_at(uv), clamp(progress, 0.0, 1.0));
}
