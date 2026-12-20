struct Params { amount: f32 }

// Camera Shake: the frame jolted, as a camera held by hand is - the whole
// picture moved by a different amount each frame, in both directions, from
// the hash every GPU agrees on, so the export shakes exactly as the
// monitor did.
fn effect(uv: vec2<f32>) -> vec4<f32> {
    let t = fract(frame.time * 13.7);
    let dx = (hash(vec2<f32>(3.0, 7.0), t) - 0.5) * params.amount * 0.004;
    let dy = (hash(vec2<f32>(11.0, 5.0), t) - 0.5) * params.amount * 0.004;
    return sample(uv + vec2<f32>(dx, dy));
}
