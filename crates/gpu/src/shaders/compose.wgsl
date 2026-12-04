struct ComposeParams {
    out: vec2<u32>,
    base: vec2<u32>,
    _pad: vec4<u32>,
    // contained base rectangle: x, y, width, height in output pixels
    view: vec4<f32>,
    // camera inset rectangle: x, y, width, height in output pixels
    rect: vec4<f32>,
    // corner radius, border width, unused, unused
    misc: vec4<f32>,
    // mirror horizontally, mirror vertically, unused, unused
    flip: vec4<f32>,
};

@group(0) @binding(0) var base_tex: texture_2d<f32>;
@group(0) @binding(1) var cam_tex: texture_2d<f32>;
@group(0) @binding(2) var dst: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(3) var<uniform> params: ComposeParams;

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.out.x || gid.y >= params.out.y) {
        return;
    }
    let pos = vec2<f32>(f32(gid.x) + 0.5, f32(gid.y) + 0.5);
    var color = vec3<f32>(0.055, 0.055, 0.063);

    if (pos.x >= params.view.x && pos.y >= params.view.y &&
        pos.x < params.view.x + params.view.z && pos.y < params.view.y + params.view.w) {
        let uv = (pos - params.view.xy) / params.view.zw;
        let base_dim = vec2<f32>(params.base);
        let ip = vec2<i32>(clamp(uv * base_dim, vec2<f32>(0.0), base_dim - 1.0));
        color = textureLoad(base_tex, ip, 0).rgb;
    }

    let rel = pos - params.rect.xy;
    if (rel.x >= 0.0 && rel.y >= 0.0 && rel.x < params.rect.z && rel.y < params.rect.w) {
        let half = params.rect.zw * 0.5;
        let q = abs(rel - half) - (half - vec2<f32>(params.misc.x));
        let distance = length(max(q, vec2<f32>(0.0))) - params.misc.x;
        if (distance <= 0.0) {
            var uv = rel / params.rect.zw;
            if (params.flip.x > 0.5) {
                uv.x = 1.0 - uv.x;
            }
            if (params.flip.y > 0.5) {
                uv.y = 1.0 - uv.y;
            }
            let out_dim = vec2<f32>(params.out);
            let ip = vec2<i32>(clamp(uv * out_dim, vec2<f32>(0.0), out_dim - 1.0));
            color = textureLoad(cam_tex, ip, 0).rgb / 255.0;
        } else if (distance <= params.misc.y) {
            color = vec3<f32>(0.212, 0.212, 0.239);
        }
    }

    textureStore(dst, vec2<i32>(i32(gid.x), i32(gid.y)), vec4<f32>(color, 1.0));
}