"""按 MAP 路径合并独立装图日志，检查 PNG 和边缘，生成离线图册。"""
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import argparse
import csv
import hashlib
import json
import os
import posixpath
import re
import sys

from PIL import Image
import numpy as np
from room_pixels import measure

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT/'tests'))
from reference_pvf import Archive


def load(folder, digest):
    """按完整路径登记。补测会重新编号，不能复用初次装图时的 script-N。"""
    assert (folder/'pvf.sha256').read_text().strip() == digest
    items = {}
    for file in sorted(folder.glob('[0-9]*.jsonl')):
        for line in file.read_bytes().splitlines():
            r = json.loads(line)
            assert r['path'] not in items and ('render' in r) != ('error' in r)
            items[r['path']] = r
    return items


def reason(archive, path, error):
    """查实旧图所有地砖缺项或原始迷宫符号，保留原包加载器的第一条报错。"""
    text = archive.read(path).decode('cp949', errors='replace')
    if error.startswith('PVF path not found'):
        names = re.findall(r'`([^`]+\.til)`', text.lower().replace('\\','/'))
        missing = {posixpath.normpath(posixpath.join(posixpath.dirname(path),n)) for n in names}
        missing -= archive.by_path.keys()
        assert error.partition(': ')[2] in missing
        return 'PVF 缺少地砖 ' + '、'.join(sorted(missing))
    if error.startswith('MAP [greed]'):
        raw = re.search(r'\[greed\]\s*`([^`]*)`', text)[1]
        assert not re.fullmatch('[A-P ]+', raw)
        return f'[greed] 使用「{raw}」，当前解析器仅接受 A 至 P'
    return error


def validate(record):
    """逐文件检查 PNG 的 CRC、解码、像素模式、宽高、清屏色和延伸区边界。"""
    entry, render, folder, out = record
    pics = []
    for view in render['views']:
        width = view['width']
        suffixes = ['']
        if width == 1067:
            suffixes.append('_c')
            if view['center'] and render['span'] < width:
                suffixes.append('_terrain')
        for suffix in suffixes:
            path = folder / 'img' / (view['file'] + suffix + '.png')
            with Image.open(path) as pic:
                assert pic.format == 'PNG' and pic.size == (width,480) and pic.mode=='RGB', path
                pic.verify()
            pixels = measure(path, view['origin'][0], render['span'])
            run = max((s[1] for s in pixels['seams']), default=0)
            pics.append(dict(src=Path(os.path.relpath(path,out)).as_posix(), width=width,
                             cam=view['camera'], center=view['center'], suffix=suffix, line=run, **pixels))
    assert {p['width'] for p in pics}=={640,844,854,1067}
    entry['pics'] = pics
    entry['line'] = max(p['line'] for p in pics)
    entry['edge'] = max(p['missing'] for p in pics)
    entry['clear'] = max(p['clear'] for p in pics)
    entry['review'] = entry['line']>=100 or entry['edge']>0 or entry['clear']>=1067
    if entry['review']:
        worst = max(pics,key=lambda p:(p['missing'],p['clear'],p['line']))
        entry['focus'] = worst['src']
        with Image.open(out/worst['src']) as pic:
            y,x = np.where(np.all(np.asarray(pic)==[39,35,43],axis=2))
        if len(x):
            row,n = Counter(y.tolist()).most_common(1)[0]
            entry['where'] = (f"同色点范围 X {x.min()}–{x.max()}，Y {y.min()}–{y.max()}。"
                              f"第 {row} 行有 {n} 个同色像素（坐标从零开始）。")
    return entry


def audit(root, pvf, out, jobs):
    """验证两套重测集与原始失败集一致，所有截图必须能回溯到同一份 PVF。"""
    archive = Archive.open(pvf)
    sha = hashlib.sha256(archive.data).hexdigest()
    expected = {line.split('\t')[2]:int(line.split('\t')[0]) for line in (out/'supplement.tsv').read_text(encoding='utf8').splitlines()}
    results, work, folders = [], [], []
    for group in ('indexed','archive'):
        base = root/('floor-'+group)
        source = root/('floor-'+group+'-source')
        folders.extend([base,source])
        first = load(base,sha)
        retry = load(source,sha)
        assert set(retry)=={p for p,r in first.items() if 'error' in r}
        for path, original in first.items():
            final = retry.get(path,original)
            assert final.get('dungeons')==original.get('dungeons') and final.get('map')==original.get('map')
            origin = source if path in retry else base
            entry = dict(path=path, group=group, d=original.get('dungeons',[expected[path]]), m=original.get('map'),
                         source=origin.name, project=original.get('error',''), error=final.get('error',''),
                         key=final.get('key',''), pics=[], status='原包补测' if path in retry else '项目包',
                         line=0, clear=0, edge=0, review=False, reason='')
            results.append(entry)
            if 'error' in final:
                entry['status']='加载失败'
                entry['reason']=reason(archive,path,entry['error'])
                continue
            if entry['project']:
                entry['reason']='项目包缺图 ' + entry['project'].split('IMG not packaged: ')[-1]
            render=final['render']
            assert not render['doors']
            entry.update(span=render['span'],wide=render['wide'])
            work.append((entry,render,origin,out))
    assert len(results)==len(expected) and {r['path'] for r in results}==set(expected)
    with ThreadPoolExecutor(max_workers=jobs) as pool:
        list(pool.map(validate,work))
    paths=[p['src'] for r in results for p in r['pics']]
    disk={Path(os.path.relpath(p,out)).as_posix() for folder in folders for p in (folder/'img').glob('*.png')}
    assert len(paths)==len(set(paths)) and set(paths)==disk, (len(paths),len(disk),list(set(paths)^disk)[:10])
    results.sort(key=lambda r:(r['d'], r['m'] or 65536, r['path']))
    report=dict(sha=sha, total=len(results), png=len(paths), maps=results)
    (out/'extra.json').write_text(json.dumps(report,ensure_ascii=False,separators=(',',':')),encoding='utf8')
    return report


def gallery(report,out):
    """逐图建立稳定序号，所有 PNG 使用相对路径，断网也可以筛选、翻页和看原图。"""
    rows = report['maps']
    header = ['序号','副本','编号','MAP路径','来源目录','结果','依据','项目包错误','补测错误',
              '地图宽','PNG数','最大同清屏色数','最大延伸区同清屏色数','最长边界竖线','边缘复核','重点图','复核位置','1067中心图','全部PNG']
    with (out/'extra.csv').open('w',newline='',encoding='utf-8-sig') as file:
        writer=csv.writer(file)
        writer.writerow(header)
        for i,r in enumerate(rows,1):
            pics=r['pics']
            center=next((p['src'] for p in pics if p['width']==1067 and p['center'] and not p['suffix']), '')
            r.update(id=i,center=center)
            writer.writerow([i,','.join(map(str,r['d'])),r['m'],r['path'],r['source'],r['status'],
                             r['reason'],r['project'],r['error'],r.get('span'),len(pics),
                             *([r[k] for k in ['clear','edge','line','review']] if pics else ['']*4),
                             r.get('focus'),r.get('where'),center,' | '.join(p['src'] for p in pics)])
    with (out/'extra-frames.csv').open('w',newline='',encoding='utf-8-sig') as file:
        writer=csv.writer(file)
        writer.writerow(['序号','MAP路径','PNG','逻辑宽度','相机','中心机位','同清屏色数','延伸区同清屏色数',
                         '其中原图整行同色','连续竖线','各边界X、连续竖线、均值、总超限数'])
        for r in rows:
            for p in r['pics']:
                writer.writerow([r['id'],r['path'],p['src'],p['width'],p['cam'],p['center'],p['clear'],
                                 p['missing'],p['inherited'],p['line'],p['seams']])
    summary = dict(pvf=report['sha'],png=report['png'],maps=len(rows),
                   status={g:Counter(r['status'] for r in rows if r['group']==g) for g in ('indexed','archive')},
                   review=sum(r['review'] for r in rows), edge=sum(r['edge']>0 for r in rows),
                   long_seam=sum(r['line']>=100 for r in rows), maximum=max(r['line']for r in rows),
                   failures=Counter(r['error']for r in rows if r['error']))
    (out/'extra-summary.json').write_text(json.dumps(summary,ensure_ascii=False,indent=2)+'\n', encoding='utf8')
    template = Path(__file__).with_name('extra_gallery.html').read_text(encoding='utf8')
    data=json.dumps(report,ensure_ascii=False,separators=(',',':')).replace('</','<\\/')
    (out/'extra.html').write_text(template.replace('/*DATA*/',data),encoding='utf8')
    print(json.dumps(summary, ensure_ascii=False,indent=2))


if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--root',type=Path,default=ROOT/'artifacts')
    parser.add_argument('--out',type=Path,default=ROOT/'artifacts/all-map-inventory')
    parser.add_argument('--pvf',type=Path,default=ROOT/'artifacts/floor-pvf1/Script.pvf')
    parser.add_argument('--jobs',type=int,default=4)
    args=parser.parse_args()
    gallery(audit(args.root.resolve(),args.pvf,args.out.resolve(),args.jobs),args.out.resolve())
