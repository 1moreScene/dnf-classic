"""重建斯顿雪域两组自然选招未覆盖的记录并校对原始攻击入口，启动方式见 charnak-slots.md。"""
import argparse
import csv
import hashlib
import re
from collections import Counter, defaultdict
from pathlib import Path

from audit_death_actions import ROOT, registry, relative, original_monster_archive
from test_monster_slot_evidence import Constructors, dispatch

EVIDENCE = ROOT / 'docs/pvf-script/evidence'
BASE = EVIDENCE / 'charnak.tsv'
TABLE = EVIDENCE / 'charnak-slots.tsv'
PARTS = tuple(EVIDENCE / f'charnak-{name}-slots.tsv' for name in ('script', 'native', 'ridge', 'scasa'))
HEADER = 'DGN MAP 行 编号 等级 类型 原名 原槽 初始启用 RTTI 构造 虚表 +194 +238 +60C +274 攻击文件 AI与ACT直接来源 触发条件 原程序与脚本 验证 结论'.split()


def slots(cell):
    """保留槽零，空集合用横线表示。"""
    return set() if cell == '-' else {int(v) for v in cell.split(',')}


def mob_data(archive, owner):
    """按 MOB 中的原序号取动作及每 12 项的开启字段，兼容同版 action list。"""
    body = archive.read(owner).decode('cp949', 'replace')
    tags = {('attack action' if name == 'action list' else name): items
            for name, items in re.findall(r'(?ms)^\[([^\]]+)\](.*?)(?=^\[|\Z)', body)}
    files = re.findall(r'`([^`]*)`', tags.get('attack motion') or tags['attack action'])
    return [relative(owner, p) for p in files], tags.get('attack kind', '').split()


def roots(archive, owner, attacks):
    """收集原档可以直接点名攻击的边。只登记事件、周期槽与换招，返回值不等同于可达性。"""
    text = archive.read(owner).decode('cp949', 'replace')
    refs = defaultdict(set)
    pending = set()
    for row in re.findall(r'(?is)\[(?:normal|expert|master|king)\]([^\[]+)', text):
        names = re.findall(r'`([^`]*)`', row)
        for path in names[:3:2]:
            if path.lower().endswith('.ai'):
                pending.add(relative(owner, path))
    pending.update(relative(owner, p) for p in re.findall(r'(?i)`([^`]+\.act)`', text))
    seen = set()
    while pending:
        path = pending.pop()
        if path in seen:
            continue
        seen.add(path)
        data = ' '.join(archive.read(path).decode('cp949', 'replace').split())
        if path.endswith('.ai'):
            values = re.findall(r'\[return\] (\d+)\b', data)
            pending.update(relative(path, v) for v in re.findall(r'\[import ai\] `([^`]+)`', data))
        else:
            pending.update(relative(path, v) for v in re.findall(
                r'\[CHANGE ACTION FILE\] \[[^\]]+\] `([^`]+)`', data))
            values = []
            for arg in re.findall(r'\[SET ACTION\] \[ATTACK\] (\d+|\[RANDOM SELECT\] [\d ]+)', data):
                values.extend(re.findall(r'\d+', arg))
        for value in values:
            refs[int(value)].add(Path(path).name)
    if not set(attacks) <= seen:
        raise ValueError((owner, set(attacks) - seen))
    return refs


def baseline():
    """重新执行工厂，检查 116 条记录的输入文件、初始开关与虚表，并枚举 AI 和 ACT 中的入口。"""
    pvf = original_monster_archive()
    if hashlib.sha256(pvf.data).hexdigest() != '5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230':
        raise ValueError('原版 PVF 摘要变化')
    if hashlib.sha256((ROOT/'raw-exe/DNF.exe').read_bytes()).hexdigest() != '93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a':
        raise ValueError('原版 EXE 摘要变化')
    monsters, machine = registry(pvf, 'monster'), Constructors()
    with BASE.open(encoding='utf8') as f:
        for r in list(csv.reader(f, delimiter='\t'))[1:]:
            if int(r[5]) >= 5:
                continue
            missing = slots(r[15]) - slots(r[14]) - slots(r[19])
            if missing != slots(r[20]):
                raise ValueError(('回放差集变化', r[:6]))
            if not missing:
                continue
            i = int(r[3])
            owner = monsters[i]
            cls, *addresses = dispatch(machine, i)
            if [owner, cls] + [v.upper() for v in addresses] != r[7:14]:
                raise ValueError(('工厂不符', i, cls, addresses, r[7:14]))
            hit = machine.read(int(addresses[1], 16) + 0x274)
            paths, kinds = mob_data(pvf, owner)
            refs = roots(pvf, owner, paths) if cls == 'CNAIMonster' else {}
            if set(range(len(paths))) != slots(r[15]):
                raise ValueError(('槽数不同', i, paths))
            for n in sorted(missing):
                enabled = n*12 >= len(kinds) or int(kinds[n*12+3]) != 0
                if enabled != (n not in slots(r[21])) or paths[n] not in pvf.by_path:
                    raise ValueError(('初始状态或动作缺失', i, n))
                yield [*r[:7], str(n), '是' if enabled else '否', *r[8:14], f'{hit:X}', paths[n]], sorted(refs.get(n, ()))


def conclusions(paths):
    """原编号、原槽共享解释，任务行仍按各自地图展开。重复、漏项、无依据的结论均报错。"""
    result = {}
    for path in paths:
        with path.open(encoding='utf8') as f:
            for row in csv.reader(f, delimiter='\t'):
                if row == HEADER:
                    continue
                if len(row) == 6:
                    key = row[0], row[1]
                elif len(row) == len(HEADER):
                    key = row[3], row[7]
                else:
                    raise ValueError((path, row))
                if not all(row[-4:]) or row[-1] not in ('已验证', '原版未使用', '仍待确认'):
                    raise ValueError(row)
                if key in result and (row[-4:] != result[key] or len(row) == 6):
                    raise ValueError(('重复或冲突', key))
                result[key] = row[-4:]
    return result


def check(parts=()):
    """重新从原档逐项生成并比较，默认只读。指定分片时才写完整表。"""
    notes = conclusions(parts or PARTS)
    rows, used = [], set()
    for base, edges in baseline():
        key = base[3], base[7]
        result = notes[key]
        if base[9] == 'CNAIMonster' and result[-1] == '已验证' and not edges:
            raise ValueError(('无入口', key))
        sources = ','.join(edges) or ('无' if base[9] == 'CNAIMonster' else '见原生入口')
        rows.append(base + [sources] + result)
        used.add(key)
    if len(rows) != 116 or len(used) != 102 or used != notes.keys():
        raise ValueError((len(rows), len(used), used ^ notes.keys()))
    text = ''.join('\t'.join(r) + '\n' for r in [HEADER, *rows])
    if parts:
        TABLE.write_text(text, encoding='utf8')
    elif TABLE.read_text(encoding='utf8') != text:
        raise ValueError('记录和原档不符')
    return Counter(r[-1] for r in rows)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--merge', type=Path, nargs='+')
    parser.add_argument('--edges', action='store_true')
    args = parser.parse_args()
    if args.edges:
        for base, edges in baseline():
            print(base[3], base[7], base[16].split('/')[-1], *edges)
    else:
        print(check(args.merge))
