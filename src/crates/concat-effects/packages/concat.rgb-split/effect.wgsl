struct Params { amount: f32 }

// RGB Split: the three channels printed a little out of register - red
// pulled one way and blue the other, green left where it was, the way a
// tape or a cheap lens leaves them.
fn effect(uv: vec2<f32>) -> vec4<f32> {
    let c = sample(uv);
    let d = params.amount * 0.0008;
    let r = sample(uv + vec2<f32>(d, 0.0)).r;
    let b = sample(uv - vec2<f32>(d, 0.0)).b;
    return vec4<f32>(r, c.g, b, c.a);
}
