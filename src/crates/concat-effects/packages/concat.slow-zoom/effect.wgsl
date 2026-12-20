struct Params { amount: f32 }

// Slow Zoom: the picture creeping closer, a little more each second of its
// own clip - so a still becomes a shot, and the same still played twice
// moves the same way. Timed from the clip's start, not the timeline's.
fn effect(uv: vec2<f32>) -> vec4<f32> {
    let grown = 1.0 + params.amount * 0.002 * max(frame.clip_time, 0.0);
    let p = (uv - vec2<f32>(0.5, 0.5)) / grown + vec2<f32>(0.5, 0.5);
    return sample(p);
}
