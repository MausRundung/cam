struct Params {
    size: vec2<u32>,
    _pad0: vec2<u32>,
    values: vec4<f32>,
};

@group(0) @binding(0) var current: texture_2d<f32>;
@group(0) @binding(1) var history: texture_2d<f32>;
@group(0) @binding(2) var dst: texture_storage_2d<rgba16float, write>;
@group(0) @binding(3) var<uniform> params: Params;

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.size.x || gid.y >= params.size.y) {
        return;
    }
    let p = vec2<i32>(i32(gid.x), i32(gid.y));
    let c = vec3<i32>(round(textureLoad(current, p, 0).rgb * params.values.y));
    let h = vec3<i32>(round(textureLoad(history, p, 0).rgb));
    let diff = abs(c - h);
    let excess = max(diff - vec3<i32>(6), vec3<i32>(0));
    let motion = min((excess * vec3<i32>(256)) / vec3<i32>(30), vec3<i32>(256));
    let strength = i32(params.values.x);
    let w = (vec3<i32>(strength) * (vec3<i32>(256) - motion)) >> vec3<u32>(8u);
    let result = (h * w + c * (vec3<i32>(256) - w) + vec3<i32>(128)) >> vec3<u32>(8u);
    textureStore(dst, p, vec4<f32>(vec3<f32>(result), 255.0));
}
