"""按 monster.lst 执行 Citris-60 的 7C22C0 分派，复核派生类写入的五个倒地阶段。"""
from collections import defaultdict
from functools import cache
from pathlib import Path
import argparse
import re
import struct
import sys

from capstone import Cs, CS_ARCH_X86, CS_MODE_32
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_ESI, UC_X86_REG_EBP, UC_X86_REG_ESP, UC_X86_REG_EIP

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tests'))
from reference_game_windows_exe import OriginalGameWindows
from reference_pvf import Archive

OUTPUT = ROOT / 'crates/game/src/dungeon/battle/reaction/constructor.rs'


class Constructors(OriginalGameWindows):
    """复用固定 EXE 哈希和隔离内存。只执行工厂和连续的赋值指令，构造器之间静态追踪直接调用。"""

    def __init__(self):
        """分配器返回独立怪物对象，日志函数直接返回，工厂在调用构造器之前停止。"""
        super().__init__()
        self.decoder = Cs(CS_ARCH_X86, CS_MODE_32)
        self.cpu.mem_write(0x401e80, b'\xb8' + struct.pack('<I', self.manager) + b'\xc3')
        self.write(0x107f5ac, self.stop + 8)
        self.cpu.mem_write(self.stop + 8, b'\xc3')
        self.cpu.hook_add(UC_HOOK_CODE, self.dispatch, begin=0x7c22c0, end=0x7c89c9)
        self.copies = (self.manager + 0x4200, self.manager + 0x4300)
        self.write(0x1298bc8, self.manager + 0x4000, 0)
        self.write(self.manager + 0x4044, *self.copies)
        for i in range(5):
            self.write(self.manager + 0x1f9c + 8*i, i)

    def dispatch(self, cpu, address, size, user):
        """记录工厂选择的调用点和入口，排除分配器。"""
        if size == 5 and cpu.mem_read(address, 1) == b'\xe8':
            target = (address + 5 + self.read(address + 1)) & 0xffffffff
            if target != 0x401e80:
                self.selected = (address, target)
                cpu.emu_stop()

    @cache
    def code(self, entry):
        """只读构造和初始化函数的直接调用与连续写入，不跨过返回或对齐区。"""
        result = []
        for address, _, op, args in self.decoder.disasm_lite(bytes(self.cpu.mem_read(entry, 0x800)), entry):
            result.append((address, op, args))
            if op in ('ret', 'int3'):
                break
        return result

    def paths(self, entry, parents=()):
        """从已分派的入口追到基类及其初始化，限定在本版怪物实现区间。"""
        if entry in parents:
            return
        path = parents + (entry,)
        for _, op, args in self.code(entry):
            if op == 'call' and args.startswith('0x'):
                target = int(args, 16)
                if 0x7af000 <= target < 0x880000:
                    yield from self.paths(target, path)
        if any('0x1f9c]' in args for _, _, args in self.code(entry)):
            yield path

    @cache
    def frames(self, entry):
        """从第一份字段表的加载执行到最后一项双写，拒绝缺列、跨分支或两份结果不一致。"""
        code = self.code(entry)
        fields = [(i, int(m[1], 16)) for i, (_, _, args) in enumerate(code)
                  if (m := re.search(r'\+ (0x1f(?:9c|a4|ac|b4|bc))\]', args))]
        assert [v for _, v in fields] == [v for v in range(0x1f9c, 0x1fbd, 8) for _ in range(2)]
        first = max(i for i, (_, _, args) in enumerate(code[:fields[0][0]]) if '[0x1298bc8]' in args)
        last = next(i for i in range(fields[-1][0]+1, len(code))
                    if code[i][2].startswith(('dword ptr [eax', 'dword ptr [ecx', 'dword ptr [edx')))
        assert all(not op.startswith(('j', 'call', 'ret')) for _, op, _ in code[first:last+1])
        start, end = code[first][0], code[last+1][0]
        for base in self.copies:
            self.cpu.mem_write(base, bytes(20))
        for register, value in ((UC_X86_REG_ECX, self.manager), (UC_X86_REG_ESI, self.manager),
                                (UC_X86_REG_ESP, self.stack), (UC_X86_REG_EBP, self.stack + 0x100)):
            self.cpu.reg_write(register, value)
        self.cpu.emu_start(start, end, count=300)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == end
        a, b = [tuple(self.read(p) ^ p for p in range(base, base + 20, 4)) for base in self.copies]
        assert a == b and max(a) < 0x100, (entry, a, b)
        return start, end, a

    def collect(self, indices, trace=False):
        """同一继承链可能重复初始化，所有可达写入必须一致才能合并。"""
        groups = defaultdict(list)
        for index in sorted(indices):
            self.selected = None
            self.call(0x7c22c0, 0, index, 18, 0, 0)
            if not self.selected:
                continue
            site, ctor = self.selected
            writes = list(self.paths(ctor))
            if not writes:
                continue
            rows = set()
            for path in writes:
                start, end, row = self.frames(path[-1])
                rows.add(row)
                if trace:
                    chain = ' → '.join(f'{a:X}' for a in (site, *path))
                    print(index, chain, f'[{start:X}, {end:X})', row)
            assert len(rows) == 1, (index, writes, rows)
            groups[writes[-1][-1]].append(index)
        return groups


def generate(trace=False):
    """每个末级初始化入口生成一组编号，运行时不读取参考 EXE。"""
    pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
    indices = set(map(int, re.findall(rb'(?m)^\s*(\d+)\s+\x60', pvf.read('monster/monster.lst'))))
    machine = Constructors()
    groups = machine.collect(indices, trace)
    lines = [
        '//! 由 tools/monster_reaction_evidence.py 按 Citris-60 怪物构造器生成。行尾为阶段赋值函数入口。',
        '',
        '/// 7C22C0 的派生构造在公共 MOB 初始化后写入浮空、反弹和躺地阶段。',
        '#[rustfmt::skip]',
        'pub(super) fn frames(index: u16) -> Option<[i32; 5]> {',
        '    Some(match index {',
    ]
    for entry, ids in sorted(groups.items()):
        row = machine.frames(entry)[2]
        pattern = ' | '.join(map(str, ids))
        lines.append(f'        {pattern} => {list(row)}, // {entry:X}')
    lines += ['        _ => return None,', '    })', '}', '']
    print(f'登记 {len(indices)}，派生类赋值 {sum(map(len, groups.values()))}，分组 {len(groups)}')
    return '\n'.join(lines)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--write', action='store_true', help='重新生成 Rust 分派表')
    parser.add_argument('--trace', action='store_true', help='列出原始调用点与实际执行区间')
    options = parser.parse_args()
    source = generate(options.trace)
    if options.write:
        OUTPUT.write_text(source, encoding='utf8', newline='\n')
    elif OUTPUT.read_text('utf8') != source:
        raise SystemExit('倒地阶段分派与原版不一致')
