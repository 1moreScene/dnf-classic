"""按 CNDisguiseStackable 实际目标重封城镇 COS 的主动画和变身烟雾。"""
import argparse
import hashlib
import json
import re

from audit_death_actions import registry, relative
from audit_underfoot import Archive, ROOT, parse, strings
from consumable_research import declarations, registry as item_rows
from dungeon_resources import collect_maps
from version_manifest import load_sources

CLOUD = 'character/mage/effect/animation/warpcloud.ani'


def collect(pvf):
    """514DF0、514BB0 先取直接动作，只有缺失时才解引用 ACT 的 BASE ANI。"""
    paths = {kind: registry(pvf, kind) for kind in ('npc', 'monster')}
    labels = strings('stackable')
    scripts, images, rows = {}, set(), []

    def read(path):
        """登记实际读取的脚本摘要，供项目归档核对。"""
        body = pvf.read(path)
        scripts[path] = hashlib.sha256(body).hexdigest()
        return body

    def motion(owner, fields, state):
        """NPC 只读取场景动画，不展开商店、技能、对白。"""
        if state == 'npc':
            return relative(owner, fields['[field animation]'][0])
        direct = fields.get(f'[{state} motion]', [''])[0]
        if direct:
            return relative(owner, direct)
        act = relative(owner, fields[f'[{state} action]'][0])
        ani = re.search(rb'\[BASE ANI\]\s*`([^`]+)`', read(act), re.I)
        return relative(act, ani[1].decode('cp949'))

    animations = {CLOUD}
    for entry in item_rows(pvf, 'stackable/stackable.lst'):
        path = entry['path']
        if b'`[disguise]`' not in pvf.read(path):
            continue
        fields = declarations(read(path))
        assert fields['[stackable type]'][0] == '[disguise]'
        kind, = fields['[string data]']
        target, seconds = map(int, fields['[int data]'])
        owner = paths[kind][target]
        source = declarations(read(owner))
        states = ('npc',) if kind == 'npc' else ('waiting', 'move')
        motions = [motion(owner, source, state) for state in states]
        animations.update(motions)
        name = labels[fields['[name]'][0].split('::')[1].rstrip('>')]
        rows.append(dict(item=entry['id'], name=name, path=path, kind=kind, target=target,
                         seconds=seconds, cooldown=int(fields.get('[cool time]', [0])[0]), owner=owner, motions=motions))
    for path in sorted(animations):
        for ref in parse(read(path))['image_paths']:
            name = ref['text'].replace('\\', '/').lower()
            if name:
                images.add(name if name.startswith('sprite/') else 'sprite/' + name)
    return sorted(rows, key=lambda row: row['item']), scripts, images


def prepare(check):
    """只选择本版已登记物品用到的图像，源包只读。"""
    client = load_sources()['client']
    output = ROOT / 'dnf-client'
    rows, scripts, images = collect(Archive.open(client / 'Script.pvf'))
    assert (rows, scripts, images) == collect(Archive.open(output / 'Script.pvf'))
    manifest = 'town-disguise-resources.json'
    if check:
        assert (output / manifest).is_file()
        assert (output / 'ImagePacks2/town_disguise.npk').is_file()
    from audio_resources import build
    sound = build(client, output, check, breakables={'HWANSU_OUT'}, breakable_group='town-disguise')
    assert not sound.get('missing_roots')
    collect_maps(client, output, images, scripts, package_name='town_disguise', manifest_name=manifest)
    report = ROOT / 'docs/pvf-script/evidence/disguise.json'
    data = json.dumps(rows, indent=2, ensure_ascii=False) + '\n'
    if check:
        assert report.read_text(encoding='utf8') == data
    else:
        report.write_text(data, encoding='utf8')
    print(len(rows), '件道具', len(images), '份图集', len(scripts), '份脚本')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true')
    prepare(parser.parse_args().check)
