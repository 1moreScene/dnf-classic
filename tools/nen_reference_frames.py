"""抽取同版转职录像的无声参考帧，与本地离屏绘制并列。采样不用于推断发动时间。"""
import hashlib
import html
from pathlib import Path
import subprocess

from version_manifest import load_sources

ROOT = Path(__file__).resolve().parents[1] / 'artifacts/nen-master'
VIDEO = load_sources()['client'] / 'Video/ClassChange4.avi'
DIGEST = 'a7c0624ef64a126b583198470e2bb2cad123950ed03b12b221fea5d22522b71c'
SAMPLES = [
    ('念气罩', 210, '42-1-2260', '核对罩体弧线与脚下光环。'),
    ('雷龙出海', 240, '90-1-900', '核对龙头、身节和尾部的连接。片中龙身有转向，离屏样本为直行。'),
    ('千莲怒放 · 开花', 300, 'charged-1-5400', '花的明暗和形态随充能档位改变。'),
    ('千莲怒放 · 引爆', 330, 'charged-1-7300', '核对花瓣、上升光束及地面的扩散层。'),
    ('螺旋念气场', 420, '16-0-1280', '核对向左发动时的覆盖范围和螺旋层。'),
    ('蓄念炮', 450, '12-0-1880', '核对朝左蓄力发射时的球体与拖尾。'),
]


def render():
    """逐帧解码原 AVI，一次选取指定的零基帧号，不取音轨、不做插帧。"""
    from imageio_ffmpeg import get_ffmpeg_exe
    if hashlib.sha256(VIDEO.read_bytes()).hexdigest() != DIGEST:
        raise ValueError('原片版本不同，需先重新确认采样帧号')
    folder = ROOT / 'original'
    folder.mkdir(exist_ok=True)
    select = '+'.join(rf'eq(n\,{n})' for _, n, _, _ in SAMPLES)
    subprocess.run([get_ffmpeg_exe(), '-v', 'error', '-i', str(VIDEO), '-an', '-vf', 'select=' + select,
                    '-fps_mode', 'vfr', '-start_number', '0', '-y', str(folder / 'sample-%d.png')], check=True)
    page = ['''<!doctype html><html lang="zh-CN"><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>气功师 · 原片与离屏采样</title><style>
body{background:#111619;color:#f4f2ea;font:16px/1.65 "Microsoft YaHei",sans-serif;max-width:1200px;margin:auto;padding:3vw}
a{color:#f8cf83}p,figcaption{color:#b8c8cf}section{border-top:1px solid #475355;margin-top:25px}
div{display:grid;grid-template-columns:2fr 3fr;gap:25px;align-items:center}
figure{margin:0}img{display:block;width:100%;height:auto}figcaption{padding:5px 0;font-size:14px}
@media(max-width:720px){div{grid-template-columns:1fr}}</style>
<a href="index.html">返回左右朝向与生命周期采样</a><h1>气功师 · 原片与离屏采样</h1>
<p>左栏为本地 Citris-60 的 Video/ClassChange4.avi，右栏为项目在洛兰的离屏帧。原片有剪辑，地图、位置、技能等级和采样时钟不同。此处供核对各阶段形态，无法据此判断像素或时序完全相同。点击图像查看原尺寸。</p>''']
    for i, (name, frame, stem, note) in enumerate(SAMPLES):
        page.append(f'<section><h2>{html.escape(name)}</h2><p>{html.escape(note)}</p><div>')
        for path, label in [(f'original/sample-{i}.png', f'原片第 {frame} 帧（从 0 计）'),
                            (f'render/{stem}.png', f'离屏采样 {stem.split("-")[-1]} ms')]:
            if not (ROOT / path).is_file():
                raise FileNotFoundError(path)
            page.append(f'<figure><a href="{path}"><img src="{path}" alt="{name} · {label}"></a><figcaption>{label}</figcaption></figure>')
        page.append('</div></section>')
    page.append('</html>')
    (ROOT / 'comparison.html').write_text('\n'.join(page), encoding='utf8')


if __name__ == '__main__':
    render()
