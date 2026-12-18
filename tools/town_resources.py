"""从 Citris-60 的 TWN/MAP/TIL/ANI 引用链按需重打包赛利亚房间素材。"""
from __future__ import annotations
import argparse
import json
import re
import sys
from pathlib import Path
from character_resources import build
from ui_resources import ROOT, sha
from version_manifest import load_sources
sys.path.insert(0, str(ROOT / 'tests'))
from reference_pvf import Archive
from reference_ani import parse


def dependencies(pvf, town_id=1):
    """独立读取 gate 声明、地图和图块动画，保留来源哈希，不导出 PVF 条目。"""
    archive=Archive.open(pvf)
    scripts={}
    images=set()

    def read(path):
        """记录运行时实际读取正文的摘要，保留可编辑 PVF 本身。"""
        path=path.replace('\\','/').lower()
        raw=archive.read(path)
        scripts[path]=dict(path=path,sha256=sha(raw),bytes=len(raw))
        return raw

    listing=read('town/town.lst').decode('cp949')
    towns={int(n):p for n,p in re.findall(r'(\d+)\s+`([^`]+)`',listing)}
    town_path='town/'+towns[town_id].lower()
    town=read(town_path).decode('cp949')
    gates=[]
    for body in re.findall(r'\[area\](.*?)\[/area\]',town,re.S):
        if '`[gate]`' in body:
            number,path=re.match(r'\s*(\d+)\s+`([^`]+)`',body).groups()
            gates.append((int(number),'map/'+path.replace('\\','/').lower()))
    if not gates:raise ValueError('town has no gate')
    area,map_path=min(gates)
    text=read(map_path).decode('cp949')
    folder=map_path.rsplit('/',1)[0]
    for section in ['tile','extended tile']:
        block=re.search(r'\['+section+r'\](.*?)\[/'+section+r'\]',text,re.S)
        if block:
            for relative in re.findall(r'`([^`]+)`',block[1]):
                tile=read(folder+'/'+relative.lower()).decode('cp949')
                for path in re.findall(r'\[IMAGE\]\s+`([^`]+)`',tile):images.add('sprite/'+path.replace('\\','/').lower())
    for block in re.findall(r'\[(?:background )?animation\](.*?)\[/(?:background )?animation\]',text,re.S):
        for relative in re.findall(r'`([^`]+\.ani)`',block,re.I):
            clip=parse(read(folder+'/'+relative.lower()))
            for image in clip['image_paths']:
                path=image['text'].replace('\\','/').lower()
                images.add(path if path.startswith('sprite/') else 'sprite/'+path)
    return images,list(scripts.values()),dict(town=town_id,area=area,town_path=town_path,map_path=map_path)


def move_destination(client, output):
    """953F3F 使用的落点 ANI 由原 PVF 读取，仅重打包它引用的 IMG。"""
    path = 'common/etc/animation/movedestinationmark.ani'
    raw = Archive.open(output / 'Script.pvf').read(path)
    images = {'sprite/' + image['text'].replace('\\', '/').lower() for image in parse(raw)['image_paths']}
    return build(client, output, images, 'town-move-resources.json',
                 [dict(path=path, sha256=sha(raw), bytes=len(raw))], prefix='town_move')


def level_up(client, output):
    """4B9740 的三个普通城镇动画共用原 PVF，逐个核对实际引用的 IMG。"""
    archive = Archive.open(output / 'Script.pvf')
    images, scripts = set(), []
    for name in ('levelup', 'blast1', 'blast2'):
        path = f'common/commoneffect/animation/{name}.ani'
        raw = archive.read(path)
        scripts.append(dict(path=path, sha256=sha(raw), bytes=len(raw)))
        images.update('sprite/' + image['text'].replace('\\', '/').lower()
                      for image in parse(raw)['image_paths'])
    return build(client, output, images, 'town-level-up-resources.json', scripts, prefix='town_level_up')


def main():
    """只创建按需新包；已有不同正文明确失败，不修改原客户端与项目 PVF。"""
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output',type=Path,default=ROOT/'dnf-client')
    args=parser.parse_args()
    images,scripts,entry=dependencies(args.output/'Script.pvf')
    report=build(load_sources()['client'],args.output,images,'town-resources.json',scripts,prefix='town')
    object_images,object_scripts=object_dependencies(args.output/'Script.pvf',entry['map_path'])
    objects=build(load_sources()['client'],args.output,object_images,'town-object-resources.json',object_scripts,prefix='town_object')
    guild_entrance(load_sources()['client'],args.output,entry['map_path'])
    # 440526 预载表的索引 3 是 Base.img；4B298F 取第 101 帧绘制自身脚底光圈。
    player_images={'sprite/interface/base.img'}
    player=build(load_sources()['client'],args.output,player_images,'town-player-resources.json',[],prefix='town_player')
    marker = move_destination(load_sources()['client'], args.output)
    effects = level_up(load_sources()['client'], args.output)
    groups = (report, objects, player, marker, effects)
    all_images = sorted({path for group in groups for path in group['image_candidates']})
    all_scripts = [script for group in groups for script in group['scripts']]
    packages = [p for group in groups for p in group['packages']]
    summary = dict(entry=entry, images=all_images, scripts=all_scripts, packages=packages)
    target = ROOT / 'docs/resources/town-assets.json'
    target.write_text(json.dumps(summary, ensure_ascii=False, indent=2) + '\n', encoding='utf-8', newline='\n')
    print(json.dumps(dict(images=len(all_images), packages=len(packages), scripts=len(all_scripts), entry=entry)))


def guild_entrance(client,output,map_path):
    """仅重打包 61DC80 切到模式 2 时追加的 IMG，共用附件仍由原场景包提供。"""
    closed,_=object_dependencies(output/'Script.pvf',map_path)
    opened,scripts=object_dependencies(output/'Script.pvf',map_path,mode=2)
    return build(client,output,opened-closed,'town-agit-resources.json',scripts,prefix='town_agit')


def object_dependencies(pvf,map_path,mode=1):
    """按 610710 的对象类型和 61DCD0 附件模式收集场景外观。"""
    archive=Archive.open(pvf);scripts={};images=set()
    def read(path):
        """核对对象编号清单、OBJ 和 ANI 的实际正文。"""
        raw=archive.read(path);scripts[path]=dict(path=path,sha256=sha(raw),bytes=len(raw));return raw
    text=archive.read(map_path).decode('cp949')
    block=re.search(r'\[passive object\](.*?)\[/passive object\]',text,re.S)
    if not block:return images,[]
    rows=re.findall(r'(-?\d+)\s+(-?\d+)\s+(-?\d+)\s+(-?\d+)',block[1])
    paths={int(n):p.replace('\\','/').lower() for n,p in re.findall(r'(\d+)\s+`([^`]+)`',read('passiveobject/passiveobject.lst').decode('utf-8-sig'))}
    for number,_,_,_ in rows:
        if int(number)!=690:raise ValueError('passive object scene type requires investigation')
        path='passiveobject/'+paths[int(number)];obj=read(path).decode('cp949')
        strings=re.findall(r'`([^`]+)`',re.search(r'\[string data\](.*?)\[/string data\]',obj,re.S)[1])
        integers=list(map(int,re.findall(r'-?\d+',re.search(r'\[int data\](.*?)\[/int data\]',obj,re.S)[1])))
        if len(integers)!=2*len(strings):raise ValueError('incomplete object animation parameters')
        for i,relative in enumerate(strings):
            if integers[2*i] not in [0,mode]:continue
            clip=parse(read(path.rsplit('/',1)[0]+'/'+relative.lower()))
            for image in clip['image_paths']:
                name=image['text'].replace('\\','/').lower();images.add(name if name.startswith('sprite/') else 'sprite/'+name)
    return images,list(scripts.values())


if __name__=='__main__':
    main()
