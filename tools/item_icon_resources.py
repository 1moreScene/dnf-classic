"""按原公共图标消费者选择边框与物品标记 IMG，不复制完整来源 NPK。"""
import json
import re
import sys
from character_resources import ROOT, build, load_sources

sys.path.insert(0, str(ROOT / 'tests'))
from reference_pvf import Archive
from test_pvf import TOKEN_RE, decode


def generate():
    """只重打包已注册物品引用的标记和 484B0D 的 AttachIcon，复用已挂载图像。"""
    output = ROOT / 'dnf-client'
    archive = Archive.open(output / 'Script.pvf')
    needed = {'sprite/item/attachicon.img'}
    for group in ('equipment', 'stackable'):
        for _, path in re.findall(r'(\d+)\s+`([^`]+)`', decode(archive.read(f'{group}/{group}.lst'))[1]):
            text = decode(archive.read(group + '/' + path.lower().replace('\\', '/')))[1]
            tokens = [m.group() for m in TOKEN_RE.finditer(text) if m.lastgroup in ('tag', 'quoted', 'atom')]
            for i, tag in enumerate(tokens):
                if tag.lower() == '[icon mark]':
                    path = tokens[i + 1].strip('`').lower().replace('\\', '/')
                    needed.add(path if path.startswith('sprite/') else 'sprite/' + path)
    for name in ('avatar-equipment-runtime', 'game-ui-resources', 'ui-resources', 'item-info-resources'):
        for package in json.loads((output / (name + '.json')).read_bytes())['packages']:
            for entry in package['entries']:
                needed.discard((entry if isinstance(entry, str) else entry['path']).lower())
    report = build(load_sources()['client'], output, needed, 'item-icon-resources.json',
                   prefix='item_icon', refresh_manifest=True)
    print(json.dumps(dict(images=len(needed), packages=len(report['packages']))))


if __name__ == '__main__':
    generate()
