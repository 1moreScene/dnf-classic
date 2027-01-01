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
        # 4408B6 登记 60 号图集，A04740 取其 0..10 帧绘制可强化袖珍罐。
        'danjin_gambling_window', 'newwindowui/titleaccessory')}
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


def avatar_ability_resources(root, refresh_manifest=False):
    """9EAC78 / 9EAC8E 从商城包读取属性窗内衬和单件行底图。"""
    return build(load_sources()['client'], root, {
        'sprite/interface/cashshop/cs_setavataedit.img',
        'sprite/interface/cashshop/cs_buywindow.img',
    }, 'avatar-ability-resources.json', [], prefix='avatar_ability', refresh_manifest=refresh_manifest)


def main() -> None:
    """使用技能重打包并保存来源摘要；不覆盖原客户端或完整 PVF。"""
    root = ROOT / 'dnf-client'
    images, scripts = dependencies(root)
    report = build(load_sources()['client'], root, images, 'game-ui-resources.json', scripts,
                   prefix='game_ui', refresh_manifest=True, extend_packages=True)
    current = build(load_sources()['client'], root, {
        'sprite/interface/newwindowui/profile.img',
        'sprite/interface/newwindowui/profile_icon.img',
        'sprite/interface/exskillquickslot.img',
    }, 'game-ui-profile-resources.json', [], prefix='game_ui_profile')
    (ROOT / 'docs/resources/game-ui-assets.json').write_text(
        json.dumps(dict(main=report, profile=current), ensure_ascii=False, indent=2) + '\n', encoding='utf-8')
    ability = avatar_ability_resources(root)
    print(json.dumps(dict(images=len(images)+5, packages=sum(len(r['packages']) for r in (report, current, ability)))))


if __name__ == '__main__':
    main()
