struct Params { amount: f32, speed: f32 }

// Black noise, the way a special effect wears it: not a grain laid over the
// whole picture, but dark creeping in from the frame's edges - a torn,
// moving border that eats the rim and leaves the middle of the picture
// alone. Amount is how far in it reaches, Speed how fast it crawls.

/// Value noise: a hash at each corner of a cell, eased across it, so the
/// edge tears in shapes rather than in pixels.
fn cell_noise(p: vec2<f32>) -> f32 {
    let cell = floor(p);
    let f = fract(p);
    let eased = f * f * (3.0 - 2.0 * f);
    let a = hash(cell, 1.0);
    let b = hash(cell + vec2<f32>(1.0, 0.0), 1.0);
    let c = hash(cell + vec2<f32>(0.0, 1.0), 1.0);
    let d = hash(cell + vec2<f32>(1.0, 1.0), 1.0);
    return mix(mix(a, b, eased.x), mix(c, d, eased.x), eased.y);
}

fn effect(uv: vec2<f32>) -> vec4<f32> {
    let c = sample(uv);
    // How far this point is from the nearest edge of the frame.
    let rim = min(min(uv.x, 1.0 - uv.x), min(uv.y, 1.0 - uv.y));
    // The border crawls: two scales of noise drifting against each other.
    let t = frame.time * (0.08 + params.speed * 0.035);
    let n = cell_noise(uv * vec2<f32>(7.0, 7.0) + vec2<f32>(t * 0.6, t * -0.35)) * 0.62
        + cell_noise(uv * vec2<f32>(21.0, 21.0) + vec2<f32>(t * -1.1, t * 0.7)) * 0.38;
    // How deep the dark reaches here: the knob's share, roughened by the
    // noise, so the edge is ragged rather than a straight vignette.
    let reach = (0.008 + params.amount * 0.0022) * (0.35 + n * 1.3);
    let dark = 1.0 - smoothstep(reach * 0.35, reach, rim);
    return vec4<f32>(mix(c.rgb, c.rgb * 0.05, dark), c.a);
}
