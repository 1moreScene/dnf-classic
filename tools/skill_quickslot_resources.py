"""仅重打包 Citris 快捷栏绘制及六职业初始主动技能实际引用的 IMG。"""
import re
import sys

from character_resources import build
from ui_resources import ROOT, sha
from version_manifest import load_sources

sys.path.insert(0, str(ROOT / 'tests'))
from reference_pvf import Archive


def dependencies(archive):
    """按职业 LST、初始技能和 SKL 两个图标引用收集图片，Base 和扩展槽沿用已有包。"""
    scripts = {}
    images = {'sprite/interface/option/shortcut.img',
              'sprite/common/etc/cooltimeend.img'}

    def read(path):
        """同时记录原 PVF 的脚本正文摘要。"""
        raw = archive.read(path)
        scripts[path] = dict(path=path, sha256=sha(raw), bytes=len(raw))
        return raw.decode('cp949')

    def paths(path):
        """以数字索引关联两个职业表。"""
        return {int(k): v.replace('\\', '/').lower()
                for k, v in re.findall(r'(\d+)\s+`([^`]+)`', read(path))}

    characters = paths('character/character.lst')
    for job, listing in paths('skill/skilllist.lst').items():
        skills = paths('skill/' + listing)
        initial = read('character/' + characters[job]).split('[initial value]')[1]
        for index in re.findall(r'(\d+)\s+\d+', initial.split('[skill]')[1].split('[/skill]')[0]):
            source = read('skill/' + skills[int(index)])
            if re.search(r'\[type\]\s+`\[active\]`', source):
                icon = source.split('[icon]')[1].split()[:4]
                for key in (icon[0], icon[2]):
                    images.add('sprite/' + key.strip('`').replace('\\', '/').lower())
    return images, list(scripts.values())


if __name__ == '__main__':
    root = ROOT / 'dnf-client'
    images, scripts = dependencies(Archive.open(root / 'Script.pvf'))
    report = build(load_sources()['client'], root, images, 'skill-quickslot-resources.json',
                   scripts, prefix='skill_quickslot', refresh_manifest=True,
                   string_tables=['skill.txt'])
    print(len(report['packages']), sorted(images))
