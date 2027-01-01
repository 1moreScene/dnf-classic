"""检查 Citris-60 的 MOB、一级 ACT、已核实的原生附层及独立图形中的 ANI 帧声音。"""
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


def native_links(machine, table, monsters):
    """从原版 PUSH 地址读取 ANI 路径，以工厂槽、状态分派及图形虚表核对所属对象。"""
    def slot(index, offset):
        """地图怪物和召唤物可共用派生类，最终仍要检查对登记编号的二次分派。"""
        return machine.read(int(table[str(index)]['vtable'], 16) + offset)

    def link(index, site, layer, graphic=False):
        """ADE330 使用 MOB 目录的相对路径，ADE260 使用 PVF 根目录路径。"""
        if machine.read(site) & 255 != 0x68:
            raise ValueError(f'原 ANI 参数指令变动 {site:X}')
        raw = bytes(machine.cpu.mem_read(machine.read(site + 1), 256))
        ani = raw.decode('utf-16le', 'replace').split('\0')[0].lower().replace('\\', '/')
        if not ani.endswith('.ani'):
            raise ValueError(f'原 ANI 路径变动 {site:X} {ani}')
        if not ani.startswith(('monster/', 'equipment/')):
            ani = relative(monsters[index], ani)
        return (index, 'native graphic' if graphic else 'native attachment',
                f'{layer} @ {site:X}', ani)

    # 7D20C0 在普通攻击及 MoveSlash 主体上挂接独立计时的刀光。
    if slot(60024, 0x238) != 0x7d20c0 or slot(60024, 0x20) != 0x4a8980:
        raise ValueError('未核实卡西利亚斯的动作与更新入口')
    for site in (0x7d2c43, 0x7d2c8e, 0x7d2d59, 0x7d2da8, 0x7d2df7, 0x7d2ee1, 0x7d2f31,
                 0x7d23c5, 0x7d29e6):
        yield link(60024, site, 'SUB ANI')
    # 念气花、上级精灵在死亡时独立登记图形。读取器和声音提交均经该图形自身的虚表。
    if (machine.read(0x7d6c1f + 2) != 0xd248f4 or machine.read(0x82bf67 + 2) != 0xd248f4
            or machine.read(0xd248f4 + 0x20) != 0x4a8980 or machine.read(0xd248f4 + 0x118) != 0x4a5f60):
        raise ValueError('未核实独立图形的更新和声音入口')
    if slot(60012, 0x238) != 0x7d6750:
        raise ValueError('未核实念气花的退场入口')
    yield link(60012, 0x7d6b85, 'BASE ANI', True)
    yield link(60012, 0x7d6b34, 'SUB ANI', True)
    # 8251E3、8251F3 在状态 13、5 调用 +6FC，82BD9F 先减去编号下限再查跳表。
    first = -machine.read(0x82bd9f + 1) & 0xffffffff
    for n, (jump, body, layers) in enumerate((
        (0x82bdb5, 0x82bdd0, [0x82be01]), (0x82be29, 0x82be48, []),
        (0x82be59, 0x82be74, [0x82bea5, 0x82bee3]), (0x82bf08, 0x82bf23, []),
    )):
        index = first + n
        if slot(index, 0x6fc) != 0x82bd60 or machine.read(0x82c038 + 4*n) != jump:
            raise ValueError(f'未核实上级精灵的退场分派 {index}')
        yield link(index, body, 'BASE ANI', True)
        for site in layers:
            yield link(index, site, 'SUB ANI', True)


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
    for idx, field, layer, ani in native_links(machine, table, monsters):
        for frame, tag in sounds(ani).items():
            rows.append([idx, monsters[idx], field, '', layer, ani, frame, tag])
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
                        ('原生附层', [r for r in rows if r[2] == 'native attachment']),
                        ('独立图形', [r for r in rows if r[2] == 'native graphic']),
                        ('攻击或受击', [r for r in rows if r[2].startswith(('attack ', 'damage '))])]:
        print(name, len(group), len({r[0] for r in group}), len({r[5] for r in group}),
              len({r[-1] for r in group}), sep='\t')
    for path, reason in sorted(errors.items()):
        print('未能完整读取 ANI', path, reason, sep='\t')


if __name__ == '__main__':
    main()
