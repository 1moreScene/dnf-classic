"""从原版 MAP 机关和 MOB 出发，补齐 ACT 派生的物件、发射器和动作资源。"""
import json
import posixpath
import re

from audio_resources import build
from audit_death_actions import placements
from dungeon_resources import collect_maps
from item_script_research import registry
from town_area_resources import Archive, ROOT, load_sources, parse, sha
from verify_client_resources import DUNGEON_IMAGES


def collect(root):
    """只展开脚本明确指向的编号和相对路径，按文件去重，支持动作文件之间的循环。"""
    archive = Archive.open(root / 'Script.pvf')
    tables = {kind: {r['id']: r['path'] for r in registry(archive, f'{kind}/{kind}.lst')}
              for kind in ('monster', 'passiveobject')}
    images, tags, scripts = set(), set(), {}

    def visit(path):
        """记录当前脚本的摘要并访问它的直接依赖。"""
        path = posixpath.normpath(path.lower().replace('\\', '/'))
        if path in scripts:
            return
        raw = archive.read(path)
        scripts[path] = sha(raw)
        if path.endswith('.ani'):
            for img in parse(raw)['image_paths']:
                name = img['text'].lower().replace('\\', '/')
                if name:
                    images.add(name if name.startswith('sprite/') else 'sprite/' + name)
            return
        text = raw.decode('cp949', 'replace')
        for name in re.findall(r'`([^`]*)`', text):
            if name.lower().endswith(('.act', '.ani', '.ptl', '.atk')):
                name = name.lower().replace('\\', '/')
                # 1064 的 [string data] 按 PVF 根目录声明，动作内部优先按当前目录解析。
                relative = posixpath.normpath(posixpath.join(posixpath.dirname(path), name))
                visit(relative if relative in archive.by_path else name)
        for label, kind in [('CREATE PASSIVEOBJECT', 'passiveobject'), ('SUMMON MONSTER', 'monster')]:
            for index in re.findall(r'\[' + label + r'\]\s*\[INDEX\]\s*(\d+)', text, re.I):
                visit(tables[kind][int(index)])
        for block in re.findall(r'(?mis)^\[(?:SOUND(?: PROBABILITY)?|hit wav|(?:attack|ambient|appear|damage|die) sound)\](.*?)(?=^\[|\Z)', text):
            tags.update(re.findall(r'`([A-Z_0-9]+)`', block))

    # 普通路线实际的 MAP 行。包含没有攻击框、通过换动作或粒子间接创建效果的机关。
    maps = {r['id']: r['path'] for r in registry(archive, 'map/map.lst')}
    for index in range(6801, 6807):
        for kind, number in placements(archive.read(maps[index]).decode('cp949')):
            visit(tables[kind][number])
    for name in (set(DUNGEON_IMAGES) | {'dungeon-devices', 'dungeon-entry'}) - {'dungeon-screaming-cave'}:
        data = json.loads((root / (name + '-resources.json')).read_bytes())
        for package in data['packages']:
            images.difference_update(e if isinstance(e, str) else e['path'] for e in package['entries'])
    # 同版登记的旧虫王仍由怪物资源校验器读取，只补它声明的声音，不将旧动作挂给 61143。
    old = archive.read(tables['monster'][1085])
    tags.update(name.decode('ascii') for name in re.findall(rb'`\[throw sound\]`\s+`([^`]+)`', old))
    return images, tags, scripts


def main():
    """复用按摘要命名的增量清单，不覆盖客户端原包。"""
    root = ROOT / 'dnf-client'
    source = load_sources()['client']
    images, tags, scripts = collect(root)
    print(len(scripts), sorted(images), sorted(tags))
    collect_maps(source, root, images, scripts, group='screaming-cave', refresh_manifest=True,
                 package_name='dungeon_screaming_cave_{sha256}')
    build(source, root, False, refresh_manifest=True, content_addressed=True,
          breakables=tags, breakable_group='screaming-cave')


if __name__ == '__main__':
    main()
