// The additive UI (`SetAlpha(2, a)` of `d3ddll.dll`, `0x10007940`): glyph colour × texture, with
// alpha `a`, added to the screen by the `BlendState` of `SumInUi` (SRCALPHA / ONE).
// The bytes enter raw (`Rgba8Unorm` target of the gamma blend, `raw_color`).

struct UiVertexOutput {
    @location(0) uv: vec2<f32>,
    @location(1) border_widths: vec4<f32>,
    @location(2) border_radius_x: vec4<f32>,
    @location(3) border_radius_y: vec4<f32>,
    @location(4) @interpolate(flat) size: vec2<f32>,
    @builtin(position) position: vec4<f32>,
};

struct Sum {
    // The raw colour (byte/255) and the alpha `a/255`.
    color: vec4<f32>,
    // The texture rectangle, in UV: (u0, v0, u1, v1).
    rect: vec4<f32>,
};

@group(1) @binding(0)
var<uniform> material: Sum;
@group(1) @binding(1)
var texture: texture_2d<f32>;
@group(1) @binding(2)
var sample: sampler;

@fragment
fn fragment(in: UiVertexOutput) -> @location(0) vec4<f32> {
    let uv = mix(material.rect.xy, material.rect.zw, in.uv);
    let t = textureSample(texture, sample, uv);
    // A transparent texel (colour key) adds nothing: alpha 0.
    return vec4<f32>(t.rgb * material.color.rgb, t.a * material.color.a);
}
