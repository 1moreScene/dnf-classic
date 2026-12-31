"""从本版各登记怪物主虚表追踪派生回调的声音标签。静态可达只用于定位漏项候选。"""
from collections import defaultdict
from functools import cache
import json
import re
import struct

from capstone import Cs, CS_ARCH_X86, CS_MODE_32
from exe_disasm import load_pe
from audit_monster_audio import ROOT, OUT, digest, join, table, Sounds, load_sources


def callbacks(db, ids, source_sha):
    """以同版工厂证据为入口，取公共虚表段及各派生表后续连续代码指针。"""
    path = ROOT / 'docs/pvf-script/evidence/monster-native-types.json'
    factory = json.loads(path.read_bytes())
    raw, base, sections, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
    if factory['exe_sha256'] != digest(raw) or factory['pvf_sha256'] != source_sha:
        raise ValueError('工厂证据版本不一致')
    if set(map(int, factory['monsters'])) != set(ids):
        raise ValueError('登记编号与工厂证据不一致')
    engine = Cs(CS_ARCH_X86, CS_MODE_32)
    # 仅统计与 audio.xml 完全相同的宽字符串，不从英文单词推导声音。
    labels = {}
    for _, _, rva, size, off in sections:
        for m in re.finditer(rb'(?:[a-zA-Z0-9_ -]\0){3,}\0\0', raw[off:off+size]):
            value = m[0][:-2].decode('utf-16le')
            if value in db.db:
                labels[base+rva+m.start()] = value
    methods = defaultdict(set)
    for n, monster in factory['monsters'].items():
        start = int(monster['vtable'], 16)
        slot = 0
        while True:
            address, = struct.unpack_from('<I', raw, offset(start + slot))
            if not 0x401000 <= address < 0xd01000:
                break
            if 0x7ab000 <= address < 0x880000:
                methods[address, slot].add(int(n))
            slot += 4
        if slot < 0x6e8:
            raise ValueError(f'虚表提前中断 {n} {slot:X}')

    @cache
    def scan(entry):
        """顺序解码到返回，遇条件分支两侧都查。间接跳转不推断目的地。"""
        found, calls, visited = set(), set(), set()
        pending = [entry]
        while pending:
            start = pending.pop()
            if start in visited or not 0x7ab000 <= start < 0x880000:
                continue
            pos, end = offset(start), start
            for va, size, op, args in engine.disasm_lite(raw[pos:pos+512], start):
                if va in visited or op in ('int3', 'ret', 'retf', 'ud2'):
                    break
                end = va + size
                visited.add(va)
                if op.startswith('j') or op == 'call':
                    if args.startswith('0x'):
                        target = int(args, 16)
                        if 0x7ab000 <= target < 0x880000:
                            if op == 'call':
                                calls.add(target)
                            else:
                                pending.append(target)
                    if op == 'jmp':
                        break
                elif op in ('push', 'mov'):
                    arg = args.split(', ')[-1]
                    if arg.startswith('0x') and (ptr := int(arg, 16)) in labels:
                        found.add((va, ptr, labels[ptr]))
            else:
                # 仅在到达缓冲区边界时续解，避免一次解码整段无关代码。
                if end >= start + 512 - 15:
                    pending.append(end)
        return sorted(found), sorted(calls)

    rows = []
    for (entry, slot), owners in sorted(methods.items()):
        queue, seen = [(entry,)], set()
        for chain in queue:
            if chain[-1] in seen:
                continue
            seen.add(chain[-1])
            sites, children = scan(chain[-1])
            for va, ptr, label in sites:
                rows.append((label, db.status(label), join(owners), f'+{slot:X}',
                             '>'.join(f'{v:X}' for v in chain), f'{va:X}', f'{ptr:X}'))
            # 不跨入怪物工厂，以免把召唤物的声音误归给原对象。
            if len(chain) < 3:
                queue.extend((*chain, child) for child in children if child != 0x7c22c0)
    return sorted(rows)


def run():
    """另行复核原版虚表时无需重跑脚本引用遍历。"""
    src = load_sources()['client']
    from audit_monster_audio import Archive, registry
    pvf = Archive.open(src / 'Script.pvf')
    rows = callbacks(Sounds(src), registry(pvf, 'monster'), digest(pvf.data))
    OUT.mkdir(exist_ok=True, parents=True)
    table('callbacks.tsv', '声音标签 分支状态 登记ID 虚表偏移 入口和直接调用 引用地址 字符串地址', rows)
    print('回调候选', len(rows), '不同声音', len({r[0] for r in rows}))


if __name__ == '__main__':
    run()
