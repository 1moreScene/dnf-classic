"""将怪物与 APC 的逐项审计合为可移机的清单。换机校验只读取 Git 中的表和已重建的清单。"""
import argparse
from collections import Counter, defaultdict
import csv
import io
import json
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[1]
AUDIT = ROOT / 'artifacts/monster-audio'
TABLE = ROOT / 'docs/resources/rebuild/monster-apc.tsv'
DATABASE = ROOT / 'crates/client/src/audio/database.rs'
FIELDS = ('状态', '类别', '怪物ID', 'APC编号', '根标签', '原始引用或分支', '声音文件', '原包', '挂载包', '依据')
SOUND = '声音'
READY = ('已补齐', '已挂载')


def records(file):
    """不修剪原版音效 ID 的空白字符。"""
    with file.open(encoding='utf-8-sig', newline='') as stream:
        yield from csv.DictReader(stream, delimiter='\t')


def ids(values):
    """按登记编号排序并保留同一资源的全部使用方。"""
    return ','.join(sorted(set(values) - {''}, key=int))


def owners(audit):
    """合并共享脚本、构造器、原生回调和 APC 资源的登记编号。"""
    mobs, apcs = defaultdict(set), defaultdict(set)
    for name, tag, key, target in (
        ('script-sounds', '声音', '登记ID', mobs),
        ('callbacks', '声音标签', '登记ID', mobs),
        ('soundflow/native', 'tag', 'id', mobs),
        ('soundflow/constructor-status', 'tag', 'id', mobs),
        ('soundflow/ani-status', 'tag', 'id', mobs),
        ('speech/status', '声音标签', 'ID', mobs),
        ('apc/sounds', 'tag', 'template_ids', apcs),
    ):
        for row in records(audit / (name + '.tsv')):
            for item in row[tag].split(','):
                target[item].update(row[key].split(','))
    return mobs, apcs


def dependencies(audit):
    """合并 PVF 缺文件和缺编号，残缺声明与尚未核实的触发条件单列。"""
    for name, field, category in (('script-speech', '词条', '台词帧'), ('script-sounds', '声音', '声音帧')):
        for row in records(audit / (name + '.tsv')):
            if row['帧检查']:
                note = f"{row['脚本']} 第{row['帧']}帧 {row['帧检查']}"
                yield '原档帧待核实', category, row['登记ID'], '', '', row[field], '', '', '', note
    for row in records(audit / 'speech/status.tsv'):
        if row['处理'] != '已接入':
            note = f"{row['地址']} {row['事件']} {row['验证']}"
            yield row['处理'], '怪物台词', row['ID'], '', '', row['词条'], '', '', '', note
    seen = set()
    for row in records(audit / 'dependencies.tsv'):
        value, file = row['说明'], row['脚本']
        seen.add((file, value))
        status = '原档声明异常' if '残缺' in value or 'rejected' in value else '原档缺引用'
        yield status, '怪物依赖', row['登记ID'], '', '', value, '', '', '', file
    for row in records(ROOT / 'docs/pvf-script/evidence/monster-missing-assets.tsv'):
        file, scope, value = row['声明文件'], row['原始目录'], row['引用值']
        item = value if scope == 'ImagePacks2' else f'{scope}/{value}'
        if (file, item) not in seen:
            yield '原档缺引用', scope, '', '', '', item, '', '', '', file
    for row in records(audit / 'apc/speech.tsv'):
        if not row['issues']:
            continue
        issue = row['issues'].split('|')[0]
        if issue == '事件及动作 AI 未见返回':
            issue = '未见候选'
        desc = f"{row['file']}:{row['line']} {row['event']} 概率={row['probability'] or '缺'}"
        if row['selector']:
            desc += f" 选择={row['selector']} 键={row['key_index']}"
        yield issue, 'APC台词', '', row['id'], '', row['reference'], '', '', '', desc
    templates = {r['id']: r for r in records(audit / 'apc/templates.tsv')}
    summary = json.loads((audit / 'apc/summary.json').read_bytes())
    for key, paths in summary['missing_ai'].items():
        for path in paths:
            yield '原档缺引用', 'APC依赖', '', key, '', path, '', '', '', templates[key]['file']
    for path in summary['missing_keys']:
        keys = [k for k, r in templates.items() if int(r['absent_key']) and path.startswith(str(Path(r['file']).parent.as_posix()) + '/')]
        if not keys:
            raise ValueError(f'缺少 KEY 使用方 {path}')
        yield '原档缺引用', 'APC依赖', '', ids(keys), '', path, '', '', '', ','.join(templates[k]['file'] for k in keys)
    for path, keys in summary['missing_paths'].items():
        yield '原档缺引用', 'APC依赖', '', ids(map(str, keys)), '', path, '', '', '', ','.join(templates[str(k)]['file'] for k in keys)


def render(audit):
    """按原 XML 分支保留同根的已恢复与缺失项，禁止把项目漏包更新为原档例外。"""
    mobs, apcs = owners(audit)
    rows = list(dependencies(audit))
    plan = json.loads((TABLE.parent / 'manifests.json').read_bytes())['monster-apc-audio.json']
    repaired = set(plan['roots'])
    sites = {r['声音标签']: r['代码位置'] for r in records(audit / 'runtime-sounds.tsv')}
    for r in records(audit / 'audio-branches.tsv'):
        tag, status = r['根标签'], r['分支状态']
        if status == '完整':
            status = READY[0] if tag in repaired or r['挂载包'].startswith('SoundPacks/monster-apc_') else READY[1]
        elif status not in ('原XML缺标签', '原包缺文件'):
            raise ValueError(f'请先处理 {tag!r} {status}')
        source = r['来源']
        if tag in sites and (status not in READY or not (mobs[tag] or apcs[tag])):
            source += ' ' + sites[tag]
        rows.append((status, SOUND, ids(mobs[tag]), ids(apcs[tag]), tag, r['路径'],
                     r['声音文件'], r['原包'], r['挂载包'], source))
    stream = io.StringIO()
    writer = csv.writer(stream, delimiter='\t', lineterminator='\n')
    writer.writerow(FIELDS)
    writer.writerows(sorted(rows, key=lambda r: (r[0] in READY, r[0], r[1], r[4], r[5], r[2:])))
    return stream.getvalue()


def mounted_names():
    """与数据库加载顺序保持一致，漏挂清单不能靠安装目录中的孤立 JSON 通过。"""
    code = DATABASE.read_text(encoding='utf-8').split('pub(super) fn load(')[1].split('] {')[0]
    result = re.findall(r'"([\w-]*audio[\w-]*\.json)"', code)
    if not result or result[0] != 'audio-resources.json' or len(result) != len(set(result)):
        raise ValueError('需核对声音数据库清单加载方法')
    return result


def validate(root, errors, table=TABLE):
    """对实际挂载的包逐条校验根和子项。原包缺失仅对该叶生效，不豁免同组其他声音。"""
    from audio_resources import registered_tags
    if not (root / 'audio.xml').is_file():
        errors.append('怪物与 APC 缺少 audio.xml')
        return
    db = registered_tags((root / 'audio.xml').read_bytes())
    tags, packages, overrides = set(), {}, {}
    for name in mounted_names():
        if not (root / name).is_file():
            errors.append(f'声音数据库缺少 {name}')
            continue
        data = json.loads((root / name).read_bytes())
        tags.update(data['tags'])
        overrides.update(data.get('sample_overrides', {}))
        for pack in data['packages']:
            packages.update(dict.fromkeys(pack['entries'], pack['path']))
    expected = Counter()
    for r in records(table):
        if r['类别'] != SOUND:
            continue
        tag, chain, status = r['根标签'], tuple(r['原始引用或分支'].split(' → ')), r['状态']
        expected[chain] += 1
        path = r['声音文件']
        valid = chain[0] == tag
        if status == '原XML缺标签':
            valid &= chain[-1] not in db and not path
        elif status in READY or status == '原包缺文件':
            leaf = db.get(chain[-1])
            valid &= leaf is not None and leaf.get('FILE', '').lower().replace('\\', '/') == path
            mounted = packages.get(overrides.get(path, path))
            if status in READY:
                valid &= bool(mounted) and mounted == r['挂载包'] and tags.issuperset(chain)
            else:
                valid &= not mounted
        else:
            valid = False
        if not valid:
            errors.append(f"怪物与 APC 清单不符 {r['原始引用或分支']!r} {path} {r['挂载包']}")

    def branches(chain):
        """展开原始组，含同一个 ITEM 出现多次的情况。"""
        tag = chain[-1]
        if tag in chain[:-1]:
            raise ValueError(f'声音循环 {chain}')
        node = db.get(tag)
        if node is not None and node.tag in ('RANDOM', 'GROUP'):
            for child in node:
                yield from branches((*chain, child.attrib['TAG']))
        else:
            yield chain

    actual = Counter(c for tag in {k[0] for k in expected} for c in branches((tag,)))
    if not expected or actual != expected:
        errors.append(f'怪物与 APC 声音分支不一致 {actual - expected} {expected - actual}')


def main():
    """完整审计后显式重生成，默认只检查清单与当前安装。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--write', action='store_true', help='使用最新全量审计更新清单')
    parser.add_argument('--client', type=Path, default=ROOT / 'dnf-client')
    args = parser.parse_args()
    if args.write:
        TABLE.write_text(render(AUDIT), encoding='utf-8', newline='')
    errors = []
    validate(args.client, errors)
    if errors:
        raise SystemExit('\n'.join(errors))
    print(dict(Counter(row['状态'] for row in records(TABLE))))


if __name__ == '__main__':
    main()
