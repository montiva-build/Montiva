struct Params { amount: f32 }

// Black noise: the picture printed on stock that has gone bad. Every pixel
// is forced to black or to white - one choice per pixel per frame, from the
// hash every GPU agrees on - and Amount is how much of the picture that
// speckle covers. At 100 the picture is nothing but noise.
fn effect(uv: vec2<f32>) -> vec4<f32> {
    let c = sample(uv);
    let n = hash(floor(uv * frame.size), fract(frame.time * 11.7));
    let speck = step(0.5, n);
    return vec4<f32>(mix(c.rgb, vec3<f32>(speck), params.amount * 0.01), c.a);
}
