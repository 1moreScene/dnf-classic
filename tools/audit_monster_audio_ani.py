"""检查 Citris-60 注册怪物的 MOB 声音声明和直接、经一级 ACT 引用的 ANI 帧声音。"""
import argparse
import collections
import csv
import json
import re
import sys
from functools import cache
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
OUTPUT = ROOT / 'artifacts/monster-audio/soundflow/ani.tsv'
sys.path.insert(0, str(ROOT / 'tests'))
from monster_reaction_evidence import Constructors
from monster_resources import parse
from audit_death_actions import relative, original_monster_archive, registry

FIELDS = ['id', 'mob', 'field', 'act', 'layer', 'ani', 'frame', 'tag']


def collect():
    """统计对象读取的最后一行 MOB 音效，另按 ANI 逐帧保留非空声音，不将脚本引用视为实战触发。"""
    pvf = original_monster_archive()
    machine = Constructors()
    table = json.loads((ROOT / 'docs/pvf-script/evidence/monster-native-types.json').read_bytes())['monsters']
    monsters = registry(pvf, 'monster')
    if set(map(int, table)) != set(monsters):
        raise ValueError('原工厂表和注册表编号不一致')
    calls = {site for site, op, arg in machine.code(0x4a8980) if op == 'call' and arg == '0xad8290'}
    if not {0x4a8b07, 0x4a8b24}.issubset(calls):
        raise ValueError('未核实主动画和附层的帧声音调用')
    tags = collections.Counter()
    errors = {}
    rows = []

    @cache
    def fields(path):
        """读取直接声明文件引用的块，排除注释，不改写字符串内容。"""
        raw = pvf.read(path).decode('cp949', 'replace')
        data = re.sub(r'//[^\n]*|/\*.*?\*/', '', raw, flags=re.S)
        return re.findall(r'(?ms)^\s*\[([^\]]*)\](.*?)(?=^\s*\[|\Z)', data)

    @cache
    def sounds(path):
        """按帧号保留最后一个非空 ANI 二进制声音参数，单独记录解析错误。"""
        result = {}
        try:
            doc = parse(pvf.read(path))
        except ValueError as exc:
            errors[path] = str(exc)
            return {}
        for i, frame in enumerate(doc['frames']):
            for param in frame['parameters']:
                if param['tag'] == '[PLAY SOUND]' and (tag := param['value']['value']['text']):
                    result[i] = tag
        return result

    def refs(owner):
        """沿当前脚本相对目录展开直接 ANI 与 ACT。"""
        if owner not in pvf.by_path:
            return
        for field, block in fields(owner):
            for name in re.findall(r'`([^`]+\.(?:act|ani))`', block, flags=re.I):
                yield field, relative(owner, name)

    for idx, path in monsters.items():
        cls = table[str(idx)]
        is_ai = '.?AVCNAIMonster@@' in cls['bases']
        for field, block in dict(fields(path)).items():
            if re.fullmatch('(ambient|appear|damage|die|attack) sound', field) and re.match(r'\s*`[^`]+`', block):
                tags[field, is_ai] += 1
        for field, owner in refs(path):
            links = refs(owner) if owner.endswith('.act') else [('direct', owner)]
            for layer, ani in links:
                if not ani.endswith('.ani') or ani not in pvf.by_path:
                    continue
                for frame, tag in sounds(ani).items():
                    if machine.read(int(cls['vtable'], 16) + 0x20) != 0x4a8980:
                        raise ValueError(f'未核实更新函数 {idx}')
                    rows.append([idx, path, field, owner if layer != 'direct' else '', layer, ani, frame, tag])
    return tags, rows, errors


def main():
    """末动作另走被动对象通路，汇总时和怪物本体分开。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, default=OUTPUT)
    target = parser.parse_args().output
    tags, rows, errors = collect()
    target.parent.mkdir(parents=True, exist_ok=True)
    with target.open('w', encoding='utf-8', newline='') as stream:
        writer = csv.writer(stream, delimiter='\t', lineterminator='\n')
        writer.writerow(FIELDS)
        writer.writerows(rows)
    for (field, is_ai), count in sorted(tags.items()):
        print(field, 'CNAIMonster' if is_ai else '其他怪物', count)
    print('来源\t行数\t编号数\tANI 数\t声音数')
    for name, group in [('全部引用', rows), ('除末动作', [r for r in rows if r[2] != 'last action']),
                        ('攻击或受击', [r for r in rows if r[2].startswith(('attack ', 'damage '))])]:
        print(name, len(group), len({r[0] for r in group}), len({r[5] for r in group}),
              len({r[-1] for r in group}), sep='\t')
    for path, reason in sorted(errors.items()):
        print('未能完整读取 ANI', path, reason, sep='\t')


if __name__ == '__main__':
    main()
