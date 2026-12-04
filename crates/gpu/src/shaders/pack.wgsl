struct Params {
    size: vec2<u32>,
    _pad0: vec2<u32>,
    values: vec4<f32>,
};

@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var dst: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(2) var<uniform> params: Params;

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.size.x || gid.y >= params.size.y) {
        return;
    }
    let p = vec2<i32>(i32(gid.x), i32(gid.y));
    let value = clamp(round(textureLoad(src, p, 0).rgb * params.values.x), vec3<f32>(0.0), vec3<f32>(255.0));
    textureStore(dst, p, vec4<f32>(value / 255.0, 1.0));
}
