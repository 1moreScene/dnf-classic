// 每个工作线程独占一个目标像素，所有半透明层在寄存器中按原顺序逐层取整。
struct Command {
    bounds: vec4i,
    image: vec4u,
    origin: vec4i,
    transform: vec4u,
    style: vec4u,
    clip: vec4i,
}
@group(0) @binding(0) var<storage, read> atlas: array<u32>;
@group(0) @binding(1) var<storage, read> commands: array<Command>;
@group(0) @binding(2) var<storage, read> tiles: array<u32>;
@group(0) @binding(3) var<storage, read_write> output_pixels: array<u32>;

// 解包 IMG 源像素和纹理调制色。
fn unpack(c:u32)->vec4u {
    return (vec4u(c) >> vec4u(0,8,16,24)) & vec4u(255);
}

// 按直通透明度、源目标因子或加法混合，保留软件合成器的两次舍入。
fn blend(dst:vec3u, rgba:vec4u, mode:u32)->vec3u {
    let a=rgba.a;
    let rgb=rgba.rgb;
    if a==0u {return dst;}
    switch mode {
        case 0u,5u: {return (rgb*a+dst*(255u-a)+vec3u(127))/255u;}
        case 1u: {return min((rgb*dst+dst*a+vec3u(127))/255u,vec3u(255));}
        case 2u: {return min(dst+(rgb*a+vec3u(127))/255u,vec3u(255));}
        case 3u: {return min((rgb*(vec3u(255)-rgb)+dst*(255u-a)+vec3u(127))/255u,vec3u(255));}
        case 4u: {return (rgb*(vec3u(255)-dst)+vec3u(127))/255u;}
        default: {return rgb;}
    }
}

// 每对有符号整数描述一行逆矩阵。算术右移保留负数向下取整的语义。
fn rotated_uv(base:u32,d:vec2i)->vec2i {
    let upper=bitcast<vec4i>(vec4u(tiles[base],tiles[base+1u],tiles[base+2u],tiles[base+3u]));
    let rest=bitcast<vec4i>(vec4u(tiles[base+4u],tiles[base+5u],tiles[base+6u],tiles[base+7u]));
    let middle=rest>>vec4u(16);
    let lower=(rest<<vec4u(16))>>vec4u(16);
    let lo=(lower.xz*d.x+lower.yw*d.y)>>vec2u(16);
    let carry=(middle.xz*d.x+middle.yw*d.y+lo)>>vec2u(16);
    return (upper.xz*d.x+upper.yw*d.y+carry)>>vec2u(14);
}

// 从像素中心逆变换到源纹理。按 ANI 锚点展开时对两侧共用同一张图。
fn sample_sprite(c:Command,p:vec2i)->vec4u {
    var uv:vec2i;
    var weight=vec2u(0);
    if !sprites_only && c.image.x==2u {
        uv=vec2i(vec2u(p-c.origin.xy)%c.transform.xy)-c.origin.zw;
    } else if !sprites_only && c.image.x>=8u {
        uv=rotated_uv(c.transform.x,(p-c.origin.xy)*2+vec2i(1))-c.origin.zw;
    } else if c.image.x>=5u {
        let margin=i32(c.style.w>>16u);
        let index=c.transform.xy+vec2u(p-c.bounds.xy+vec2i(margin));
        let sample_pos=vec2u(tiles[index.x],tiles[index.y]);
        uv=vec2i(sample_pos>>vec2u(8));
        weight=sample_pos & vec2u(255);
    } else if sprites_only || (c.transform.z & 0x7fffffffu)==0u {
        // Batch::axes 已将缩放和展开改为查表。原尺寸镜像只需围绕像素中心作整数反向。
        let d=p-c.origin.xy;
        uv=select(d,-d-vec2i(1),bitcast<vec2f>(c.transform.xy)<vec2f(0.0))-c.origin.zw;
    } else {
        let tr=bitcast<vec4f>(c.transform);
        var d=vec2f(p-c.origin.xy)+vec2f(0.5);
        var scale=tr.xy;
        // 大坐标或翻面回退到浮点取样时也要先撤销屏幕轴缩放，再逆旋转。
        if (c.style.w & 1024u)!=0u {
            d=d/scale;
            scale=vec2f(1.0);
        }
        let xy=vec2f(d.x*tr.w+d.y*tr.z,-d.x*tr.z+d.y*tr.w)/scale;
        let offset=vec2f(c.origin.zw);
        var src=xy-offset;
        let flip=(c.style.w>>8u)&3u;
        if (flip & 1u)!=0u {
            let r=abs(offset.x);
            if r==0.0 {return vec4u(0);}
            src.x=(r-abs(xy.x))*(f32(c.image.z)/r);
        }
        if (flip & 2u)!=0u {
            let r=abs(offset.y);
            if r==0.0 {return vec4u(0);}
            src.y=(r-abs(xy.y))*(f32(c.image.w)/r);
        }
        uv=vec2i(floor(src));
    }
    if any(vec2u(uv)>=c.image.zw) {return vec4u(0);}
    let base=c.image.y+u32(uv.y)*c.image.z+u32(uv.x);
    var pixel=unpack(atlas[base]);
    if any(weight!=vec2u(0)) {
        // Sample::at 已把末列及末行的权重清零。读同一列或行，防止越过图集边界。
        let right=select(0u,1u,weight.x!=0u);
        let down=select(0u,c.image.z,weight.y!=0u);
        let top=pixel*(256u-weight.x)+unpack(atlas[base+right])*weight.x;
        let bottom=unpack(atlas[base+down])*(256u-weight.x)+unpack(atlas[base+down+right])*weight.x;
        pixel=(top*(256u-weight.y)+bottom*weight.y+vec4u(32768))>>vec4u(16);
    }
    if sprites_only {return (pixel*unpack(c.style.x)+vec4u(127))/255u;}
    if c.style.x==0xffffffffu && c.style.y==0u && (c.style.w & 255u)==0u {return pixel;}
    let color=(pixel*unpack(c.style.x)+vec4u(127))/255u;
    if color.a<=(c.style.w & 255u) {return vec4u(0);}
    return vec4u(select(color.rgb,unpack(c.style.y).rgb,c.style.y!=0u),color.a);
}

// 裁剪作用于描边的源中心。八个方向各自取整后相加。
fn outline(c:Command,p:vec2i,dst:vec3u)->vec3u {
    var rgb=dst;
    let radius_px=i32(c.style.w>>16u);
    for(var y=-1;y<=1;y++){
        for(var x=-1;x<=1;x++){
            let q=p+vec2i(x,y)*radius_px;
            if (x!=0 || y!=0) && all(q>=c.clip.xy) && all(q<c.clip.zw) {
                rgb=blend(rgb,sample_sprite(c,q),2u);
            }
        }
    }
    return rgb;
}

// 沿用软件路径的内外半径及八位定点衰减。
fn vignette(c:Command,p:vec2i,dst:vec3u)->vec3u {
    let d=vec2f(p-c.origin.xy)+vec2f(0.5);
    let r=vec2f(c.origin.zw);
    let dist=dot(d,d);
    if dist>=r.y*r.y {return vec3u(0);}
    if dist<=r.x*r.x {return dst;}
    let t=(r.y-sqrt(dist))*(1.0/(r.y-r.x));
    let light=u32(t*t*(3.0-2.0*t)*256.0+0.5);
    return (dst*light+vec3u(128))>>vec3u(8);
}

// 不含描边的批次无需在每个像素上保留八邻域取样的临时值。
override outlines: bool = true;
// Batch::sprites_only 在提交前确认全部指令均可省去旋转、描边、换色和特殊混色。
override sprites_only: bool = false;

// Z 维索引对应一个变化块，XY 维覆盖块内的像素。未变化区域保留在显存。
@compute @workgroup_size(8,8,1)
fn composite(@builtin(global_invocation_id) id:vec3u){
    let head=4u+id.z*5u;
    let pos=id.xy+vec2u(tiles[head+2u],tiles[head+3u]);
    if pos.x>=tiles[0] || pos.y>=tiles[1] {return;}
    let p=vec2i(pos);
    let address=pos.y*tiles[0]+pos.x;
    // 第二屏只存各块未变化的底层颜色。1 表示恢复，实际指令索引均从块头之后开始。
    let backdrop=address+tiles[0]*tiles[1];
    let saved=tiles[head+4u];
    var rgb=unpack(output_pixels[select(address,backdrop,saved==1u)]).bgr;
    for(var i=tiles[head];i<tiles[head+1u];i++){
        if i==saved {
            output_pixels[backdrop]=(rgb.r<<16u)|(rgb.g<<8u)|rgb.b;
        }
        let index=tiles[i];
        let bounds=commands[index].bounds;
        if any(p<bounds.xy) || any(p>=bounds.zw){continue;}
        let c=commands[index];
        // 普通 TIL 图块只随同一台镜头平移，裁剪边缘允许负坐标。
        if c.image.x==7u {
            let uv=pos+vec2u(tiles[2],tiles[3])-vec2u(c.origin.xy);
            if all(uv<c.image.zw) {
                let pixel=unpack(atlas[c.image.y+uv.y*c.image.z+uv.x]);
                rgb=blend(rgb,pixel,0u);
            }
        } else if sprites_only {
            let src=sample_sprite(c,p);
            // 加法保留全部目标色。目标色为整数，乘 255 后可与源颜色共用一次除法。
            let keep=select(255u-src.a,255u,c.style.z==2u);
            rgb=min((src.rgb*src.a+rgb*keep+vec3u(127))/255u,vec3u(255));
        } else if c.image.x==0u {
            rgb=blend(rgb,unpack(c.style.x),0u);
        } else if c.image.x==1u {
            rgb=vignette(c,p,rgb);
        } else if outlines && (c.image.x==4u || c.image.x==6u || c.image.x==9u) {
            // 整数坐标与分轴查表的描边都需要八邻域取样。
            rgb=outline(c,p,rgb);
        } else {
            rgb=blend(rgb,sample_sprite(c,p),c.style.z);
        }
    }
    // 最终画布不透明，BGRA8 颜色附件可按行直接复制，底图仍只保留 RGB。
    output_pixels[address]=0xff000000u|(rgb.r<<16u)|(rgb.g<<8u)|rgb.b;
}
