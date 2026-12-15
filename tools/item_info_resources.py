"""按 EQU、STK 注册表补齐物品图标与中文词条，复用已挂载的 IMG。"""
import json
import os
import re
from pathlib import Path
import sys
from character_resources import ROOT, build, load_sources, filename_key, read_index

sys.path.insert(0, str(ROOT / 'tests'))
from reference_npk import parse_img, resolve
from reference_pvf import Archive
from test_pvf import TOKEN_RE, decode


def generate(client, output):
    """只重打包源客户端存在而当前物品栏缺少的图标，保留缺图物品编号供复查。"""
    archive = Archive.open(output / 'Script.pvf')
    icons = {}
    for group in ('equipment', 'stackable'):
        listing = decode(archive.read(f'{group}/{group}.lst'))[1]
        for item, name in re.findall(r'(\d+)\s+`([^`]+)`', listing):
            body = decode(archive.read(group + '/' + name.lower().replace('\\', '/')))[1]
            fields = [m.group() for m in TOKEN_RE.finditer(body)
                      if m.lastgroup in ('quoted', 'tag', 'atom')]
            for i, tag in enumerate(fields):
                if tag.lower() == '[icon]':
                    path = fields[i + 1].strip('`').lower().replace('\\', '/')
                    icons.setdefault('sprite/' + path, {}).setdefault(int(fields[i + 2]), []).append(int(item))
                    break
    needed = set(icons)
    for name in ('avatar-equipment-runtime', 'game-ui-resources', 'ui-resources'):
        data = json.loads((output / (name + '.json')).read_text('utf8'))
        for pack in data['packages']:
            for entry in pack['entries']:
                needed.discard((entry if isinstance(entry, str) else entry['path']).lower())
    key = filename_key(ROOT / 'raw-exe/DNF.exe')
    available = {}
    # 与公共打包器使用相同的文件枚举顺序，在实际选中的 IMG 检查所有引用帧。
    for source in os.scandir(client / 'ImagePacks2'):
        pack = Path(source.path)
        if not source.is_file() or pack.suffix.lower() != '.npk':
            continue
        with pack.open('rb') as stream:
            for entry in read_index(stream, pack.stat().st_size, key):
                name = entry['path'].lower()
                if name in icons:
                    available[name] = (pack, entry)
    missing = {}
    for name, frames in sorted(icons.items()):
        if name not in available:
            missing[name] = sorted(item for ids in frames.values() for item in ids)
            continue
        pack, entry = available[name]
        with pack.open('rb') as stream:
            stream.seek(entry['offset'])
            image = parse_img(stream.read(entry['bytes']))
        for frame, ids in sorted(frames.items()):
            if not 0 <= frame < len(image['frames']):
                missing[f'{name}#{frame}'] = sorted(ids)
            else:
                resolve(image, frame)
    report = build(client, output, needed & available.keys(), 'item-info-resources.json',
                   scripts={'missing_icons': missing}, prefix='item_info',
                   refresh_manifest=True, string_tables=['equipment.txt', 'stackable.txt', 'creature.txt'])
    print(len(icons), len(report['image_candidates']), missing)


if __name__ == '__main__':
    generate(load_sources()['client'], ROOT / 'dnf-client')
