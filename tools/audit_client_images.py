"""对照 Citris-60 图包、Rust 字符串、PVF 路径表和装备变化，列出 IMG 使用者及待核对的声明。"""
from __future__ import annotations

import argparse
import csv
import json
import re
import sys
from collections import Counter, defaultdict
from pathlib import Path

from client_images import CLIENT, ROOT, entries, normalize, rust_images, sprite, validate_aliases, verify_images
from npk_img_probe import filename_key
from npk_source_state import source_state
from version_manifest import load_sources, sha256

sys.path.insert(0, str(ROOT / 'tests'))
from avatar_resources import dependencies
from reference_ani import parse
from reference_pvf import Archive
from test_pvf import decode


def original_images(client):
    """只信任本版来源清单和已记录的维护版本。同名源图保留各包的独立摘要。"""
    key = filename_key(ROOT / 'raw-exe/DNF.exe')
    images = defaultdict(dict)
    state = source_state()
    known = {p: r for p, r in state['current'].items() if p.startswith('ImagePacks2/')}
    files = {p.relative_to(client).as_posix() for p in (client / 'ImagePacks2').iterdir()
             if p.suffix.lower() == '.npk'}
    if files != known.keys():
        raise ValueError(f'Citris-60 图包目录变化 {sorted(files ^ known.keys())}')
    for path, data in sorted(known.items()):
        original = state['originals'][path]
        if data != original and sha256(client / path) == original['sha256']:
            data = original
        for name, number, digest in entries(client / path, key, data['sha256']):
            if name.endswith('.img'):
                images[name][f'{Path(path).name}#{number}'] = digest
    return images


def declarations(root, rows):
    """兼容脚本名到摘要、记录数组和路径数组三种清单，单列已登记的装备缺口。"""
    scripts, absent, aliases = defaultdict(set), set(), {}
    for file in sorted(root.glob('*.json')):
        doc = json.loads(file.read_bytes())
        if not isinstance(doc, dict):
            continue
        for row in doc.get('scripts', ()):
            name = row if isinstance(row, str) else row.get('path', '')
            if '/' in name:
                scripts[normalize(name)].add(file.name)
        absent.update(map(normalize, doc.get('unresolved_images', ())))
        if 'image_aliases' in doc:
            names = {r.path for r in rows if r.owner == file.name}
            aliases.update(validate_aliases(file.name, doc['image_aliases'], names))
    return scripts, absent, aliases


def pvf_images(archive, uses, exceptions):
    """二进制 ANI 只读 IMG 表。文本跳过注释，单列空条目、文本 ANI、未解析的二进制文件。"""
    tokens = re.compile(r'//[^\n]*|/\*.*?\*/|`([^`]*)`|([\w./\\%\-]+\.img)\b', re.I | re.S)
    for path in archive.by_path:
        raw = archive.read(path)
        if path.endswith('.ani'):
            try:
                rows = parse(raw, image_table_only=True)['image_paths']
            except ValueError as error:
                exceptions[path] = (decode(raw)[0], str(error))
            else:
                for row in rows:
                    if row['text']:
                        uses[sprite(row['text'])].add(path)
                    elif row['text'] is None:
                        exceptions[path] = ('undecodable_path', 'ANI 路径无法解码')
                continue
        if b'.img' not in raw.lower() and not raw.startswith((b'\xff\xfe', b'\xfe\xff')):
            continue
        kind, text = decode(raw)
        if text is None:
            exceptions[path] = (kind, '未按脚本文本读取')
            continue
        for match in tokens.finditer(text):
            value = match[1] or match[2]
            if value and normalize(value).endswith('.img'):
                uses[sprite(value)].add(path)


def references(name, rust, uses, scripts, avatar, equipment):
    """一行记录一处使用者，避免共享图集的数千个道具编号或脚本名挤在同一个单元格。"""
    for site in sorted(rust.get(name, ())):
        yield 'Rust', site, ''
    for path in sorted(uses.get(name, ())):
        yield 'PVF', path, ','.join(sorted(scripts.get(path, ())))
    for kind, items in [('装扮', avatar), ('普通装备', equipment)]:
        for number in sorted(items.get(name, ())):
            yield kind, number, ''


def write_candidates(out, candidates, source, uses, scripts):
    """单列原包有图的候选路径，优先展示已登记脚本。保留全部使用者以便继续查实际入口。"""
    with (out / 'candidates.tsv').open('w', encoding='utf8', newline='') as stream:
        writer = csv.writer(stream, delimiter='\t', lineterminator='\n')
        writer.writerow(('IMG', '登记该脚本的清单', '已登记脚本', '全部引用脚本数', '全部引用脚本', 'Citris-60 来源包及条目'))
        for name in sorted(candidates, key=lambda n: (uses[n].isdisjoint(scripts), n)):
            linked = uses[name] & scripts.keys()
            owners = {owner for site in linked for owner in scripts[site]}
            writer.writerow((name, ','.join(sorted(owners)), ','.join(sorted(linked)), len(uses[name]),
                             ','.join(sorted(uses[name])), ','.join(sorted(source[name]))))


def write_report(out, root):
    """枚举来源与消费者的并集，PVF 字面引用和装备变化分别记录，保留无法断定可达性的行。"""
    rows = verify_images(root, embedded=root.resolve() == CLIENT.resolve())
    installed = {r.path: r.digest for r in rows if r.mode != '内嵌'}
    source = original_images(load_sources()['client'])
    pvf = Archive.open(root / 'Script.pvf')
    scripts, absent, aliases = declarations(root, rows)
    rust = rust_images(pvf)
    uses, exceptions = defaultdict(set), {}
    # ChannelScript.pvf 是独立的频道表，只有 Script.pvf 是含资源路径的脚本归档。
    pvf_images(pvf, uses, exceptions)
    avatar = dependencies(pvf)[0]
    equipment = dependencies(pvf, ordinary=True)[0]
    missing = (avatar.keys() | equipment.keys()) - installed.keys()
    failures = sorted((missing ^ absent) | (missing & source.keys()) | (rust.keys() - installed.keys()))
    counts, linked, candidates = Counter(), Counter(), []
    out.mkdir(parents=True, exist_ok=True)
    with (out / 'references.tsv').open('w', encoding='utf8', newline='') as stream:
        writer = csv.writer(stream, delimiter='\t', lineterminator='\n')
        writer.writerow(('IMG', '核对结果', 'Citris-60 来源包及条目', '引用类型', '位置或编号', '登记该脚本的清单'))
        for name in sorted(installed.keys() | rust.keys() | uses.keys() | avatar.keys() | equipment.keys()):
            originals = source.get(name, {})
            registered = uses.get(name, set()) & scripts.keys()
            if name in installed:
                status = '原图一致'
                if not originals:
                    status = '来源无此路径'
                elif installed[name] not in originals.values():
                    status = '正文与来源不同'
                    failures.append(name)
            elif name in aliases:
                # 仍保留 PVF 的原始拼写，来源包索引按真实路径查找，别名不增加打包图集数。
                status = '已登记别名'
                target = aliases[name]
                originals = source.get(target, {})
                if target not in installed or installed[target] not in originals.values():
                    failures.append(name)
            elif '%' in name:
                status = '变化模板'
            elif not name.endswith('.img'):
                status = '异常路径'
            elif originals:
                status = '来源有图，未打包'
                candidates.append(name)
                if any(p.endswith('.ani') for p in registered):
                    failures.append(name)
            else:
                status = '来源也缺图'
            counts[status] += 1
            if registered:
                linked[status] += 1
            key = (name, status, ','.join(sorted(originals)))
            sites = references(name, rust, uses, scripts, avatar, equipment)
            first = next(sites, ('仅见图包清单', '', ''))
            writer.writerow((*key, *first))
            for site in sites:
                writer.writerow((*key, *site))
    write_candidates(out, candidates, source, uses, scripts)
    report = dict(archive_sha256=sha256(root / 'Script.pvf'),
                  entries=len(pvf.by_path), installed=len(installed),
                  source=len(source), rust=len(rust), pvf=len(uses), avatar=len(avatar),
                  equipment=len(equipment), unresolved=len(missing), counts=counts,
                  registered_scripts=len(scripts), registered_references=linked,
                  exceptions=exceptions, failures=failures)
    (out / 'summary.json').write_text(json.dumps(report, ensure_ascii=False, indent=2,
                                                 sort_keys=True) + '\n', 'utf8')
    print(json.dumps({k: v for k, v in report.items() if k != 'exceptions'}, ensure_ascii=False))
    if failures:
        raise ValueError(f'需核对 {len(failures)} 个 IMG 的引用或正文，见 {out}')


def main():
    """深度审查需要本机 Citris-60。常规打包只用 client_images 及仓库基准。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--root', type=Path, default=CLIENT)
    parser.add_argument('--out', type=Path, default=ROOT / 'artifacts/img-audit')
    args = parser.parse_args()
    write_report(args.out, args.root)


if __name__ == '__main__':
    main()
