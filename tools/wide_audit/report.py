"""汇总三个相同 PVF 的读图批次，输出中文 CSV、原始帧和可离线筛选的对照页。"""
import collections
import csv
import json
import shutil
import sys
from pathlib import Path

SCOPES = ['常规', '任务增量', '其他入口起点', '其余登记', '未登记']
WIDTHS = [1067, 854]
MANUAL = ['边列不重复', '试铺仍漏底']


def results(folder, out):
    """同路径只能出现一次，禁止把不同资源版本的对照混在一起。"""
    for key in ['inventory.json', 'pvf.sha256', 'packs.txt']:
        assert (folder / key).read_bytes() == (out / key).read_bytes()
    records = [json.loads(line) for f in sorted(folder.glob('*.jsonl'))
               for line in f.read_text('utf8').splitlines()]
    assert len(records) == len(dict(records))
    return dict(records)


def peak(v, width):
    """保留新增露底最多的时刻，顺序与探针的预览选择一致。"""
    return max((a for a in v.get('frames', []) if a[0] == width),
               key=lambda row: row[5], default=None)


def decision(v, scene, width):
    """窄图仅在两侧有重复依据且试铺未测到额外露底时列为自动候选。"""
    if 'error' in v:
        return '未渲染'
    a = peak(v, width)
    b = peak(scene, width)
    if v['width'] < width:
        if not v['repeat']:
            return MANUAL[0]
        if peak(v, -width)[5] or (b and peak(scene, -width)[5]):
            return MANUAL[1]
        return '试铺通过'
    if max(a[5], b[5] if b else 0) <= 1:
        return '单像素' if a[5] or (b and b[5]) else '未见新增'
    return '物件遮挡' if b and b[5] == 0 else '宽图漏底'


def export(out, full, local):
    """导出独立的范围、素材和证据字段，原始记录可追溯到视口和时刻。"""
    inv = json.loads((out / 'inventory.json').read_text('utf8'))
    base, obj, pkg = [results(folder, out) for folder in (out, full, local)]
    assert inv.keys() == base.keys() == obj.keys() == pkg.keys()
    assert all(v == base[p] for p, v in pkg.items() if 'error' not in v)
    (out / 'scene').mkdir(exist_ok=True)
    rows, cards = [], []
    counts = collections.Counter()
    for p in sorted(inv, key=lambda p: (SCOPES.index(inv[p]['scope']), p)):
        meta, v, scene = inv[p], base[p], obj[p]
        uid, scope = meta['uid'], meta['scope']
        idx = meta['id'] if meta['id'] is not None else ''
        dgn = ' / '.join(map(str, meta['dungeons']))
        width = v.get('width', '')
        if width:
            assert width == len(meta['tiles']) * 224
            assert all(peak(v, k) for k in [640, *WIDTHS])
            assert all(a[5] <= a[4] <= abs(a[0])*480 for a in v['frames'])
        row = {'范围': scope, '地图编号': idx, '副本编号': dgn, '地图路径': p,
               '实测逻辑宽度': width, '普通图块列数': len(meta['tiles']), '纵向相机上限': v.get('ymax',''),
               '视角时刻数含试铺': len(v.get('frames', [])), '640最大露底像素': peak(v,640)[5] if width else ''}
        card = [scope, idx, dgn, p, uid, width, v.get('error',''), {}, []]
        for w in WIDTHS:
            status = decision(v, scene, w)
            counts[scope, w, status] += 1
            a, b, c = peak(v,w), peak(v,-w), peak(scene,w)
            row.update({f'{w}结论':status, f'{w}总缺宽':max(0,w-width) if width else '',
                        f'{w}单帧最多新增像素':a[5] if a else '', f'{w}试铺后新增':b[5] if b else '',
                        f'{w}含物件新增':c[5] if c else '',
                        f'{w}峰值相机XY及毫秒':str(a[1:4]) if a else '',
                        f'{w}新增区域含端点':str(a[7]) if a and a[5] else ''})
            card[7][w] = [status, a, b, c]
        for k in [640,854,1067,-854,-1067]:
            name = f'{uid}.{k}.png'
            if (out / 'img' / name).exists():
                card[8].append(k)
            if k>640 and (full / 'img' / name).exists():
                shutil.copyfile(full / 'img' / name, out / 'scene' / name)
                card[8].append(10000+k)
        row.update({'普通TIL': ' | '.join(meta['tiles']), '扩展TIL': ' | '.join(meta['extended']),
                    '循环背景ANI': ' | '.join(meta['bg']), '摆放ANI去重': ' | '.join(meta['ani']),
                    '普通图块IMG及帧':json.dumps(v.get('images',[]),ensure_ascii=False),
                    '地图层异常': v.get('error',''), '含物件异常':scene.get('error',''),
                    '仅项目清单异常':pkg[p].get('error',''), '图像前缀':uid})
        cards.append(card)
        rows.append(row)
    for name, subset in [('all',rows), ('manual-20-9',[r for r in rows if r['范围'] in SCOPES[:2] and r['1067结论'] in MANUAL]),
                         ('manual-16-9',[r for r in rows if r['范围'] in SCOPES[:2] and r['854结论'] in MANUAL])]:
        with (out / (name+'.csv')).open('w',encoding='utf-8-sig',newline='') as fp:
            writer = csv.DictWriter(fp, fieldnames=rows[0].keys())
            writer.writeheader()
            writer.writerows(subset)
    # 相同普通图块有时配套了不同扩展行，分别给出列序列与完整地形分组。
    for w in WIDTHS:
        groups = collections.defaultdict(list)
        for row in rows:
            if row['范围'] in SCOPES[:2] and row[f'{w}结论'] in MANUAL:
                groups[row['普通TIL'],row['扩展TIL']].append(row)
        with (out / f'tiles-{w}.csv').open('w',encoding='utf-8-sig',newline='') as fp:
            writer = csv.writer(fp)
            writer.writerow(['数量','地图编号','普通TIL','扩展TIL','循环背景组合数','地图路径'])
            for key, members in sorted(groups.items(),key=lambda pair:-len(pair[1])):
                writer.writerow([len(members),' / '.join(str(r['地图编号']) for r in members),*key,
                                 len({r['循环背景ANI'] for r in members}),
                                 ' | '.join(r['地图路径'] for r in members)])
    for name, data in [('scene',obj), ('local-errors',{p:v['error'] for p,v in pkg.items() if 'error' in v})]:
        (out / (name+'.json')).write_text(json.dumps(data,ensure_ascii=False,separators=(',',':')),encoding='utf8')
    page = Path(__file__).with_name('gallery.html').read_text('utf-8-sig')
    payload = json.dumps(cards,ensure_ascii=False,separators=(',',':')).replace('<',r'\u003c')
    (out / 'index.html').write_text(page.replace('/*DATA*/',payload),encoding='utf8')
    for scope in SCOPES:
        for w in WIDTHS:
            print(scope,w,{s:n for (group,k,s),n in counts.items() if group==scope and k==w})
    for batch in [base,obj,pkg]:
        print('失败及帧数',collections.Counter(inv[p]['scope'] for p,v in batch.items() if 'error' in v),
              sum(len(v.get('frames',[])) for v in batch.values()))


if __name__ == '__main__':
    export(*(Path(s) for s in sys.argv[1:]))
