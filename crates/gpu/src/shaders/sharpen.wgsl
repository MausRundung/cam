struct Params {
    size: vec2<u32>,
    _pad0: vec2<u32>,
    values: vec4<f32>,
};

@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var dst: texture_storage_2d<rgba16float, write>;
@group(0) @binding(2) var<uniform> params: Params;

fn load_px(p: vec2<i32>) -> vec3<i32> {
    let c = clamp(p, vec2<i32>(0, 0), vec2<i32>(params.size) - vec2<i32>(1, 1));
    return vec3<i32>(round(textureLoad(src, c, 0).rgb * params.values.y));
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.size.x || gid.y >= params.size.y) {
        return;
    }
    let p = vec2<i32>(i32(gid.x), i32(gid.y));
    let centre = load_px(p);
    let up = load_px(p + vec2<i32>(0, -1));
    let down = load_px(p + vec2<i32>(0, 1));
    let left = load_px(p + vec2<i32>(-1, 0));
    let right = load_px(p + vec2<i32>(1, 0));
    let blur = (centre * vec3<i32>(4) + up + down + left + right + vec3<i32>(4)) >> vec3<u32>(3u);
    let amount = vec3<i32>(i32(params.values.x));
    let value = centre + (((centre - blur) * amount) >> vec3<u32>(8u));
    textureStore(dst, p, vec4<f32>(vec3<f32>(clamp(value, vec3<i32>(0), vec3<i32>(255))), 255.0));
}
