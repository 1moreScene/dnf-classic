"""独立复查怪物脚本引用。证据表不参与脚本编译、资源选择或游戏运行。"""
from collections import defaultdict
from pathlib import PurePosixPath
import json
import re

from audit_death_actions import relative
from town_area_resources import Archive, ROOT, load_sources


def missing_references(pvf, scripts):
    """逐行记录缺失引用，保留重复槽位。其他目录的同名文件只用于统计。"""
    references = defaultdict(list)
    for owner in sorted(scripts):
        if owner.endswith('.ani'):
            continue
        text = pvf.read(owner).decode('cp949', 'replace')
        for match in re.finditer(r'`([^`]+\.(?:act|ptl|ani|atk))`', text, re.I):
            name = match[1]
            path = relative(owner, name)
            if path in pvf.by_path or name.replace('\\', '/').lower() in pvf.by_path:
                continue
            line = text.count('\n', 0, match.start()) + 1
            references[path].append((owner, line, name))
    names = defaultdict(list)
    for path in pvf.by_path:
        names[path.rsplit('/', 1)[-1]].append(path)
    yield '缺失路径\t声明文件\t行号\t原始字符串\t分类\t其他目录同名数量'
    for path, rows in sorted(references.items()):
        count = len(names[PurePosixPath(path).name])
        reason = '仅其他目录同名' if count else '全库无同名'
        for owner, line, name in rows:
            yield f'{path}\t{owner}\t{line}\t{name}\t{reason}\t{count}'


def report():
    """以打包脚本范围为检查起点，正文和完整目录取自 Citris-60 原档。"""
    source = load_sources()['client'] / 'Script.pvf'
    manifest = ROOT / 'dnf-client/dungeon-monster-objects-resources.json'
    scripts = json.loads(manifest.read_bytes())['scripts']
    return '\n'.join(missing_references(Archive.open(source), scripts)) + '\n'


if __name__ == '__main__':
    print(report(), end='')
