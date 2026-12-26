"""按全部房间的原脚本、门层移除记录与同帧开关 PNG 核对四向门坐标。

python tools/wide_audit/gate_positions.py artifacts/gate-verified -o artifacts/all-gate-locations
需要 Pillow、NumPy、cryptography。宽度 640 为原始对照，844、854、1067 为宽屏。
包围盒是移除整组门层后的像素范围，包含墙和装饰。开关差异也可能含其他门。
仅将未对齐的观测列作复核线索，不能据此认定门位错误或实际过门成功。
"""
import argparse
import csv
import hashlib
import html
import json
import os
import re
import sys
from collections import Counter, defaultdict
from concurrent.futures import ThreadPoolExecutor
from functools import lru_cache
from pathlib import Path

import numpy as np
from PIL import Image, ImageChops

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / 'tests'))
from reference_pvf import Archive

WIDTHS = (640, 844, 854, 1067)
DIRECTIONS = dict(Left='左', Right='右', Up='上', Down='下')


def load(path):
    """读取分片日志，保留不同迷宫格子及其相邻目标。"""
    return [json.loads(line) for src in sorted(path.glob('[0-9]*.jsonl'))
            for line in src.read_bytes().splitlines()]


def table(path, rows, keys=None):
    """即使没有可疑记录也输出带列名的表。"""
    with path.open('w', newline='', encoding='utf-8-sig') as f:
        writer = csv.DictWriter(f, fieldnames=keys or rows[0].keys())
        writer.writeheader()
        writer.writerows(rows)


def intersect(a, b):
    """矩形使用左闭右开区间，返回交集像素数。"""
    return max(0, min(a[2], b[2])-max(a[0], b[0])) * max(0, min(a[3], b[3])-max(a[1], b[1]))


def area(direction, x, y):
    """复核 491601 构造的 92ACD0 通道区，参照 game/src/dungeon/entry.rs。"""
    if direction == 'Left':
        return [x, y-53, 120, 106]
    if direction == 'Right':
        return [x-120, y-53, 120, 106]
    return [x-70, y-20, 140, 40]


def by_view(record):
    """以门索引对齐每个宽度的目标机位，排除其他采样机位。"""
    return {(c['index'], v['width']): (v, c)
            for v in record['render']['views'] for c in v['checks']}


def switch(item):
    """实际开关差异限制在一秒后的门层范围，保留到触发区的最近像素距离。"""
    path, ck, zone = item
    closed = path.with_name(path.stem + '_c.png')
    if not ck['pixels']:
        return dict(开关像素=0, 开关交集=0, 最近距离=None, 开关范围=None)
    l, t, r, b = ck['bounds']
    crop = (l, t, r+1, b+1)
    with Image.open(path) as opened, Image.open(closed) as shut:
        if opened.size != (1067, 480) or shut.size != opened.size:
            raise ValueError(path)
        diff = ImageChops.difference(opened.crop(crop).convert('RGB'), shut.crop(crop).convert('RGB'))
    # 用三个通道的最大值找差异，避免灰度转换漏掉只有单通道轻微变化的点。
    red, green, blue = diff.split()
    mask = ImageChops.lighter(ImageChops.lighter(red, green), blue)
    yy, xx = np.nonzero(np.asarray(mask))
    if not len(xx):
        return dict(开关像素=0, 开关交集=0, 最近距离=None, 开关范围=None)
    xx += l
    yy += t
    dx = np.maximum(zone[0]-xx, xx-zone[2]+1)
    dy = np.maximum(zone[1]-yy, yy-zone[3]+1)
    distance = np.maximum(np.maximum(dx, dy), 0)
    return dict(开关像素=int(xx.size), 开关交集=int((distance == 0).sum()),
                最近距离=int(distance.min()), 开关范围=[int(xx.min()), int(yy.min()), int(xx.max()), int(yy.max())])


def collect(root, dst, pvf, workers):
    """覆盖所有副本格子，并复用完全相同的门物件组合。"""
    archive = Archive.open(pvf)
    sha = hashlib.sha256(archive.data).hexdigest()
    if sha != (root/'pvf.sha256').read_text().strip():
        raise ValueError('PVF 与截图批次哈希不符')
    rows = load(root)
    renders = {r['key']: r for r in rows if 'render' in r}
    if set(renders) != {r['key'] for r in rows}:
        raise ValueError('存在无截图的组合')
    with (root/'gates.csv').open(encoding='utf-8-sig', newline='') as f:
        gates = {(s['组合'], int(s['序号'])): s for s in csv.DictReader(f)}
    folders = {(root/s['截图1067一秒']).resolve().parents[1] for s in gates.values()}
    after = {}
    for folder in folders:
        if (folder/'pvf.sha256').read_text().strip() != sha or (folder/'elapsed.txt').read_text().strip() != '1000':
            raise ValueError('一秒截图批次不符')
        for entry in load(folder):
            if 'render' in entry:
                for key, vc in by_view(entry).items():
                    after[entry['key'], *key] = vc

    @lru_cache(None)
    def script(path):
        """只读 MAP 的 [pathgate pos]，顺序为左、右、上、下。"""
        raw = archive.read(path)
        block = re.findall(rb'\[pathgate pos\]([^\[]+)', raw)
        if not block:
            return {}
        nums = [int(v) for v in re.findall(rb'-?\d+', block[-1])]
        if len(nums) != 8:
            raise ValueError((path, nums))
        return dict(zip(DIRECTIONS, (nums[i:i+2] for i in range(0, 8, 2))))

    slots = Counter()
    for r in rows:
        k = r['key']
        slots[k] += 1
        if r['path'] != renders[k]['path']:
            raise ValueError(('脚本不同', k))
        ref = renders[k]['render']['doors']
        for g, d in zip(r.get('gates', []), ref, strict=True):
            if any(g[n] != d['gate'][n] for n in ('position', 'direction', 'object')) or (
                    (g['destination'] is None) != (d['gate']['destination'] is None)):
                raise ValueError(('不能复用组合', k))
    result, jobs, summary = [], [], []
    for key, r in sorted(renders.items(), key=lambda p: (p[1]['d'], p[1]['map'], p[0])):
        meta = r['render']
        checks = by_view(r)
        for i, door in enumerate(meta['doors']):
            gate = door['gate']
            x, y = gate['position']
            direction = gate['direction']
            active = gate['destination'] is not None
            val = gates.get((key, i))
            if active != bool(val):
                raise ValueError(('有效出口与 CSV 不同', key, i))
            world = area(direction, x, y)
            script_pos = script(r['path']).get(direction)
            if active and (json.loads(val['世界触发区XYWH']) != door['area'] or
                           json.loads(val['世界锚点']) != gate['position']):
                raise ValueError(('CSV 与门记录坐标不同', key, i))
            base = dict(副本=r['d'], 地图=r['map'], 组合=key, 序号=i, 格子数=slots[key],
                        方向=DIRECTIONS[direction], 对象=gate['object'], 类型='出口' if active else '墙',
                        脚本=r['path'], 脚本锚点=script_pos, 世界锚点=[x, y], 世界区XYWH=door['area'],
                        原宽=meta['span'], 脚本一致=script_pos == [x, y], 触发区一致=world == door['area'])
            for width in WIDTHS:
                v, ck = checks[i, width]
                ox, oy = v['origin']
                left, top, w, h = door['area']
                zone = [left+ox, top+oy, left+ox+w, top+oy+h]
                cx, cy = ck['center']
                bounds = ck['bounds']
                l, t, b, d = bounds if ck['pixels'] else (0, 0, -1, -1)
                box = [l, t, b+1, d+1]
                screen = [0, 0, width, 480]
                cross = intersect(zone, box)
                clip = w*h - intersect(zone, screen)
                edges = ''.join(tag for tag, cut in zip('左右上下', (l == 0, b == width-1, t == 0, d == 479)) if cut)
                pad = -ox if direction == 'Left' else ox+meta['span']-width
                path = root/'img'/(v['file']+'.png')
                if active:
                    if (json.loads(val[f'中心{width}']) != ck['center'] or
                            int(val[f'差异像素{width}']) != ck['pixels'] or
                            (ck['pixels'] and json.loads(val[f'可见范围{width}']) != bounds) or
                            Path(val[f'截图{width}']).stem != v['file']):
                        raise ValueError(('CSV 与日志机位不符', key, i, width))
                row = dict(**base, 宽度=width, 原点=v['origin'], 锚点投影=[x+ox, y+oy], 中心=[cx, cy],
                           中心一致=(cx == zone[0]+w//2 and cy == zone[1]+h//2), 中心命中=ck['hit'],
                           触发区LTRB=zone, 屏外像素=clip, 门层像素=ck['pixels'], 门层范围=bounds,
                           包围盒相交=cross, 包围盒含中心=(l <= cx <= b and t <= cy <= d),
                           贴边=edges, 外侧补列=max(0, -pad) if direction in ('Left', 'Right') else 0,
                           图像=os.path.relpath(path, dst).replace('\\','/'))
                result.append(row)
                if active and width == 1067:
                    delayed, check = after[key, i, width]
                    png = (root/val['截图1067一秒']).resolve()
                    if check['center'] != [cx, cy] or delayed['file'] != png.stem:
                        raise ValueError(('一秒截图与机位不同', key, i))
                    jobs.append((png, check, zone))
                    summary.append(dict(**row, 一秒图=os.path.relpath(png, dst).replace('\\','/')))
    table(dst/'views.csv', result)
    print('完成投影', len(rows), len(renders), len(result), len(summary), flush=True)
    with ThreadPoolExecutor(max_workers=workers) as executor:
        for r, info in zip(summary, executor.map(switch, jobs), strict=True):
            r.update(info)
    table(dst/'active.csv', summary)
    return rows, result, summary, sha


def publish(dst, rows, views, summary, sha):
    """按不同依据分组筛选，外接框、门扇和脚底通行范围不能互相替代。"""
    import statistics

    groups, catalog = defaultdict(list), defaultdict(dict)
    for r in views:
        catalog[r['组合'], r['序号']][r['宽度']] = r
    for r in summary:
        groups[r['对象'], r['方向']].append(r['开关像素'])
    active = {(r['组合'], r['序号']): r for r in summary}
    records, cards, coverage = [], [], []
    for k, views_by_width in catalog.items():
        r = active.get(k, views_by_width[1067])
        is_gate = k in active
        clip = [w for w in WIDTHS[1:] if views_by_width[w]['屏外像素']]
        cut = [w for w in WIDTHS[1:] if not views_by_width[w]['包围盒含中心']]
        lateral = r['方向'] in ('左', '右')
        gap = None
        if lateral and r['门层像素']:
            gap = r['门层范围'][0] if r['方向'] == '左' else 1066-r['门层范围'][2]
        med = statistics.median(groups[r['对象'], r['方向']]) if is_gate else None
        flags = []
        if any(not all((v['脚本一致'], v['触发区一致'], v['中心一致'])) for v in views_by_width.values()):
            flags.append('投影不符')
        if is_gate:
            if any(not v['中心命中'] or not v['包围盒相交'] for v in views_by_width.values()):
                flags.append('命中或门层缺失')
            if not r['开关交集']:
                flags.append('开关像素未交')
            if med and r['开关像素'] < med*0.3:
                flags.append('开关变化偏少')
            if clip:
                flags.append('触发区截断')
            if gap and gap >= 16:
                flags.append('侧门离边')
        priority = len(flags)
        if is_gate:
            if cut:
                flags.append('中心不在门层框内')
            if len(r['贴边']) >= 2:
                flags.append('门层触及多边')
        elif r['门层像素'] and r['外侧补列']:
            flags.append('补列区墙体')
        item = dict(副本=r['副本'], 地图=r['地图'], 组合=r['组合'], 序号=r['序号'],
                    类型=r['类型'], 方向=r['方向'], 对象=r['对象'], 优先复核=bool(priority),
                    原因='、'.join(flags), 宽屏截断=clip, 宽屏中心在框外=cut,
                    侧面空隙=gap, 同门开关像素中位数=med, 开关像素=r.get('开关像素'),
                    开关交集=r.get('开关交集'), 最近距离=r.get('最近距离'), 开关范围=r.get('开关范围'),
                    脚本=r['脚本'], 脚本锚点=r['脚本锚点'], 脚本一致=r['脚本一致'],
                    一秒图=r.get('一秒图'), **{f'图{w}': views_by_width[w]['图像'] for w in WIDTHS})
        records.append(item)
        cards.append(dict(d=r['副本'], m=r['地图'], k=k[0], i=k[1], name=r['方向']+r['类型'],
                          obj=r['对象'], flags=flags, rank=priority, anchor=r['世界锚点'],
                          png=r.get('一秒图'), delta=r.get('开关范围'), overlap=r.get('开关交集'),
                          dist=r.get('最近距离'), views={str(w): [v['图像'], v['触发区LTRB'],
                              v['门层范围'] if v['门层像素'] else None, v['锚点投影'], v['屏外像素']]
                              for w, v in views_by_width.items()}))
    for row in rows:
        doors = row.get('gates', [])
        coverage.append(dict(副本=row['d'], 地图=row['map'], 迷宫=row.get('maze'),
                             格子=row.get('pos'), 类型=row['kind'], 组合=row['key'], 脚本=row['path'],
                             出口数=sum(g['destination'] is not None for g in doors),
                             墙体数=sum(g['destination'] is None for g in doors)))
    table(dst/'rooms.csv', coverage)
    table(dst/'positions.csv', records)
    table(dst/'suspects.csv', [r for r in records if r['优先复核']], records[0])
    counts = dict(PVF=sha, 副本=len({r['d'] for r in rows}), 地图=len({r['map'] for r in rows}),
                  格子=len(rows), 组合=len({r['key'] for r in rows}), 出口=len(summary),
                  墙=len(catalog)-len(summary), 投影次数=len(views),
                  四向出口=Counter(r['方向'] for r in summary),
                  复核记录=sum(r['优先复核'] for r in records),
                  复核组合=len({r['组合'] for r in records if r['优先复核']}),
                  复核地图=len({r['地图'] for r in records if r['优先复核']}),
                  分类=Counter(tag for c in cards for tag in c['flags']), 宽度={})
    for width in WIDTHS:
        batch = [v for v in views if v['宽度'] == width and v['类型'] == '出口']
        counts['宽度'][width] = dict(中心命中=sum(v['中心命中'] for v in batch),
            相交=sum(v['包围盒相交'] > 0 for v in batch),
            截断=Counter(v['方向'] for v in batch if v['屏外像素']),
            门层框外=Counter(v['方向'] for v in batch if not v['包围盒含中心']))
    detail = json.dumps(counts, ensure_ascii=False, indent=2)
    (dst/'summary.json').write_text(detail, encoding='utf8')
    print(detail)
    page = GALLERY.replace('@@BODY@@', json.dumps(cards, ensure_ascii=False, separators=(',', ':')).replace('<', r'\u003c'))
    page = page.replace('@@SUMMARY@@', html.escape(detail))
    (dst/'index.html').write_text(page, encoding='utf8')


GALLERY = r"""<!doctype html><html lang="zh-CN"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1"><title>四向出口位置复核</title>
<style>body{background:#151922;color:#e7ecf9;font:15px/1.6 system-ui;margin:auto;max-width:1100px;padding:20px}
a{color:#95cfff}figure{margin:0 0 2em}header{position:sticky;top:0;background:#151922;z-index:2;padding:.4em 0}
select,button,input{font:inherit;margin:.2em;padding:.25em;border-radius:5px}article{position:relative;overflow:hidden}
img{display:block;width:100%;height:auto}i{position:absolute;box-sizing:border-box;border:2px solid}
.hide i{display:none}#status{color:#c6d5df}small{color:#a9b6cb}h3{margin-bottom:.35em}</style></head><body>
<h1>四向出口位置复核</h1>
<a href="rooms.csv">全部格子</a>　<a href="views.csv">各宽度投影</a>　<a href="active.csv">开关差异</a>　
<a href="positions.csv">全部门墙</a>　<a href="suspects.csv">优先复核</a>　<a href="summary.json">汇总</a>
<p>以脚底为准。<b style="color:#42ffcf">绿色框</b>为触发区，墙只标参考区域。白点为脚本锚点。
<b style="color:#ffca4d">黄色框</b>为初始移除门层的差异包围盒。<b style="color:#ff74d3">粉色框</b>为一秒开关变化包围盒。
框相交不保证门扇像素相交。开关变化可能含其他门，横木、墙和装饰可能遮挡出口。</p>
<details><summary>筛选口径与统计</summary>优先复核包含投影不符、命中或门层缺失、一秒开关变化未交触发区、
变化像素不足同方向同对象中位数 30%、任一宽屏截断触发区、1067 下侧门距边至少 16 像素。
30% 和 16 像素只用于筛选，门层贴边或脚底区留白本身不代表定位错误。区间右端和下端不计入触发区。<pre>@@SUMMARY@@</pre></details>
<header><select id="filter"><option>优先复核</option><option>全部出口</option><option>全部门墙</option></select>
<select id="width"><option value="open">1067 开门一秒</option><option value="closed">1067 关门一秒</option>
<option>1067</option><option>854</option><option>844</option><option>640</option></select>
<input id="q" placeholder="副本、MAP、门或组合" size="18"><label><input type="checkbox" checked id="show">标记</label>
<button id="prev">上页</button><button id="next">下页</button><span id="status"></span></header>
<main id="cards"></main>
<script>
const data=@@BODY@@, el=id=>document.getElementById(id), cap=8
let p=0
for(const tag of new Set(data.flatMap(c=>c.flags)))el('filter').add(new Option(tag,tag))
// 只改变网页上的参考矩形，点击可查看未标记的原截图。
function box(b,w,col,inc=0){
 if(!b)return ''
 const [l,t,r,d]=b
 return '<i style="border-color:'+col+';left:'+100*l/w+'%;top:'+100*t/480+'%;width:'+100*(r-l+inc)/w+'%;height:'+100*(d-t+inc)/480+'%"></i>'
}
// 每页只实例化可见图片，避免一次解码所有房间。
function draw(){
 const mode=el('filter').value,q=el('q').value.trim(),view=el('width').value
 const list=data.filter(c=>(mode==='全部门墙'||(mode==='优先复核'?c.rank:mode==='全部出口'?!!c.png:c.flags.includes(mode)))&&
 [c.k,c.name,String(c.obj)].some(s=>s.includes(q))).sort((a,b)=>b.rank-a.rank)
 const last=Math.max(1,Math.ceil(list.length/cap))
 p=Math.max(0,Math.min(p,last-1))
 el('status').textContent=' '+list.length+' 条　'+(p+1)+' / '+last
 el('cards').innerHTML=list.slice(p*cap,p*cap+cap).map(c=>{
  const w=Number(view)||1067,[src,area,layer,[x,y],out]=c.views[w]
  const late=!Number(view)&&c.png
  const path=late?(view==='open'?c.png:c.png.replace(/\.png$/,'_c.png')):src
  return '<figure><h3>'+c.d+' / '+c.m+'　'+c.name+' '+c.obj+'　'+c.flags.join('、')+'</h3>'+
  '<small>'+c.k+'　世界锚点 '+c.anchor+'　区 '+area+'　屏外 '+out+' px²'+
  (late?'　一秒变化交集 '+c.overlap+' px²　最近 '+(c.dist??'无')+' px':'')+'</small>'+
  '<article style="max-width:'+w+'px"><a href="'+path+'" target="_blank"><img loading="lazy" src="'+path+'" width="'+w+'" height="480">'+
  (late?box(c.delta,w,'#ff74d3',1):box(layer,w,'#ffca4d',1))+box(area,w,'#42ffcf')+box([x-2,y-2,x+3,y+3],w,'white')+
  '</a></article></figure>'
 }).join('')
}
for(const n of ['filter','q','width'])el(n).oninput=()=>{p=0;draw()}
el('prev').onclick=()=>{p--;draw();window.scrollTo(0,0)}
el('next').onclick=()=>{p++;draw();window.scrollTo(0,0)}
el('show').onchange=()=>el('cards').classList.toggle('hide',!el('show').checked)
draw()
</script></body></html>"""


def main():
    """写入独立目录，不动原始截图和脚本。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('root', type=Path)
    parser.add_argument('-o', '--output', type=Path, required=True)
    parser.add_argument('--pvf', type=Path, default=ROOT/'dnf-client/Script.pvf')
    parser.add_argument('--workers', type=int, default=5)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    rows, result, summary, sha = collect(args.root, args.output, args.pvf, args.workers)
    publish(args.output, rows, result, summary, sha)


if __name__ == '__main__':
    main()
