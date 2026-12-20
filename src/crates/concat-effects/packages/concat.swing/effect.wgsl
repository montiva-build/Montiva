struct Params { amount: f32 }

// Swing: the picture rocking about its middle, to and fro, once every few
// seconds - a photograph hung on a nail in a draught.
fn effect(uv: vec2<f32>) -> vec4<f32> {
    let angle = sin(frame.time * 1.7) * params.amount * 0.0006;
    let p = uv - vec2<f32>(0.5, 0.5);
    let turned = vec2<f32>(
        p.x * cos(angle) - p.y * sin(angle),
        p.x * sin(angle) + p.y * cos(angle),
    );
    return sample(turned + vec2<f32>(0.5, 0.5));
}
