"""将逐房间截图、通道几何与边缘测量合并成离线审查页。"""
import csv
import json
import os
import sys
from collections import defaultdict
from pathlib import Path


def load(root):
    """只读分片日志，忽略图像计数文件。"""
    return [json.loads(line) for path in sorted(root.glob('[0-9]*.jsonl'))
            for line in path.read_bytes().splitlines()]


def export(root, name, rows):
    """输出带 UTF-8 签名的表格，坐标数组保留原始顺序。"""
    with (root / name).open('w', newline='', encoding='utf-8-sig') as f:
        table = csv.DictWriter(f, fieldnames=rows[0])
        table.writeheader()
        table.writerows(rows)


def inspect(root, source, baseline, later, later_extra):
    """按组合合并只读补测图，所有原始格子和缺失资源仍在表中可追溯。"""
    sha = (root/'pvf.sha256').read_text().strip()
    assert sha == (source/'pvf.sha256').read_text().strip()
    from PIL import Image
    late = {}
    for src in dict.fromkeys((later,later_extra)):
        assert (src/'pvf.sha256').read_text().strip()==sha
        assert (src/'elapsed.txt').read_text().strip()=='1000'
        for row in load(src):
            if 'render' in row:
                late.setdefault(row['key'],(row,src))
    rows = load(root)
    assert all('key' in r for r in rows), '存在无法生成组合的房间，需先检查分片日志'
    errors = {r['key']:r['error'] for r in rows if 'error' in r}
    render = {r['key']:r for r in rows if 'render' in r}
    for r in load(source):
        if 'render' in r and r['key'] in errors:
            render[r['key']] = r
    pixels = {p['key']:p for p in map(json.loads,(root/'pixels.jsonl').read_bytes().splitlines())}
    assert set(render) == set(pixels) == {r['key'] for r in rows}
    with baseline.open(encoding='utf-8-sig') as stream:
        main = {int(r['地图编号']) for r in csv.DictReader(stream) if r['范围'] in ('常规','任务增量')}
    assert set(late)==set(render)
    records, gates, gallery = [], [], []
    groups, slots = defaultdict(list), defaultdict(list)
    for r in rows:
        k = r['key']
        rg = r.get('gates',[])
        # 不同格子相邻目标不同，但复用画面必须逐个门的方向、位置、对象和开关状态都相同。
        assert len(rg) == len(render[k]['render']['doors'])
        for a,b in zip(rg,render[k].get('gates',[])):
            assert a['position']==b['position'] and a['object']==b['object']
            assert a['direction']==b['direction'] and (a['destination'] is None)==(b['destination'] is None)
        slots[k].append([r.get('maze'),r.get('pos'),r.get('boss'),r['kind'],r.get('floor')])
        records.append(dict(副本=r['d'],迷宫=r.get('maze'),首领=r.get('boss'),房间=r.get('pos'),
                            楼层序号=r.get('floor'),类型=r['kind'],任务=r.get('quest'),地图=r['map'],
                            路径=r['path'],组合=k,通道=json.dumps(rg,separators=(',',':')),
                            建图异常=r.get('layout_error'),项目包异常=errors.get(k)))
    for r in sorted(render.values(),key=lambda a:(a['d'],a['map'],a['key'])):
        k,m,meta = r['key'],r['map'],r['render']
        px = pixels[k]
        folder = Path(os.path.relpath((source if k in errors else root)/'img',root)).as_posix()+'/'
        span,wide = meta['span'],meta['wide']
        flags = []
        if k in errors:
            flags.append('原包补测')
        if r.get('layout_error'):
            flags.append('建图异常')
        if not wide:
            flags.append('回退640')
            if span>=844:
                flags.append('844原宽足够')
        elif span<1067:
            flags.append('已补列')
        else:
            flags.append('原图足宽')
        checks, pics = {}, []
        for v in meta['views']:
            w,file = v['width'],v['file']
            tags = ['','_c'] if w==1067 else ['']
            if w==1067 and v['center'] and 'terrain' in px:
                tags.append('_terrain')
            if 'trial_origin' in v:
                tags += ['_trial','_reflect'] if w==1067 else ['_trial']
            for tag in tags:
                path = folder+file+tag+'.png'
                assert (root/path).is_file(), path
                origin = v['trial_origin'] if tag in ('_trial','_reflect') else v['origin']
                pics.append([path,w,tag,v['center'],v['camera'],origin,v['targets']])
            for c in v['checks']:
                checks[c['index'],w] = (v,c)
        assert len(pics)==px['files']
        delayed,src = late[k]
        follow = {}
        for v in delayed['render']['views']:
            for suffix,tag in (('','_open1'),('_c','_shut1')):
                file = src/'img'/(v['file']+suffix+'.png')
                with Image.open(file) as image:
                    assert image.size==(1067,480) and image.mode=='RGB'
                    image.verify()
                path = Path(os.path.relpath(file,root)).as_posix()
                pics.append([path,1067,tag,v['center'],v['camera'],v['origin'],v['targets']])
                if not suffix:
                    for c in v['checks']:
                        follow[c['index']] = path,c
        focus = None
        for i,door in enumerate(meta['doors']):
            g = door['gate']
            if g['destination'] is None:
                continue
            direction = {'Left':'左','Right':'右','Up':'上','Down':'下'}[g['direction']]
            v,t = checks[i,1067]
            info = dict(副本=r['d'],地图=m,组合=k,序号=i,方向=direction,对象=g['object'],
                        世界锚点=g['position'],世界触发区XYWH=door['area'])
            standing = door.get('standing', [])
            info['地面与门框可站立'] = all(c['tiles'] for c in standing) if standing else None
            info['计入物件可站立'] = all(c['center'] for c in standing) if standing else None
            info['解除守门机关后可站立'] = (all(c['after_keeper'] for c in standing)
                                           if standing and 'after_keeper' in standing[0] else None)
            info['足迹与返回落点'] = json.dumps(standing, separators=(',', ':'))
            notes = []
            for width in sorted({v['width'] for v in meta['views']}):
                shot,c = checks[i,width]
                info[f'中心{width}'] = c['center']
                info[f'命中{width}'] = c['hit']
                info[f'差异像素{width}'] = c['pixels']
                info[f'可见范围{width}'] = c['bounds'] if c['pixels'] else None
                info[f'截图{width}'] = folder+shot['file']+'.png'
                if not c['hit']:
                    notes.append('中心未命中')
                if not c['pixels']:
                    notes.append('移除门层无变化')
            shot1, c1 = follow[i]
            assert c1['center']==t['center'] and c1['hit']==t['hit']
            info['截图1067一秒'] = shot1
            info['差异像素1067一秒'] = c1['pixels']
            if not c1['pixels']:
                notes.append('一秒后门层无变化')
            if wide and span<1067 and direction in ('左','右'):
                notes.append('门外有补列')
            if '中心未命中' in notes or '移除门层无变化' in notes:
                focus = i
            flags.extend(notes)
            info['提示']='、'.join(dict.fromkeys(notes))
            gates.append(info)
        stats = px['observations']
        test = [v for f,v in stats.items() if '_1067_' in f and (wide or f.endswith('_trial'))]
        blank = max(v['missing'] for v in test)
        line = max((s[1] for v in test for s in v['seams']),default=0)
        flip = max((v['missing'] for f,v in stats.items() if f.endswith('_reflect')),default=0)
        fit = max((v['clear'] for f,v in stats.items() if '_844_' in f),default=0)
        peak = max(v['clear'] for v in test)
        residual = max(v['missing']-v['inherited'] for v in test)
        worst = max((f for f in stats if '_1067_' in f and (wide or f.endswith('_trial'))),
                    key=lambda f:(stats[f]['missing'],max((s[1] for s in stats[f]['seams']),default=0),stats[f]['clear']))
        if peak>=1067:
            flags.append('整图底色复核')
        if blank:
            flags.append('延伸区有底色' if wide else '试铺有底色')
        static_line = max((s[1] for s in px.get('terrain',{}).get('seams',[])),default=0)
        if static_line>=100:
            flags.append('背景长竖线')
        if line>=100:
            flags.append('已补列长竖线' if wide else '试铺长竖线')
        if not wide and not blank and line<100:
            flags.append('试铺待复核')
        entry = dict(d=r['d'],m=m,k=k,path=r['path'],span=span,wide=wide,pics=pics,
                     tags=list(dict.fromkeys(flags)),areas=[o['area'] for o in meta['doors']],
                     doors=[g['direction'] if g['destination'] is not None else '' for g in r.get('gates',[])],
                     terrain=static_line,blank=blank,residual=residual,peak=peak,worst=folder+worst+".png",line=line,flip=flip,fit=fit,slots=slots[k],error=errors.get(k) or r.get('layout_error'))
        if focus is not None:
            entry['focus'] = focus
        gallery.append(entry)
        groups[m].append(entry)
    maps = []
    for m,items in sorted(groups.items()):
        ref = items[0]
        assert all((e['span'],e['wide'],e['path'])==(ref['span'],ref['wide'],ref['path']) for e in items)
        worst = max(items,key=lambda e:(e['blank'],e['line'],e['peak']))
        tags = list(dict.fromkeys(t for e in items for t in e['tags']))
        risk = ('原宽足够' if ref['span']>=1067 else
                ('已补列长竖线' if worst['line']>=100 else '已补列') if ref['wide'] else
                '试铺有底色' if worst['blank'] else '试铺长竖线' if worst['line']>=100 else '试铺待复核')
        for e in items:
            e.update(risk=risk,main=m in main)
        if not ref["wide"] and ref["span"]>=844 and not any(e["fit"] for e in items):
            for e in items:
                e["tags"].append("844试铺无底色")
            tags.append("844试铺无底色")
        maps.append(dict(地图=m,范围='原目录' if m in main else '目录外',副本=sorted({e['d'] for e in items}),
                         路径=ref['path'],宽度=ref['span'],组合数=len(items),分类=risk,提示='、'.join(tags),
                         当前开启宽屏=ref['wide'],原宽可容纳844=ref['span']>=844,
                         补列或试铺底色峰值=worst['blank'],排除原区整行底色后峰值=max(e['residual'] for e in items),
                         背景最长竖线=max(e['terrain'] for e in items),补列或试铺最长竖线=max(e['line'] for e in items),反射底色峰值=max(e['flip'] for e in items),
                         试铺844整图底色峰值=max(e['fit'] for e in items),重点截图=worst['worst']))
    export(root,'maps.csv',maps)
    export(root,'gates.csv',gates)
    export(root,'rooms.csv',records)
    total = sum(len(e['pics']) for e in gallery)
    summary = f"{len({r['d'] for r in rows}):,} 个副本编号 · {len(rows):,} 条房间记录 · {len(maps):,} 张地图 · {len(gallery):,} 组画面 · {len(gates):,} 个出口 · {total:,} 张截图"
    data = json.dumps(gallery,ensure_ascii=False,separators=(',',':')).replace('<',r'\u003c')
    html = Path(__file__).with_name('room_gallery.html').read_text(encoding='utf8')
    html = html.replace('@SUMMARY@',summary).replace('@PVF@',sha).replace('@DATA@',data)
    (root/'index.html').write_text(html,encoding='utf8')
    print(summary)


if __name__=='__main__':
    inspect(*[Path(x).resolve() for x in sys.argv[1:]])
