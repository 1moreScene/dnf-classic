"""从本地原始 PVF 追踪物品召唤的场地动画、MOB 动作与图集。"""
import csv
import json
import posixpath
import re
from character_resources import build
from town_area_resources import ROOT, Archive, load_sources, parse, sha


def prepare():
    """只增补当前地下城已挂载的包没有提供的动画图像，保留原始脚本摘要。"""
    source = load_sources()['client']
    dest = ROOT/'dnf-client'
    archive = Archive.open(source/'Script.pvf')
    images, scripts = set(), {}
    paths = {}

    def visit(path):
        """按脚本所在目录解析 ANI、ACT，IMG 仍使用归档虚拟路径。"""
        path = posixpath.normpath(path.replace('\\','/')).lower()
        if path in scripts or path not in archive.by_path:
            return
        raw = archive.read(path)
        scripts[path] = sha(raw)
        if path.endswith('.ani'):
            for image in parse(raw)['image_paths']:
                name = image['text'].replace('\\','/').lower()
                if name:
                    images.add(name if name.startswith('sprite/') else 'sprite/'+name)
            return
        for fn in re.findall(r'`([^`]+\.(?:ani|act))`',raw.decode('cp949','replace'),re.I):
            visit(posixpath.join(posixpath.dirname(path),fn))

    for root in ('monster','npc'):
        data = archive.read(f'{root}/{root}.lst').decode('cp949','replace')
        paths[root] = {int(i):root+'/'+v for i,v in re.findall(r'(\d+)\s+`([^`]+)`',data)}
    with (ROOT/'docs/pvf-script/items/consumables.tsv').open(encoding='utf-8') as f:
        for row in csv.DictReader(f,delimiter='\t'):
            if '[expiration date]' in row['其他声明']:
                continue
            for tag, root in [('[monster summons]','monster'),('[summon npc]','npc')]:
                if tag in row['其他声明']:
                    visit(paths[root][int(row['其他声明'].split(tag)[1].split()[0])])
    for name in ('dungeon-monsters','dungeon-summons','equipment-effect','equipment-object','dungeon','job','character-action','throw'):
        file = dest/(name+'-resources.json')
        if file.exists():
            images.difference_update(json.loads(file.read_bytes()).get('image_candidates',{}))
    assert 'sprite/map/npc/delilah.img' in images
    build(source,dest,images,'item-summon-resources.json',dict(sorted(scripts.items())),prefix='item_summon',refresh_manifest=True,string_tables=['npc.txt'])
    # 440926、4DA1A1 共用的 APC 头顶血蓝图集，独立于地图和人偶编号。
    build(source, dest, {'sprite/interface/apcgage.img'}, 'apc-gauge-resources.json', prefix='apc_gauge')
    print(len(images),len(scripts))


if __name__=='__main__':
    prepare()
