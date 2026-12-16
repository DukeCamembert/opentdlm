// `TestPointDrawn` of d3ddll (`0x10008190`): how many of the 5 points still have only sky behind.
struct Request {
    // xy = the pixel in the target (with the `viewport` origin already added).
    points: array<vec4<f32>, 5>,
    // x = the depth (reversed z) from which there is scene in front of the sky.
    limit: vec4<f32>,
}

@group(0) @binding(0) var<uniform> request: Request;
// With MSAA the type becomes `texture_depth_multisampled_2d` (`points_in_view.rs`).
@group(0) @binding(1) var depth: texture_depth_2d;
@group(0) @binding(2) var<storage, read_write> output: array<u32>;

@compute @workgroup_size(1)
fn main() {
    let size = vec2<i32>(textureDimensions(depth));
    var n = 0u;
    for (var i = 0; i < 5; i++) {
        let p = clamp(vec2<i32>(request.points[i].xy), vec2<i32>(0), size - vec2<i32>(1));
        if textureLoad(depth, p, 0) < request.limit.x {
            n++;
        }
    }
    output[0] = n;
}
