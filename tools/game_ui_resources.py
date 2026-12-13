"""按 EXE 的 HUD、物品栏和个人信息消费者重打包所需 IMG。"""
from __future__ import annotations

import json
import re
import sys
from pathlib import Path

from character_resources import build
from ui_resources import ROOT, sha
from version_manifest import load_sources

sys.path.insert(0, str(ROOT / 'tests'))
from reference_pvf import Archive


def dependencies(root: Path) -> tuple[set, list]:
    """只收集已核实构造和绘制引用以及当前默认装备的图标，不按目录全量复制。"""
    images = {'sprite/interface/' + name + '.img' for name in (
        'mainhud', 'iteminventorywindow', 'newiteminventory', 'statuswindow', 'statusillust',
        'newwindowui/titleaccessory')}
    archive = Archive.open(root / 'Script.pvf')
    listing = archive.read('equipment/equipment.lst')
    paths = {int(number): path.replace('\\', '/').lower() for number, path in
             re.findall(r'(\d+)\s+`([^`]+)`', listing.decode('utf-8-sig'))}
    scripts = [dict(path='equipment/equipment.lst', sha256=sha(listing), bytes=len(listing))]
    for item in (39400, 40600, 41000, 41800, 42200, 27000):
        path = 'equipment/' + paths[item]
        body = archive.read(path)
        match = re.search(r'\[icon\]\s+`([^`]+)`\s+(\d+)', body.decode('cp949'))
        if not match:
            raise ValueError(f'equipment icon missing: {path}')
        images.add('sprite/' + match[1].replace('\\', '/').lower())
        scripts.append(dict(path=path, sha256=sha(body), bytes=len(body)))
    return images, scripts


def main() -> None:
    """使用技能重打包并保存来源摘要；不覆盖原客户端或完整 PVF。"""
    root = ROOT / 'dnf-client'
    images, scripts = dependencies(root)
    report = build(load_sources()['client'], root, images, 'game-ui-resources.json', scripts, prefix='game_ui')
    current = build(load_sources()['client'], root, {
        'sprite/interface/newwindowui/profile.img',
        'sprite/interface/newwindowui/profile_icon.img',
        'sprite/interface/exskillquickslot.img',
    }, 'game-ui-profile-resources.json', [], prefix='game_ui_profile')
    (ROOT / 'docs/resources/game-ui-assets.json').write_text(
        json.dumps(dict(main=report, profile=current), ensure_ascii=False, indent=2) + '\n', encoding='utf-8')
    print(json.dumps(dict(images=len(images)+3, packages=len(report['packages'])+len(current['packages']))))


if __name__ == '__main__':
    main()
