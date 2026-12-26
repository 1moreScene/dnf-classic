"""批量检查房间 1067×480 开关门图，输出四边明细、按 MAP 汇总和本地对照页。

python -B tools/wide_audit/frame_edges.py artifacts/gate-verified artifacts/edge-review
只读取审核目录内的分片及 PNG。相同开关门 PNG 只分析一次，未保存全量图时直接报错。
边缘低纹理和陡变仅用于筛查，原画的天空、墙脚、黑暗和地板线也可能满足条件。
"""
import argparse
import csv
import json
import os
from collections import Counter, defaultdict
from concurrent.futures import ProcessPoolExecutor
from io import BytesIO
from pathlib import Path

import numpy as np
from PIL import Image

WIDTH, HEIGHT = 1067, 480
SIDES = ('下', '上', '左', '右')
# 外侧 160 像素覆盖 88..128 高的下沿。每条线沿切向每 4 像素取样，法向不跳行。
DEPTH = 160
STEP = 4


def inputs(root):
    """以实际渲染组合及其全部机位为单位，不把备用 terrain、反射或底色验证图当作画面。"""
    groups, declared = {}, set()
    for shard in sorted(root.glob('[0-9]*.jsonl')):
        for raw in shard.read_bytes().splitlines():
            row = json.loads(raw)
            key = row['key']
            declared.add(key)
            if 'render' not in row:
                # 同一地图的相同组合只绘制一次，分片仍保留所有房间的索引。
                continue
            if key in groups:
                raise ValueError(f'重复组合 {key}')
            groups[key] = row
    if not groups:
        raise ValueError('目录没有分片日志')
    if declared != groups.keys():
        raise ValueError(f'缺失渲染的组合 {sorted(declared - groups.keys())}')
    rooms = root / 'rooms.csv'
    if rooms.is_file():
        with rooms.open(encoding='utf-8-sig', newline='') as stream:
            if {r['组合'] for r in csv.DictReader(stream)} != groups.keys():
                raise ValueError('rooms.csv 与渲染分片的组合不一致')
    for row in sorted(groups.values(), key=lambda r: (r['map'], r['key'])):
        meta = row['render']
        shots = [v for v in meta['views'] if v['width'] == WIDTH]
        if not shots:
            raise ValueError(f'{row["key"]} 缺少 1067 机位')
        for v in shots:
            # 以实际镜头和原图边界计算扩展高度，不能把 HUD 卷动的总像素都记作新增地面。
            x, _ = v['origin']
            cx, cy = v['camera']
            scroll = v.get('scroll', 0)
            yield root / 'img', dict(
                地图=row['map'], 副本=row['d'], 路径=row['path'], 组合=row['key'], 机位=v['file'],
                相机X=cx, 相机Y=cy, 下卷=scroll, 下延=max(0, cy + scroll - meta['depth']),
                左延=max(0, x), 右延=max(0, WIDTH - x - meta['span']))


def length(bits):
    """从图像边缘向内连续满足判定的行数，含完全占满取样带的情况。"""
    return int(bits.argmin()) if not bits.all() else len(bits)


def profile(strip, extension, side):
    """法向逐行测黑色覆盖、亮度与纹理；窄缝用两侧的像素差验证，另记地表突变。"""
    # 先取绝对通道差再判断，避免亮度相近的红蓝交界被消掉。
    # 672 宽房间左右各补约 198 像素，继续量到原墙接边。
    depth = max(DEPTH, min(extension, len(strip)-1))
    a = strip[:depth + 1, ::STEP].astype(np.int16)
    lo = a.max(axis=2)
    near_black = (lo <= 16).mean(axis=1)
    black = length((lo[:depth] <= 4).mean(axis=1) >= .90)
    dark = length(near_black[:depth] >= .85)
    flat = length((np.ptp(a[:depth], axis=1) <= 3).all(axis=1))
    solid = length((np.abs(a[:flat, 0] - a[0, 0]) <= 3).all(axis=1))
    along = np.abs(np.diff(a[:depth], axis=1)).max(axis=2)
    cross = np.abs(np.diff(a, axis=0)).max(axis=2)
    # 纹理判定用比例而非整条范围，允许局部门柱、前景遮住底图。
    fine = ((along <= 4).mean(axis=1) >= .88) & ((cross <= 4).mean(axis=1) >= .88)
    smooth = length(fine)
    tones = a[:smooth].mean(axis=1)
    gradient = smooth if smooth and np.ptp(tones, axis=0).max() >= 8 else 0
    # 只有左右都出现显著变化才标为细缝；一般墙脚的一条分界线单列记录。
    jump = (cross > 24).mean(axis=1)
    seam_at = int(jump.argmax()) + 1
    seam_percent = int(round(jump[seam_at-1] * 100))
    border = int(round(jump[extension-1] * 100)) if 0 < extension <= depth else ''
    gap, gap_at = 0, 0
    candidates = np.flatnonzero((near_black[:depth] > .35) & (np.r_[0., jump[:-1]] > .30))
    for i in candidates:
        for j in range(i+1, min(i+5, depth+1)):
            if jump[j-1] <= .30:
                continue
            # 法向 1..4 像素的暗线；取整条线公用的两侧亮部，排除黑底物件。
            line = (lo[i:j].max(axis=0) <= 16) & (lo[i-1] > 40) & (lo[j] > 40)
            run = np.diff(np.flatnonzero(np.r_[True, ~line, True])).max()-1
            rate = int(round(100 * run / len(line)))
            if rate > gap:
                gap, gap_at = rate, int(i)
    labels = []
    if gap >= 35:
        labels.append('细暗缝')
    if black >= 12 or dark >= 32:
        labels.append('黑带')
    if solid >= 24:
        labels.append('单色块')
    elif flat >= 24:
        labels.append('单色行')
    if gradient >= 48:
        labels.append('渐变')
    elif smooth >= 48 and flat < 24:
        labels.append('低纹理')
    if border != '' and border >= 45:
        labels.append('接边突变')
    if seam_percent >= 80 and '接边突变' not in labels:
        labels.append('长直线')
    # 底部新增区实际深度可能只有几像素；以有内容的部分为分母，保留纹理占比。
    texture = round(100 * float((along[:extension] > 4).mean()), 2) if extension else ''
    return dict(边=side, 延伸=extension, 纯黑深度=black, 近黑深度=dark, 单色块深度=solid, 单色行深度=flat,
                低纹理深度=smooth, 渐变深度=gradient, 延伸纹理百分比=texture,
                暗缝位置=gap_at, 暗缝百分比=gap, 最大突变位置=seam_at, 最大突变百分比=seam_percent,
                接边突变百分比=border, 线索='、'.join(labels))


def measure(item):
    """核验两种状态的文件，按图像真实方向生成由外向内排列的四边切片。"""
    folder, shot = item
    stem = shot['机位']
    opened = (folder / (stem + '.png')).read_bytes()
    closed = (folder / (stem + '_c.png')).read_bytes()
    pairs = [('开关相同', opened)] if opened == closed else [('开', opened), ('关', closed)]
    result = []
    for state, raw in pairs:
        with Image.open(BytesIO(raw)) as img:
            if img.size != (WIDTH, HEIGHT) or img.mode != 'RGB':
                raise ValueError(f'尺寸或通道不符 {stem}')
            rgb = np.asarray(img)
        # 保留原始 PNG，无需生成裁片；本地 HTML 按同一坐标显示四边。
        columns = rgb.swapaxes(0, 1)
        edges = [profile(view, shot.get(side + '延', 0), side)
                 for side, view in zip(SIDES, (rgb[::-1], rgb, columns, columns[::-1]))]
        result.append((dict(shot, 状态=state), edges))
    return result


def scan(root, folder, jobs):
    """保存逐状态逐边的完整中间表，供重复调整筛查条件时无需解码全部 PNG。"""
    rows = list(inputs(root))
    print(f'扫描 {len(rows)} 个机位的开关图', flush=True)
    with (folder / 'edges.csv').open('w', encoding='utf-8-sig', newline='') as stream:
        with ProcessPoolExecutor(max_workers=jobs) as pool:
            writer = None
            for i, result in enumerate(pool.map(measure, rows, chunksize=8)):
                for shot, edges in result:
                    if writer is None:
                        writer = csv.DictWriter(stream, fieldnames=[*shot, *edges[0]])
                        writer.writeheader()
                    writer.writerows({**shot, **edge} for edge in edges)
                if (i+1) % 1000 == 0:
                    print(i+1, flush=True)


def score(r):
    """先检查底部的大面积单色或黑带，再看真实接边和纹理；原图中的长直线仅供参考。"""
    if r['暗缝百分比'] >= 35 or r['纯黑深度'] >= 80 or r['单色块深度'] >= 48:
        return 4
    if r['接边突变百分比'] >= 45:
        return 3
    if r['延伸'] and (r['低纹理深度'] >= 48 or r['单色块深度'] >= 24 or r['近黑深度'] >= 32):
        return 2
    if r['线索'] and r['线索'] != '长直线':
        return 1
    return 0


def priority(r):
    """在同一筛查级别内按连续区域及接边跳变排序，保留相关机位。"""
    return (score(r), r['纯黑深度'], r['单色块深度'], r['低纹理深度'],
            r['接边突变百分比'], r['延伸'], r['最大突变百分比'])


def image_file(r):
    """同像素状态选开门图，关门有独立变化时使用相应后缀。"""
    return r['机位'] + ('_c.png' if r['状态'] == '关' else '.png')


def summarize(root, folder):
    """按 MAP 聚合，按组合、状态及方向保留全部机位和无下卷参考图。"""
    maps, frames = defaultdict(list), defaultdict(list)
    with (folder / 'edges.csv').open(encoding='utf-8-sig', newline='') as src:
        for row in csv.DictReader(src):
            for k in row.keys() - {'组合', '路径', '机位', '状态', '线索', '边'}:
                row[k] = float(row[k] or 0) if k == '延伸纹理百分比' else int(row[k] or 0)
            maps[row['地图']].append(row)
            frames[row['机位'], row['状态']].append(row)
    expected = {shot['机位'] for _, shot in inputs(root)}
    if {k[0] for k in frames} != expected or any(
            [r['边'] for r in rows] != list(SIDES) for rows in frames.values()):
        raise ValueError('四边明细或机位不全')
    directory = Path(os.path.relpath(root / 'img', folder)).as_posix() + '/'
    gallery, details = [], []
    for number, rows in maps.items():
        peak = max(rows, key=priority)
        bottom = [r for r in rows if r['边'] == '下']
        info = dict(地图=number, 副本=','.join(map(str, sorted({r['副本'] for r in rows}))),
                    路径=peak['路径'], 组合数=len({r['组合'] for r in rows}),
                    机位数=len({r['机位'] for r in rows}), 判读优先级=score(peak),
                    重点方向=peak['边'], 重点截图=directory + image_file(peak),
                    下沿最大延伸=max(r['延伸'] for r in bottom),
                    下沿延伸88至128机位数=len({r['机位'] for r in bottom if 88 <= r['延伸'] <= 128}))
        for side in SIDES:
            group = [r for r in rows if r['边'] == side]
            info[side+'线索'] = '、'.join(sorted({v for r in group for v in r['线索'].split('、') if v}))
            for key in ('纯黑深度', '近黑深度', '单色块深度', '低纹理深度', '渐变深度', '暗缝百分比', '接边突变百分比'):
                info[side+key] = max(r[key] for r in group)
        details.append(info)
        references = defaultdict(list)
        for r in bottom:
            if not r['下卷']:
                references[r['组合']].append(r)
        for r in bottom:
            sides = frames[r['机位'], r['状态']]
            best = max(sides, key=priority)
            choices = [v for v in references[r['组合']] if v['机位'] != r['机位']]
            ref = min(choices or references[r['组合']], key=lambda v: (
                v['状态'] != r['状态'] and '开关相同' not in (v['状态'], r['状态']),
                abs(v['相机X'] - r['相机X']), abs(v['相机Y'] - r['相机Y'])), default=None)
            gallery.append(dict(
                map=number, d=r['副本'], path=r['路径'], file=image_file(r),
                ref=image_file(ref) if ref else '', state=r['状态'], x=r['相机X'], y=r['相机Y'],
                ext=r['下延'], scroll=r['下卷'], rank=score(best), edge=best['边'],
                flags=' · '.join(s['边']+' '+s['线索'] for s in sides if s['线索']),
                metrics=[[s[k] for k in ('边','延伸','纯黑深度','近黑深度','单色块深度','低纹理深度',
                                           '渐变深度','暗缝百分比','接边突变百分比','线索')] for s in sides]))
    details.sort(key=lambda r: (-r['判读优先级'], r['地图']))
    with (folder / 'maps.csv').open('w', encoding='utf-8-sig', newline='') as out:
        writer = csv.DictWriter(out, fieldnames=details[0].keys())
        writer.writeheader()
        writer.writerows(details)
    counts = dict(地图数=len(maps), 组合数=sum(r['组合数'] for r in details), 机位数=len(expected),
                  开关图总数=len(expected)*2, 合并相同图后=len(frames),
                  实际下延地图数=sum(r['下沿最大延伸'] > 0 for r in details),
                  下延88至128地图数=sum(r['下沿延伸88至128机位数'] > 0 for r in details),
                  优先级分布=dict(Counter(r['判读优先级'] for r in details)))
    for side in SIDES:
        lines = [r for group in frames.values() for r in group if r['边'] == side]
        counts[side] = {name: len({r['地图'] for r in lines if name in r['线索'].split('、')})
                        for name in ('黑带','单色块','单色行','渐变','低纹理','接边突变','细暗缝','长直线')}
        counts[side]['低纹理延伸至少48px'] = len({r['地图'] for r in lines if r['延伸'] >= 48 and r['低纹理深度'] >= 48})
    (folder/'stats.json').write_text(json.dumps(counts, ensure_ascii=False, indent=2), encoding='utf-8')
    gallery.sort(key=lambda item: (-item['rank'], item['map'], -item['ext'], item['file']))
    content = json.dumps([directory, gallery], ensure_ascii=False, separators=(',', ':')).replace('<', r'\u003c')
    (folder/'index.html').write_text(PAGE.replace('__PAYLOAD__',content), encoding='utf-8')
    print(json.dumps(counts, ensure_ascii=False))


PAGE = """<!doctype html><html lang="zh-CN"><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>房间四边检查</title>
<style>
body{margin:2vw auto;width:min(96vw,1500px);background:#14171b;color:#e2e8ee;font:15px/1.6 system-ui}
h1{font-size:23px}h1,main,h3,p{margin:8px 0}small,p{color:#acc1d1}a{color:#80d8ff}
input,button,select{font:inherit;color:inherit;background:#252d37;border:1px solid #556372;border-radius:5px;padding:4px 9px}
button{cursor:pointer}button:hover{border-color:#8bddff}nav{display:flex;gap:8px;flex-wrap:wrap;align-items:center}
#switch{width:min(650px,100%)}.pair{display:grid;grid-template-columns:1fr 1fr;gap:14px}
figure{margin:0;min-width:0}figure a{display:block;overflow:hidden;position:relative}
img{width:100%;display:block}figcaption{word-break:break-all;color:#b3c6d4;margin:6px 0}
table{width:100%;border-collapse:collapse}td,th{padding:5px;text-align:left;border-bottom:1px solid #384048}
#bands a{aspect-ratio:1067/160}#bands img{position:absolute;bottom:0}
#bands[data-side="上"] img{top:0}#bands[data-side="左"] img{left:0}#bands[data-side="右"] img{right:0}
#bands:is([data-side="左"],[data-side="右"]) a{aspect-ratio:160/480;max-width:210px;margin:auto}
#bands:is([data-side="左"],[data-side="右"]) img{width:auto;height:100%}
@media(max-width:980px){.pair{grid-template-columns:1fr}body{font-size:13px}table{font-size:11px}}
</style>
<h1>副本四边检查 <small>1067 × 480</small></h1>
<nav><input id="query" placeholder="地图编号或路径" size="16">
<select id="filter"><option value="">全部机位</option><option>下延 88–128</option><option>下延低纹理</option>
<option>单色块</option><option>黑带</option><option>渐变</option><option>细暗缝</option><option>接边突变</option>
<option>长直线</option><option>无显著线索</option></select>
<label><input id="first" type="checkbox" checked>每张地图首个结果</label>
<a href="maps.csv">地图汇总</a><a href="edges.csv">逐边明细</a><a href="stats.json">统计</a></nav>
<nav style="margin-top:8px"><button id="prev">←</button><button id="next">→</button>
<select id="switch"></select><span id="count"></span></nav>
<main id="main"><h3 id="caption"></h3>
<section class="pair"><figure><figcaption id="chosen"></figcaption><a target="_blank"><img></a></figure>
<figure><figcaption id="reference"></figcaption><a target="_blank"><img></a></figure></section>
<section id="bands"><select id="side"><option>下</option><option>上</option><option>左</option><option>右</option></select>
<small>外沿 160 像素对照 · 点击图片查看原图</small><div class="pair"><figure><a target="_blank"><img></a></figure>
<figure><a target="_blank"><img></a></figure></div></section>
<table><thead><tr><th>方向<th>延伸<th>黑带<th>近黑<th>单色块<th>低纹理<th>渐变<th>细缝 %<th>接边突变 %<th>线索</tr></thead><tbody id="metrics"></tbody></table></main>
<p>每边从外向内量深度，单位为像素。优先查看宽单色带、细暗缝及新增接边。沿边每 4 像素取样，向内逐像素检查。低纹理要求相邻采样点的 RGB 各通道差不超过 4 的比例达到 88%。长直线、黑带及渐变可能属于原画。未下卷参考取同组合最近机位，镜头位置可有差异。</p>
<script>
const [base,all]=__PAYLOAD__;
const el=id=>document.getElementById(id), menu=el('switch');
let pool=[];
function update(){
  const query=el('query').value.trim().toLowerCase(), mode=el('filter').value, seen=new Set();
  pool=all.filter(v=>{
    if(query && (/^[0-9]+$/.test(query)?String(v.map)!==query:!v.path.toLowerCase().includes(query)))return false;
    if(mode==='下延 88–128'?v.ext<88||v.ext>128:mode==='下延低纹理'?v.ext<48||v.metrics[0][5]<48:
      mode==='无显著线索'?!!v.flags:!v.flags.includes(mode))return false;
    if(el('first').checked&&seen.has(v.map))return false;
    seen.add(v.map);return true;
  });
  menu.replaceChildren(...pool.map((v,i)=>new Option(v.map+'　'+v.file+'　'+v.flags,i)));
  el('main').hidden=!pool.length;
  show(0);
}
function show(i){
  if(!pool.length){el('count').textContent='无结果';return}
  i=(i+pool.length)%pool.length;menu.selectedIndex=i;
  const v=pool[i];
  el('count').textContent=(i+1)+' / '+pool.length;
  el('caption').textContent='MAP '+v.map+'　副本 '+v.d+'　'+v.path+'　镜头 ('+v.x+', '+v.y+')　下卷 '+v.scroll+'　新增地面 '+v.ext+' px';
  el('chosen').textContent=v.state+'　'+v.file;
  el('reference').textContent=v.ref?'同组合未下卷　'+v.ref:'缺少参考机位';
  document.querySelectorAll('figure a').forEach((a,k)=>{
    let f=k%2?v.ref:v.file;a.hidden=!f;
    if(f){a.href=base+f;a.querySelector('img').src=a.href}
  });
  const table=el('metrics');table.replaceChildren();
  v.metrics.forEach(fields=>{const tr=table.insertRow();fields.forEach(n=>tr.insertCell().textContent=n)});
}
el('query').oninput=el('filter').onchange=el('first').onchange=update;
el('side').onchange=()=>el('bands').dataset.side=el('side').value;
menu.onchange=()=>show(menu.selectedIndex);
el('prev').onclick=()=>show(menu.selectedIndex-1);el('next').onclick=()=>show(menu.selectedIndex+1);
document.onkeydown=e=>{if(!e.target.matches('input,select')&&['ArrowLeft','ArrowRight'].includes(e.key))show(menu.selectedIndex+(e.key==='ArrowRight'?1:-1))};
update();
</script></html>"""


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    parser.add_argument('root', type=Path)
    parser.add_argument('folder', type=Path)
    parser.add_argument('--jobs', type=int, default=6)
    args = parser.parse_args()
    args.folder.mkdir(parents=True, exist_ok=True)
    scan(args.root, args.folder, args.jobs)
    summarize(args.root, args.folder)
