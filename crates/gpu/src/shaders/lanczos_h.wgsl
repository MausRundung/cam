struct Params {
    dst: vec2<u32>,
    src: vec2<u32>,
    values: vec4<f32>,
};

struct Tap {
    base: i32,
    w: array<i32, 6>,
    pad: i32,
};

@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var dst_tex: texture_storage_2d<rgba16float, write>;
@group(0) @binding(2) var<uniform> params: Params;
@group(0) @binding(3) var<storage, read> taps: array<Tap>;

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.dst.x || gid.y >= params.dst.y) {
        return;
    }
    let x = i32(gid.x);
    let y = i32(gid.y);
    let tap = taps[gid.x];
    var sum = vec3<i32>(0);
    for (var i = 0; i < 6; i = i + 1) {
        let sx = clamp(tap.base + i - 2, 0, i32(params.src.x) - 1);
        let px = vec3<i32>(round(textureLoad(src_tex, vec2<i32>(sx, y), 0).rgb * params.values.x));
        sum += px * vec3<i32>(tap.w[i]);
    }
    let result = clamp((sum + vec3<i32>(8192)) >> vec3<u32>(14u), vec3<i32>(0), vec3<i32>(255));
    textureStore(dst_tex, vec2<i32>(x, y), vec4<f32>(vec3<f32>(result), 255.0));
}
