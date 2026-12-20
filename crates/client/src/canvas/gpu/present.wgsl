// 窗口与指针换算共用 Canvas::viewport 的整数边界。
struct View { rect:vec4u, canvas:vec4u }
@group(0) @binding(0) var<storage,read> pixels:array<u32>;
@group(0) @binding(1) var<uniform> view:View;

// 全屏三角形同时覆盖画面和留边。
@vertex fn vertex(@builtin(vertex_index) i:u32)->@builtin(position) vec4f {
    let points=array<vec2f,3>(vec2f(-1,-1),vec2f(3,-1),vec2f(-1,3));
    return vec4f(points[i],0,1);
}

// 最近邻缩放严格使用整数除法。仅当交换链强制 sRGB 时抵消硬件编码。
@fragment fn fragment(@builtin(position) pos:vec4f)->@location(0) vec4f {
    let q=vec2u(pos.xy)-view.rect.xy;
    var pixel=0x101010u;
    if all(q<view.rect.zw) {
        let uv=q*view.canvas.xy/view.rect.zw;
        pixel=pixels[uv.y*view.canvas.x+uv.x];
    }
    var rgb=vec3f((vec3u(pixel)>>vec3u(16,8,0))&vec3u(255))/255.0;
    if view.canvas.z!=0u {
        rgb=select(pow((rgb+vec3f(0.055))/1.055,vec3f(2.4)),rgb/12.92,rgb<=vec3f(0.04045));
    }
    return vec4f(rgb,1);
}
