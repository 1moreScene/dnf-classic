"""核对离屏图、门的投影和试铺边缘。只读取截图，不修改原画面。"""
from concurrent.futures import ThreadPoolExecutor
from PIL import Image
import numpy as np
import json
from pathlib import Path
import sys


def measure(path, origin, span):
    """分别检查超出地图的左右两侧、原图边界及整幅画面底色。"""
    with Image.open(path) as file:
        rgb=np.asarray(file)
    w=rgb.shape[1]
    assert rgb.shape == (480, w, 3)
    left=max(0,origin)
    right=min(w,origin+span)
    # 只把与渲染器清屏色完全一致的像素计入本轮露底线索。
    blank=(rgb[:,:,0]==39)&(rgb[:,:,1]==35)&(rgb[:,:,2]==43)
    painted=0
    if blank.any():
        black,white=(path.with_name(path.stem+'_back_'+c+'.png') for c in ('black','white'))
        if black.exists() or white.exists():
            # 两个底色必须产生相同结果才说明地表完全不透明。没有对照时保留原判定。
            with Image.open(black) as a, Image.open(white) as b:
                assert a.mode==b.mode=='RGB' and a.size==b.size==(w,480)
                covered=(np.asarray(a)==np.asarray(b)).all(axis=2)
            painted=int((blank & covered).sum())
            blank &= ~covered
    missing=int(blank[:,:left].sum()+blank[:,right:].sum())
    # 老图本来就整行未覆盖时，单列为原图问题，避免把这些行全部算到补列头上。
    full_rows=blank[:,left:right].all(axis=1)
    inherited=int(blank[full_rows,:left].sum()+blank[full_rows,right:].sum())
    seams=[]
    for x in (left,right):
        if not 0<x<w:
            continue
        a=rgb[:,x-1].astype('int16')
        b=rgb[:,x].astype('int16')
        delta=np.abs(a-b).max(axis=1)
        # 边界处的长竖线可能属于原画建筑，排序后逐张复核。
        changed=np.flatnonzero(delta<=24)
        run=int(np.diff(np.r_[-1,changed,len(delta)]).max()-1)
        seams.append([x,run,round(float(delta.mean()),2),int((delta>24).sum())])
    return dict(missing=missing,painted_clear=painted,inherited=inherited,rows=int(full_rows.sum()),clear=int(blank.sum()),seams=seams)


def audit(item):
    """验证一组门型的全部文件并检查窄图的两种候选，不把试铺当作发布效果。"""
    r,root=item
    meta=r['render']
    folder=root/'img'
    result=dict(key=r['key'],files=0,observations={})
    for view in meta['views']:
        w=view['width']
        stem=view['file']
        for suffix in (['','_c'] if w==1067 else ['']):
            file=folder/(stem+suffix+'.png')
            with Image.open(file) as image:
                assert image.size==(w,480) and image.mode=='RGB'
                image.verify()
            result['files']+=1
        if w==1067 and view['center'] and meta['span']<w:
            background = folder/(stem+'_terrain.png')
            if background.is_file():
                result['terrain']=measure(background,view['origin'][0],meta['span'])
                result['files']+=1
        if w==854 and view['center']:
            result['base']=measure(folder/(stem+'.png'),view['origin'][0],meta['span'])['clear']
        if w==1067:
            result.setdefault('changed',{})[stem]=(
                (folder/(stem+'.png')).read_bytes()!=(folder/(stem+'_c.png')).read_bytes())
        if w in (844,854,1067) and meta['wide']:
            result['observations'][stem]=measure(folder/(stem+'.png'),view['origin'][0],meta['span'])
        if 'trial_origin' in view:
            for suffix in (['_trial','_reflect'] if w==1067 else ['_trial']):
                name=stem+suffix
                with Image.open(folder/(name+'.png')) as image:
                    assert image.size==(w,480) and image.mode=='RGB'
                    image.verify()
                result['observations'][name]=measure(folder/(name+'.png'),view['trial_origin'][0],meta['span'])
                result['files']+=1
    return result


def run(root,extra):
    """以当前包为主，仅对无法装入的组合采用本机原包的诊断图。"""
    items={}
    for data in dict.fromkeys((root,extra)):
        for f in sorted(data.glob('[0-9]*.jsonl')):
            for raw in f.read_bytes().splitlines():
                row=json.loads(raw)
                if 'render' in row:
                    items.setdefault(row['key'],(row,data))
    with ThreadPoolExecutor(max_workers=6) as pool, (root/'pixels.jsonl').open('w',encoding='utf8') as out:
        for record in pool.map(audit,items.values()):
            print(json.dumps(record,separators=(',',':')),file=out)
    print('完成截图和边缘检测',len(items))


if __name__=='__main__':
    run(*map(Path,sys.argv[1:]))
