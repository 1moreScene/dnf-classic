"""逐条核对本版两张虎类虚表的 +6EC 调用、构造、字段和同偏移的其他接收者。"""
import bisect
import hashlib
import re
import struct
from collections import defaultdict
from capstone import Cs, CS_ARCH_X86, CS_MODE_32
from exe_disasm import ROOT, load_pe

REPORT = ROOT / 'docs/pvf-script/evidence/charnak-tiger-calls.tsv'


def scan():
    """扫描全 .text 中的直接与常量虚表位移调用。在无符号的构造辅助函数上继续反查直接调用点。"""
    raw, base, sections, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
    assert hashlib.sha256(raw).hexdigest() == '93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a'
    code, data = sections[:2]
    assert code[0].rstrip(b'\0') == b'.text' and data[0].rstrip(b'\0') == b'.data'
    first = base + code[2]
    middle, end = base + data[2], base + data[2] + data[3]
    assert first + code[3] == middle and code[2] == code[4] and data[2] == data[4]

    def word(address):
        """该 PE 前两节的 RVA 和文件位置一致。"""
        return struct.unpack_from('<I', raw, address - base)[0]

    def occurrences(value):
        """所有节逐字节搜索完整的立即数或位移，包含未对齐处。"""
        return [base + m.start() for m in re.finditer(re.escape(struct.pack('<I', value)), raw)]

    def name(descriptor):
        """读取 MSVC TypeDescriptor 中的类名。"""
        return raw[descriptor-base+12:descriptor-base+160].split(b'\0')[0].decode().removesuffix('@@')

    tables = {}
    for ptr in range(middle, end - 8, 4):
        locator = word(ptr)
        if middle <= locator < end-16 and word(locator) == 0 and first <= word(ptr+4) < middle:
            desc = word(locator+12)
            if middle <= desc < end-64 and raw[desc-base+8:desc-base+11] == b'.?A':
                tables[ptr+4] = name(desc)
    virtual = defaultdict(list)
    for vt, owner in tables.items():
        p = vt
        while first <= word(p) < middle:
            virtual[word(p)].append((owner, p-vt, vt))
            p += 4
    functions = sorted(virtual)
    direct = defaultdict(list)
    for m in re.compile(b'[\xe8\xe9]').finditer(raw, pos=offset(first), endpos=offset(middle-5)):
        pc = base + m.start()
        dest = (pc+5+word(pc+1)) & 0xffffffff
        if first <= dest < middle and dest % 16 == 0:
            direct[dest].append(pc)
    result = []
    for vt, target, ctor, bases, type_refs in [
            (0xe41fdc, 0x86c660, 0x7bd980, ['CNIceTiger'], [0x86500f]),
            (0xe426d4, 0x86cff0, 0x7bda60, ['CNShavante', 'CNIceTiger'], [0x862a74])]:
        col = word(vt-4)
        hierarchy = word(col+16)
        base_types = [name(word(word(word(hierarchy+12)+4*i))) for i in range(word(hierarchy+8))]
        assert base_types == bases + ['IRDMonster', 'IRDActiveObject', 'IRDCollisionObject', 'CNRDObject',
                                      'KGameMessenger', 'KMessenger', 'CNMemoryPool', 'SDCActiveStatusSyncObject']
        assert occurrences(target) == [vt+0x6ec] and not direct[target]
        assert virtual[target] == [(bases[0], 0x6ec, vt)]
        assert all(ctor <= a < ctor+0xe0 for a in occurrences(vt))
        assert [a for a in occurrences(word(col+12)) if a < middle] == type_refs
        result.append((vt, direct[ctor]))
    # 4 字节写访问从 +302D 到 +3030 均可能覆盖冲锋音标志。
    relevant = [(0x7bd980, 0x7bdc00), (0x86b000, 0x86d800)]
    flags = [a for k in range(0x302d, 0x3031) for a in occurrences(k)
             if any(l <= a < r for l, r in relevant)]
    assert flags == [0x86b784, 0x86cd58, 0x86d290]
    assert all(raw[a-base:a-base+len(b)] == b for a, b in [
        (0x86b780, bytes.fromhex('33c0888130300000')),
        (0x86cd56, bytes.fromhex('8a863030000084c07415')),
        (0x86d28e, bytes.fromhex('c6863030000000')),
    ])
    # 全代码段另有四处 C6 /0 把同偏移单字节置一。逐个反查对象表，不可归给沙凡特。
    enabled = [a-2 for a in occurrences(0x3030) if first <= a < middle
               and raw[a-base-2] == 0xc6 and raw[a-base+4] == 1]
    assert enabled == [0x806385, 0x818b96, 0x819076, 0x8194a7]
    assert direct[0x818f30] == [0x8198a6]
    for entrypoint, expected in (
        (0x805fd0, {'CNGreateGolem'}),
        (0x818af0, {'CNDendroidBasic', 'CNDendroid', 'CNGoliden'}),
        (0x819840, {'CNDendroidBasic', 'CNDendroid', 'CNRodinglo'}),
        (0x819360, {'CNRodinglo'}),
    ):
        assert {owner for owner, _, _ in virtual[entrypoint]} == expected

    def entry(pc):
        """在前一个已登记的虚函数之后找最近的 16 字节对齐入口。812610 紧随 ret 0C。"""
        lower = functions[bisect.bisect_right(functions, pc)-1]
        for a in range(pc & ~15, lower, -16):
            p = a-base
            if (raw[p-1] == 0xcc and raw[p] != 0xcc) or raw[p:p+3] == b'\x55\x8b\xec':
                return a
        return lower

    decoder = Cs(CS_ARCH_X86, CS_MODE_32)
    disps = [p for p in occurrences(0x6ec) if first <= p < middle]
    calls, methods = [], set()
    for addr in disps:
        pc = addr - 2
        if raw[pc-base] != 0xff:
            continue
        start = entry(pc)
        ins = list(decoder.disasm_lite(raw[start-base:pc+6-base], start))
        site, size, op, arg = ins[-1]
        assert site == pc and size == 6 and op in ('call', 'jmp') and arg.endswith(' + 0x6ec]')
        reg = arg.split('[')[1][:3]
        load, source = [(p, v.split(', ')[1]) for p, _, m, v in ins[:-1]
                        if m == 'mov' and v.startswith(reg+', dword ptr [')][-1]
        assert source in ('dword ptr [esi]', 'dword ptr [edi]', 'dword ptr [ecx]')
        receiver = source[11:14]
        if pc == 0x445365:
            assert (0x445357, 6, 'mov', 'ecx, dword ptr [0x10dc134]') in ins
            route = '445357 读取本机角色 10DC134'
        else:
            if receiver != 'ecx':
                writes = [(p, m, v) for p, _, m, v in ins if m in ('mov', 'lea') and v.startswith(receiver+', ')]
                assert writes[-1][2] == receiver+', ecx', (hex(pc), writes)
            if start in virtual:
                methods.add(start)
                route = '虚表 ' + ', '.join(f'{c}+{n:X}' for c, n, _ in virtual[start])
            else:
                caller, = direct[start]
                head = entry(caller)
                if head in virtual:
                    route = f'{caller:X} ' + ', '.join(f'{c}+{n:X}' for c, n, _ in virtual[head])
                else:
                    installed = [int(v.split(', ')[1], 16) for _, _, m, v
                                 in decoder.disasm_lite(raw[head-base:caller-base], head)
                                 if m == 'mov' and re.fullmatch(r'dword ptr \[e[sd]i\], 0x[0-9a-f]+', v)]
                    route = f'{caller:X} 构造 {tables[installed[-1]]}'
        assert 'CNIceTiger' not in route and 'CNShavante' not in route
        calls.append(f'{pc:X}\t{op}\t{start:X}\t{load:X} [{receiver}]\t{route}')
    assert (len(disps), len(calls)) == (126, 60)
    # 派生类直接调用基类实现的三个入口，也不能把调用者误判成虎类。
    assert {f: direct[f] for f in methods if direct[f]} == {
        0x819840: [0x81a74e], 0x824f40: [0x825077, 0x825170]}
    assert {owner for a in (0x81a74e, 0x825077, 0x825170)
            for owner, _, _ in virtual[entry(a)]} == {'CNGoliden', 'CNAdor', 'CNAdor2', 'CNSoulEter'}
    assert direct[0x8629d0] == [0x8631f1, 0x863709, 0x86426d, 0x8656d6]
    assert word(0x86510f) == 1016 and word(0x865718) == 8
    return result, '\n'.join(calls)+'\n'


if __name__ == '__main__':
    REPORT.write_text(scan()[1])
