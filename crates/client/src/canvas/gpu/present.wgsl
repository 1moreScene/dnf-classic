// 窗口与指针换算共用 Canvas::viewport 的整数边界。
struct View { rect:vec4u, canvas:vec4u }
@group(0) @binding(0) var<storage,read> pixels:array<u32>;
@group(0) @binding(1) var<uniform> view:View;

@group(0) @binding(2) var<storage,read> letters:array<u32>;

// 全屏三角形同时覆盖画面和留边。
@vertex fn vertex(@builtin(vertex_index) i:u32)->@builtin(position) vec4f {
    let points=array<vec2f,3>(vec2f(-1,-1),vec2f(3,-1),vec2f(-1,3));
    return vec4f(points[i],0,1);
}

// 读取打包的画布像素，在原颜色空间内插值。
fn color(uv:vec2u)->vec3f {
    let pixel=pixels[uv.y*view.canvas.x+uv.x];
    return vec3f((vec3u(pixel)>>vec3u(16,8,0))&vec3u(255))/255.0;
}

// 移动端按物理像素中心双线性取样，在源图四边钳制，避免从另一侧串色。
fn filtered(q:vec2u)->vec3f {
    let last=view.canvas.xy-vec2u(1);
    let p=clamp((vec2f(q)+0.5)*vec2f(view.canvas.xy)/vec2f(view.rect.zw)-0.5,
                vec2f(0),vec2f(last));
    let a=vec2u(p);
    let b=min(a+vec2u(1),last);
    let f=fract(p);
    return mix(mix(color(a),color(vec2u(b.x,a.y)),f.x),
               mix(color(vec2u(a.x,b.y)),color(b),f.x),f.y);
}

// 桌面保持原整数采样。仅当交换链强制 sRGB 时抵消硬件编码。
@fragment fn fragment(@builtin(position) pos:vec4f)->@location(0) vec4f {
    let q=vec2u(pos.xy)-view.rect.xy;
    var rgb=vec3f(16.0/255.0);
    if all(q<view.rect.zw) {
        if view.canvas.w!=0u {
            rgb=filtered(q);
            // 首部为块索引，每个非空块随后占连续的 1024 个预乘 RGBA 像素。
            let row=letters[(q.y/32u)*((view.rect.z+31u)/32u)+q.x/32u];
            if row!=0u {
                let fg=unpack4x8unorm(letters[row*1024u+(q.y%32u)*32u+q.x%32u]);
                rgb=fg.rgb+rgb*(1.-fg.a);
            }
        } else {
            rgb=color(q*view.canvas.xy/view.rect.zw);
        }
    }
    if view.canvas.z!=0u {
        rgb=select(pow((rgb+vec3f(0.055))/1.055,vec3f(2.4)),rgb/12.92,rgb<=vec3f(0.04045));
    }
    return vec4f(rgb,1);
}
