struct Params { seconds: f32 }

// Typewriter: the words of a caption come on one after another from the
// cue's own first frame. Where each word sits is already baked into the
// title's reveal map - one number a word, nought the first and one the
// last - so the clock only has to say how far along it is. Off a title the
// map is the identity, nought everywhere, and every pixel is shown at once:
// the effect changes nothing it was not asked to.
fn effect(uv: vec2<f32>) -> vec4<f32> {
    let c = sample(uv);
    let p = clamp(frame.clip_time / max(params.seconds, 0.05), 0.0, 1.0);
    let shown = reveal_order(uv) <= p;
    return vec4<f32>(c.rgb, select(0.0, c.a, shown));
}
