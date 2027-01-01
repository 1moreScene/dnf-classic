"""沿 Citris-60 怪物工厂及直接构造调用，列出固定声音赋值和直接播放点。"""
import argparse
import csv
import hashlib
import json
import re
import sys
from functools import cache
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
OUTPUT = ROOT / 'artifacts/monster-audio/soundflow/native.tsv'
sys.path.insert(0, str(ROOT / 'tests'))
from monster_reaction_evidence import Constructors
from audio_resources import registered_tags
from version_manifest import load_sources

# 4BDCF5、7A6E20、4CAE0F、4CB7EE、50B54C 和 5042F8。29F8 还须核对 507E70 对计时器的安装。
SLOTS = {'1F3C', '1F7C', '1FF4', '20E4', '2698', '29F8'}
DIRECT = {'118', '4498C0'}
FIELDS = ['id', 'class', 'ctor', 'chain', 'site', 'slot', 'tag', 'status', 'rust_literal']


def literals():
    """只作同名文本检索，命中并不表示该模板调用了这个声音。"""
    tags = set()
    for path in (ROOT / 'crates/game/src').rglob('*.rs'):
        if path.name.endswith('test.rs') or 'tests' in path.parts:
            continue
        source = re.sub(r'//[^\n]*', '', path.read_text(encoding='utf-8'))
        tags.update(re.findall(r'"([A-Za-z0-9_ -]+)"', source))
    return tags


def assignment(code, index, following):
    """读取 403410 的目标。临时字符串须继续追到复制或压入原向量的指令。"""
    for _, op, arg in following:
        if op == 'lea' and (field := re.fullmatch(r'ecx, \[e.. \+ (0x[0-9a-f]+)\]', arg)):
            return f'{int(field[1], 16):X}', False
        if op == 'mov' and arg == 'ecx, edi':
            # 869292、8692B2、8692D2 先保存槽地址，再读取字符串长度。
            for _, before, value in reversed(code[max(0, index - 5):index]):
                if before == 'lea' and (field := re.fullmatch(r'edi, \[esi \+ (0x[0-9a-f]+)\]', value)):
                    return f'{int(field[1], 16):X}', False
    for _, op, target in code[index + 3:index + 11]:
        if op != 'call':
            continue
        if target == '0x507e70':
            # 7DD5C9、7FC74B、80052F、803206 同时安装 +2A44 和 +2A48。
            return '29F8', True
        if target == '0x447bc0':
            # 精灵按顺序压入两组准备及攻击声音。
            for _, before, value in reversed(code[:index + 5]):
                if before == 'lea' and (field := re.fullmatch(r'e(?:bx|di), \[esi \+ (0x30[56]c)\]', value)):
                    return f'{int(field[1], 16):X}', False
        break
    return None, False


def scan(machine, database, *, dispatch=None):
    """复用构造器读取器。只沿本版怪物区的直接调用，保留原顺序，不对条件分支作可达性推断。"""
    @cache
    def text(pointer):
        """取原版 UTF-16LE 字符串，保留尾空格。"""
        raw = bytes(machine.cpu.mem_read(pointer, 256))
        return raw.decode('utf-16le', 'replace').split('\0')[0]

    def walk(entry, previous=()):
        """同一调用链不循环，分别保留基类和派生类对相同槽的写入。"""
        if entry in previous:
            return
        chain = (*previous, entry)
        code = machine.code(entry)
        for index, (site, op, args) in enumerate(code):
            if dispatch and site in dispatch:
                # 仅在构造时的虚表、跳转指令和目标均已核实后沿间接调用继续。
                yield from walk(dispatch[site], chain)
            if op == 'call' and args.startswith('0x'):
                target = int(args, 16)
                if 0x7af000 <= target < 0x880000:
                    yield from walk(target, chain)
            if op != 'push' or not re.fullmatch(r'0x[d-f][0-9a-f]{5}', args):
                continue
            tag = text(int(args, 16))
            if tag and not re.fullmatch(r'[A-Za-z0-9_ -]{3,}', tag):
                continue
            following = []
            for instruction in code[index + 1:index + 9]:
                following.append(instruction)
                if instruction[1] in ('call', 'ret', 'jmp'):
                    break
            if not following or following[-1][1] != 'call':
                continue
            call = following[-1][2]
            timed = False
            if call == '0x403410':
                slot, timed = assignment(code, index, following)
                if slot is None or (slot not in SLOTS and tag not in database):
                    continue
            elif '+ 0x118]' in call:
                slot = '118'
            elif call == '0x4498c0':
                slot = '4498C0'
            else:
                continue
            # 空字符串不生成声音，但仍可能覆盖父类写入。
            if tag or slot in SLOTS:
                yield chain, site, slot, tag, timed

    return walk


def collect(*, dispatch=None):
    """按已核实的 7C22C0 工厂表逐号检查实例槽。末次写入只表示静态顺序。"""
    classes = json.loads((ROOT / 'docs/pvf-script/evidence/monster-native-types.json').read_bytes())
    client = load_sources()['client']
    for key, path in [('exe_sha256', ROOT / 'raw-exe/DNF.exe'), ('pvf_sha256', client / 'Script.pvf')]:
        if classes[key] != hashlib.sha256(path.read_bytes()).hexdigest():
            raise ValueError(f'怪物工厂证据与当前版本不符 {path}')
    machine = Constructors()
    walk = scan(machine, registered_tags((client / 'audio.xml').read_bytes()), dispatch=dispatch)
    rust = literals()
    rows = []
    for idx, cls in sorted(classes['monsters'].items(), key=lambda pair: int(pair[0])):
        ctor = cls['constructor']
        vt = int(cls['vtable'], 16)
        if machine.read(vt + 0x504) != 0x7a6e20 or machine.read(vt + 0x118) != 0x4a5f60:
            raise ValueError(f'未核实受击或对象声音入口 {idx}')
        found = list(walk(int(ctor, 16)))
        for k, (path, site, slot, tag, timed) in enumerate(found):
            if not tag:
                continue
            if slot == '1F3C' and machine.read(vt + 0x10) != 0x504ae0:
                raise ValueError(f'未核实进场入口 {idx}')
            status = 'other'
            if slot in DIRECT:
                status = 'direct'
            elif slot in SLOTS and (slot != '29F8' or timed):
                writes = [j for j, r in enumerate(found) if r[2] == slot]
                status = 'single' if len(writes) == 1 else 'last' if writes[-1] == k else 'prior'
            chain = '>'.join(f'{p:X}' for p in path)
            rows.append((idx, cls['type'][4:-2], ctor, chain, f'{site:X}', slot, tag, status, int(tag in rust)))
    return rows


def main():
    """写入逐号证据，汇总非测试代码中没有同名字面量的候选。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, default=OUTPUT)
    path = parser.parse_args().output
    rows = collect()
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open('w', encoding='utf-8', newline='') as stream:
        writer = csv.writer(stream, delimiter='\t', lineterminator='\n')
        writer.writerow(FIELDS)
        writer.writerows(rows)
    print('分类\t行数\t怪物数\t未检出字面量的行数\t涉及怪物数\t涉及声音数')
    for status in ['single', 'direct', 'last', 'prior', 'other', 'total']:
        entries = [r for r in rows if status == 'total' or r[7] == status]
        missing = [r for r in entries if not r[8]]
        print(status, len(entries), len({r[0] for r in entries}), len(missing),
              len({r[0] for r in missing}), len({r[6] for r in missing}), sep='\t')


if __name__ == '__main__':
    main()
