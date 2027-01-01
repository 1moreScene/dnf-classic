"""生成或核对发布所需的 IMG、所属清单、NPK 与正文摘要。只读项目安装目录。"""
from __future__ import annotations

import argparse
from collections import defaultdict
import csv
import hashlib
import io
import json
import re
from pathlib import Path
from typing import NamedTuple

from npk_img_probe import filename_key, read_index
from pvf_paths import ASCII_LOWER
from version_manifest import ROOT

CLIENT = ROOT / 'dnf-client'
TABLE = ROOT / 'docs/resources/client-img.tsv'
COLUMNS = ('IMG', '加载方式', '清单或源码', 'NPK', 'IMG SHA-256')
EQUIPMENT = {'avatar-equipment-runtime.json', 'equipment-runtime.json'}
ASSETS = 'crates/client/src/assets.rs'


class Image(NamedTuple):
    """一个虚拟路径可以在多个场景声明，内嵌补图与普通图集的命名空间分开。"""
    path: str
    mode: str
    owner: str
    package: str
    digest: str


def normalize(path):
    """与 assets::normalize 一致，只折叠 ASCII 大小写和斜杠。"""
    return path.replace('\\', '/').translate(ASCII_LOWER)


def sprite(path):
    """按 Assets::sprite_key 处理脚本和 Rust 传入的相对图名。"""
    path = normalize(path)
    return path if path.startswith('sprite/') else 'sprite/' + path


def sources(section):
    """只读正式源码目录，跳过测试文件和发行版未启用的诊断入口。"""
    for file in sorted((ROOT / 'crates' / section / 'src').rglob('*.rs')):
        relative = file.relative_to(ROOT)
        if file.stem.endswith(('test', 'tests')) or {'tests', 'diagnostics'}.intersection(relative.parts):
            continue
        yield relative.as_posix(), file.read_text('utf8')


def check_owners(rows):
    """对照客户端使用的清单名和循环挂载的职业组，识别只放在磁盘上的旧清单。"""
    owners = {r.owner for r in rows if r.mode != '内嵌'}
    names = set()
    for _, text in sources('client'):
        if '.json' not in text:
            continue
        code = '\n'.join(line.partition('//')[0] for line in text.splitlines())
        names.update(re.findall(r'"([\w-]+\.json)"', code))
        for group in re.findall(r'for\s+name\s+in\s+\[([^\]]+)\]\s*\{\s*'
                                r'\w+\.mount\(&format!\("\{name\}-resources\.json"', code):
            names.update(name + '-resources.json' for name in re.findall(r'"([\w-]+)"', group))
    if unused := owners - names:
        raise ValueError(f'客户端源码未发现图包清单引用，请检查挂载入口 {sorted(unused)}')
    missing = {n for n in names - owners if n.endswith('-resources.json') and n != 'audio-resources.json'}
    if missing:
        raise ValueError(f'客户端引用的资源清单未登记图包 {sorted(missing)}')


def expanded(template, text, pvf):
    """按 Rust 数据表和 MOB 声明展开现有格式串，无法展开时由调用方报告源文件位置。"""
    if '{job}' in template:
        jobs = re.search(r'let jobs\s*=\s*\[(.*?)\]', text, re.S)
        return [template.format(job=job) for job in re.findall(r'"(\w+)"', jobs[1])] if jobs else []
    if '{group}' in template:
        groups = re.findall(r'Self::\w+\s*=>\s*\(\s*"(\w+)"\s*,\s*&\[', text)
        return [template.format(group=g) for g in groups]
    if '{i:02}' in template:
        size = re.search(r'const FRAMES:\s*\[i32;\s*(\d+)\]', text)
        return [template.format(i=i) for i in range(int(size[1]))] if size else []
    if template == 'sprite/monster/common/m{:04}.img':
        # 511B0B、8817B7 取 [die effect] 的图集编号，标志最低位置位时改走其他表现。
        ids = set()
        registry = pvf.read('monster/monster.lst').decode('cp949')
        for name in re.findall(r'\d+\s+`([^`]+\.mob)`', registry, re.I):
            mob = pvf.read('monster/' + name)
            effect = re.search(rb'\[die effect\]\s+(-?\d+)\s+(\d+)\s+(-?\d+)', mob)
            if effect and int(effect[2]) and not int(effect[3]) & 1:
                ids.add(int(effect[2]))
        return [template.format(i) for i in sorted(ids)]
    return []


def rust_images(pvf):
    """记录正式源码中可直接定位的图名、格式串及文件行号，测试和离线诊断不作为入口。"""
    uses = defaultdict(set)
    for section in ('client', 'game', 'pvf', 'protocol', 'server'):
        for file, text in sources(section):
            if '.img' not in text.lower():
                continue
            for line, code in enumerate(text.splitlines(), 1):
                for literal in re.findall(r'"([^"\n]+\.img)"', code.partition('//')[0], re.I):
                    name = sprite(literal.replace('\\\\', '/'))
                    site = f'{file}:{line}'
                    values = expanded(name, text, pvf) if '{' in name else [name]
                    if not values:
                        raise ValueError(f'{site} 未核对动态 IMG 路径 {name}')
                    for path in values:
                        uses[path].add(site)
    return uses


def declarations(pack, lazy):
    """普通清单有带摘要的记录、路径列表和单图三种格式，按需读取只接受路径到摘要的映射。"""
    entries = pack.get('entries')
    if lazy:
        if not isinstance(entries, dict):
            raise ValueError(f"{pack['output']} 缺少装备 IMG 摘要表")
        yield from entries.items()
    elif entries is None and 'image' in pack:
        yield pack['image'], pack['image_sha256']
    elif isinstance(entries, list):
        for row in entries:
            if isinstance(row, str):
                yield row, None
            else:
                if not isinstance(row['sha256'], str):
                    raise ValueError(f"{pack['output']} 无效的 IMG 摘要")
                yield row['path'], row['sha256']
    else:
        raise ValueError(f"{pack['output']} 缺少 IMG 条目")


def entries(path, key, digest):
    """从同一份快照核对整包、目录和 IMG 正文。原包允许同名多条，保留原索引。"""
    raw = path.read_bytes()
    if digest is not None and hashlib.sha256(raw).hexdigest() != digest:
        raise ValueError(f'摘要不一致 {path}')
    for row in read_index(io.BytesIO(raw), len(raw), key):
        start = row['offset']
        body = memoryview(raw)[start:start + row['bytes']]
        yield normalize(row['path']), row['index'], hashlib.sha256(body).hexdigest()


def index(path, key, digest=None):
    """项目重封后的包不允许重名，以免目录或摘要字典覆盖前一个条目。"""
    actual = {}
    for name, _, body_hash in entries(path, key, digest):
        if name in actual or not name.endswith('.img'):
            raise ValueError(f'{path} 重复或非法 IMG {name}')
        actual[name] = body_hash
    if not actual:
        raise ValueError(f'{path} 空图包')
    return actual


def inspect_pack(root, key, owner, pack):
    """核实挂载目标及安装大小写，检测清单与真实目录任一侧漏项。"""
    output = pack['output']
    if not re.fullmatch(r'ImagePacks2/[^/\\:]+\.npk', output):
        raise ValueError(f'{owner} 无效图包路径 {output}')
    path = root / output
    if not path.resolve().is_relative_to(root.resolve()) or not path.is_file():
        raise ValueError(f'{owner} 缺少 {output}')
    actual = index(path, key, pack['sha256'])
    lazy = owner in EQUIPMENT
    declared = set()
    for name, digest in declarations(pack, lazy):
        name = normalize(name)
        if name in declared:
            raise ValueError(f'{owner} {output} 重复声明 {name}')
        declared.add(name)
        if name not in actual:
            raise ValueError(f'{owner} {output} 缺少 IMG {name}')
        if (lazy or 'image' in pack or digest is not None) and actual[name] != digest:
            raise ValueError(f'{owner} {output} IMG 摘要不一致 {name}')
        yield Image(name, '按需' if lazy else '挂载', owner, output, actual[name])
    if extra := actual.keys() - declared:
        raise ValueError(f'{owner} {output} 未声明 IMG {min(extra)}')


def check_manifest(owner, doc):
    """检查三个加载入口实际要求的字段，缺失字段会在读取 IMG 前阻断整个清单。"""
    if doc.get('schema_version') != 1:
        raise ValueError(f'{owner} 清单版本错误')
    if owner in EQUIPMENT:
        fields = {'missing_ani': dict, 'unresolved_images': dict}
    elif owner == 'ui-resources.json':
        fields = {'fonts': list, 'native_strings': dict}
    else:
        fields = {'files': list}
    for field, kind in fields.items():
        if not isinstance(doc.get(field), kind):
            raise ValueError(f'{owner} 无法挂载，缺少或无效的 {field}')


def validate_aliases(owner, aliases, paths):
    """与 PreparedManifest 一致，别名限本清单原始 IMG，不允许覆盖、重名或串联。"""
    if not isinstance(aliases, dict):
        raise ValueError(f'{owner} 图像别名应为映射')
    resolved = {}
    for name, target in aliases.items():
        if not isinstance(target, str) or sprite(target) not in paths:
            raise ValueError(f'{owner} 图像别名目标未挂载 {target}')
        key = sprite(name)
        if key in paths or key in resolved:
            raise ValueError(f'{owner} 图像别名冲突 {name}')
        resolved[key] = sprite(target)
    return resolved


def catalog(root, *, embedded=False):
    """枚举真实提供者。无清单的旧包、回归素材和内嵌补图均不能顶替游戏图集。"""
    key = filename_key(ROOT / 'raw-exe/DNF.exe')
    images = []
    mounted = {}
    lazy = set()
    candidates = set()
    files = {p.name for p in (root / 'ImagePacks2').glob('*.npk')}
    for file in sorted(root.glob('*.json')):
        doc = json.loads(file.read_bytes())
        if not isinstance(doc, dict):
            continue
        seen = lazy if file.name in EQUIPMENT else set()
        candidates.update(map(normalize, doc.get('image_candidates', ())))
        packages = [p for p in doc.get('packages', ()) if 'output' in p]
        if not packages:
            continue  # 声音清单使用 path。
        check_manifest(file.name, doc)
        for pack in packages:
            if not isinstance(pack.get('sha256'), str):
                raise ValueError(f"{file.name} 无图包摘要 {pack['output']}")
            if Path(pack['output']).name not in files:
                raise ValueError(f"{file.name} 缺少 {pack['output']}，请检查大小写")
            for row in inspect_pack(root, key, file.name, pack):
                if row.path in seen:
                    raise ValueError(f'{file.name} 重复挂载 IMG {row.path}')
                seen.add(row.path)
                prior = mounted.setdefault(row.path, row)
                if prior.digest != row.digest:
                    raise ValueError(f'{row.path} IMG 摘要冲突 {prior.owner} / {row.owner}')
                images.append(row)
        if 'image_aliases' in doc:
            validate_aliases(file.name, doc['image_aliases'], seen)
    if missing := candidates - mounted.keys():
        raise ValueError(f'清单候选中有 {len(missing)} 项未打包，首项 {min(missing)}')
    if embedded:
        source = (ROOT / ASSETS).read_text('utf8')
        for output in re.findall(r'include_bytes!\(\s*"[^"]*/dnf-client/([^"]+\.npk)"\s*\)', source):
            for name, digest in index(root / output, key).items():
                images.append(Image(name, '内嵌', ASSETS, output, digest))
    return sorted(images)


def baseline(table=TABLE):
    """工作区外的安装目录同样对照仓库中的完整清单，避免缺了 JSON 和 NPK 仍能通过。"""
    with table.open(encoding='utf8', newline='') as stream:
        reader = csv.reader(stream, delimiter='\t')
        if tuple(next(reader, ())) != COLUMNS:
            raise ValueError(f'IMG 清单表头错误 {table}')
        rows = [Image(*row) for row in reader]
    if not rows or len(rows) != len(set(rows)):
        raise ValueError(f'IMG 清单为空或有重复行 {table}')
    return rows


def check(rows, expected):
    """按场景保留重复路径，禁止跨清单借用另一份现存图通过发布验证。"""
    if rows == expected:
        return
    problems = []
    for kind, diff in [('缺少或更改', set(expected) - set(rows)), ('新增或更改', set(rows) - set(expected))]:
        if diff:
            first = min(diff)
            problems.append(f'{kind} {len(diff)} 条，首项 {first.path} {first.owner} {first.package}')
    raise ValueError('IMG 清单与发布基准不符\n' + '\n'.join(problems or ['行顺序不一致']))


def verify_images(root, *, embedded=False, expected=None):
    """构建目录另验编译时内嵌资源，安装目录只需要外部图包和清单。"""
    if expected is None:
        expected = baseline()
    required = [r for r in expected if embedded or r.mode != '内嵌']
    missing = sorted({r.owner for r in required if r.mode != '内嵌'} - {f.name for f in root.glob('*.json')})
    if missing:
        raise ValueError('\n'.join(f'缺少 {name}' for name in missing))
    rows = catalog(root, embedded=embedded)
    check(rows, required)
    return rows


def main():
    """仅显式更新工作区基准，常规校验和检查暂存目录均不得回写。"""
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument('--installed', type=Path, help='校验解包后的 dnf-client 目录')
    mode.add_argument('--write', action='store_true', help='重新生成仓库内的 IMG 清单')
    args = parser.parse_args()
    if args.write:
        rows = catalog(CLIENT, embedded=True)
        check_owners(rows)
        if TABLE.exists() and (missing := {r.owner for r in baseline()} - {r.owner for r in rows}):
            raise ValueError(f'整份图像清单消失，拒绝覆盖基准 {sorted(missing)}')
        with TABLE.open('w', encoding='utf8', newline='') as stream:
            writer = csv.writer(stream, delimiter='\t', lineterminator='\n')
            writer.writerow(COLUMNS)
            writer.writerows(rows)
    else:
        rows = verify_images(args.installed or CLIENT, embedded=args.installed is None)
    print(f'{len(rows)} 条 IMG，{len({r.path for r in rows})} 个虚拟路径，'
          f'{len({r.package for r in rows})} 个 NPK')


if __name__ == '__main__':
    main()
