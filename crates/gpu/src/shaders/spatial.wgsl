struct Params {
    size: vec2<u32>,
    _pad0: vec2<u32>,
    values: vec4<f32>,
};

@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var dst: texture_storage_2d<rgba16float, write>;
@group(0) @binding(2) var<uniform> params: Params;

fn load_px(p: vec2<i32>) -> vec3<f32> {
    let c = clamp(p, vec2<i32>(0, 0), vec2<i32>(params.size) - vec2<i32>(1, 1));
    return round(textureLoad(src, c, 0).rgb * 255.0);
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.size.x || gid.y >= params.size.y) {
        return;
    }
    let p = vec2<i32>(i32(gid.x), i32(gid.y));
    let centre = load_px(p);
    let sigma = 3.0 + 30.0 * params.values.x;
    let k = 1.0 / (2.0 * sigma * sigma);
    var sum = vec3<f32>(0.0);
    var total = 0.0;
    for (var dy = -1; dy <= 1; dy = dy + 1) {
        for (var dx = -1; dx <= 1; dx = dx + 1) {
            let sample = load_px(p + vec2<i32>(dx, dy));
            let d = sample - centre;
            let lut = clamp(round(256.0 / (1.0 + min(dot(d, d), 65535.0) * k)), 0.0, 256.0);
            var spatial = 1.0;
            if (dx == 0 && dy == 0) {
                spatial = 3.0;
            } else if (dx == 0 || dy == 0) {
                spatial = 2.0;
            }
            let w = spatial * lut;
            sum += sample * w;
            total += w;
        }
    }
    let result = clamp(round(sum / total), vec3<f32>(0.0), vec3<f32>(255.0));
    textureStore(dst, p, vec4<f32>(result, 255.0));
}
