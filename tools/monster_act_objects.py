"""按 9310 领主的 MOB、攻击 ACT 和子物件依赖增量收集图集。"""
import json
import re

from audit_death_actions import COMMAND, placements, registry, relative
from death_action_resources import SHARED
from dungeon_resources import collect_maps
from town_area_resources import Archive, ROOT, load_sources, parse, sha


def collect(refresh_manifest=False):
    """沿原脚本递归解析动作用到的 PTL、物件与附层，跳过战斗场景已挂载的图集。"""
    client = load_sources()['client']
    root = ROOT / 'dnf-client'
    pvf = Archive.open(client / 'Script.pvf')
    catalogs = {kind: registry(pvf, kind) for kind in ('map', 'monster', 'passiveobject')}
    rooms = [catalogs['map'][9310]]
    todo = [catalogs[kind][n] for room in rooms
            for kind, n in placements(pvf.read(room).decode('cp949')) if kind == 'monster']
    monsters = sorted(set(todo))
    images, scripts = set(), {}
    while todo:
        owner = todo.pop()
        if owner in scripts:
            continue
        raw = pvf.read(owner)
        scripts[owner] = sha(raw)
        if owner.endswith('.ani'):
            for field in parse(raw)['image_paths']:
                name = field['text'].lower().replace('\\', '/')
                if name:
                    images.add('sprite/' + name.removeprefix('sprite/'))
            continue
        text = raw.decode('cp949')
        for name in re.findall(r"`([^`]+\.(?:act|ptl|ani|atk))`", text, re.I):
            todo.append(relative(owner, name))
        for command, index in COMMAND.findall(text):
            if command.upper() == 'CREATE PASSIVEOBJECT':
                todo.append(catalogs['passiveobject'][int(index)])
    for group in (*SHARED, 'equipment-apc', 'passive-special', 'dungeon-monster-attacks'):
        images.difference_update(json.loads((root / f'{group}-resources.json').read_bytes())['image_candidates'])
    collect_maps(client, root, images, scripts, 'monster-objects', refresh_manifest, package_name='dungeon_monster_objects')
    # 战斗侧只给已打包的 MOB 装载完整的 ACT 物件依赖，避免把未打包的动作槽加入 AI 候选。
    catalog = ROOT / 'crates/game/src/dungeon/battle/monster_act_objects.txt'
    catalog.write_text(''.join(path + '\n' for path in monsters), encoding='utf-8')
    print(len(scripts), '份脚本，新增', len(images), '份图集')


if __name__ == '__main__':
    collect()
