"""复核固定 EXE 的 PVF 文件映射、条目消费者和映射释放；只读本地材料。"""
from __future__ import annotations
import argparse
import hashlib
import json
from pathlib import Path
import struct

from capstone import Cs, CS_ARCH_X86, CS_MODE_32
from unicorn import Uc, UC_ARCH_X86, UC_MODE_32, UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_EIP, UC_X86_REG_ESP
from exe_disasm import ROOT, load_pe

EXPECTED = '93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a'
RANGES = {
    'PackSet_openEncryptedFile': (0xB34A50, 0xB352AD),
    'file_mapping': (0xB327A0, 0xB3286B),
    'release_mapping': (0x899230, 0x89927D),
    'IndexEntry_get_content_encrypted': (0xB32E70, 0xB33016),
    'IndexEntry_get_content': (0xB33020, 0xB3324B),
    'entry_buffer': (0xB33A60, 0xB33AA9),
    'PackSet_find': (0xB341A0, 0xB34320),
    'PackSet_get': (0xB34320, 0xB3444F),
}


def imports(raw, base, offset):
    """从 PE 导入目录读取实际 IAT 名称，不以调用形状猜测系统 API。"""
    pe = struct.unpack_from('<I', raw, 0x3c)[0]
    rva = struct.unpack_from('<I', raw, pe + 24 + 104)[0]
    cursor = offset(base + rva)
    result = {}
    while any(raw[cursor:cursor + 20]):
        original, _, _, _, first = struct.unpack_from('<5I', raw, cursor)
        thunk = offset(base + (original or first))
        index = 0
        while (value := struct.unpack_from('<I', raw, thunk + index * 4)[0]):
            if not value & 0x80000000:
                start = offset(base + value) + 2
                result[base + first + index * 4] = raw[start:raw.index(0, start)].decode('ascii')
            index += 1
        cursor += 20
    return result


def execute_mapping(raw, offset):
    """执行原映射与释放指令；Windows API 只提供可核对的返回夹具，不操作文件或游戏。"""
    cpu = Uc(UC_ARCH_X86, UC_MODE_32)
    for address in (0xB32000, 0x899000, 0xD01000, 0x2000000, 0x2100000, 0x2200000, 0x3000000):
        cpu.mem_map(address, 0x10000)
    cpu.mem_write(0xB327A0, raw[offset(0xB327A0):offset(0xB3286B)])
    cpu.mem_write(0x899230, raw[offset(0x899230):offset(0x89927D)])
    names = {0xD012C4: ('GetFileSize', 2), 0xD01350: ('CreateFileMappingW', 6),
             0xD0134C: ('MapViewOfFileEx', 6), 0xD012C8: ('UnmapViewOfFile', 1),
             0xD012B0: ('CloseHandle', 1)}
    hooks = {}
    for index, (iat, definition) in enumerate(names.items()):
        target = 0x3000000 + index * 0x10
        cpu.mem_write(iat, struct.pack('<I', target))
        hooks[target] = definition
    calls = []
    file_size = 91433472

    def external(machine, address, size, user):
        """记录原调用压栈参数并按 stdcall 返回，未经过的分支不补造调用。"""
        if address not in hooks:
            return
        name, count = hooks[address]
        stack = machine.reg_read(UC_X86_REG_ESP)
        words = struct.unpack('<' + 'I' * (count + 1), machine.mem_read(stack, 4 * (count + 1)))
        args = list(words[1:])
        calls.append(dict(name=name, arguments=args))
        value = 1
        if name == 'GetFileSize':
            machine.mem_write(args[1], bytes(4))
            value = file_size
        elif name == 'CreateFileMappingW':
            value = 0x1234
        elif name == 'MapViewOfFileEx':
            value = 0x2100000
        machine.reg_write(UC_X86_REG_EAX, value)
        machine.reg_write(UC_X86_REG_ESP, stack + 4 * (count + 1))
        machine.reg_write(UC_X86_REG_EIP, words[0])

    cpu.hook_add(UC_HOOK_CODE, external)
    obj, stack, stop = 0x2000000, 0x2208000, 0x300F000
    cpu.mem_write(stack, struct.pack('<7I', stop, 7, file_size, 0, 0, 2, 4))
    cpu.reg_write(UC_X86_REG_ECX, obj)
    cpu.reg_write(UC_X86_REG_ESP, stack)
    cpu.emu_start(0xB327A0, stop, count=2000)
    assert cpu.reg_read(UC_X86_REG_EIP) == stop and cpu.reg_read(UC_X86_REG_EAX) == 0
    assert calls[1]['arguments'] == [7, 0, 2, 0, file_size, 0]
    assert calls[2]['arguments'] == [0x1234, 4, 0, 0, file_size, 0]
    mapped = list(struct.unpack('<3I', cpu.mem_read(obj, 12)))
    assert mapped == [0x2100000, file_size, 0x1234]
    cpu.mem_write(stack, struct.pack('<I', stop))
    cpu.reg_write(UC_X86_REG_ECX, obj)
    cpu.reg_write(UC_X86_REG_ESP, stack)
    cpu.emu_start(0x899230, stop, count=2000)
    released = list(struct.unpack('<3I', cpu.mem_read(obj, 12)))
    assert released[0] == released[2] == 0
    assert [call['name'] for call in calls] == ['GetFileSize', 'CreateFileMappingW',
        'MapViewOfFileEx', 'UnmapViewOfFile', 'CloseHandle']
    return dict(scope='isolated original x86 instructions; OS API fixtures; no original client execution',
                file_size=file_size, calls=calls, mapped_fields=mapped, released_fields=released)


def report():
    """固定 EXE 字节版本并导出可重新计算的区间、IAT 和隔离执行结果。"""
    raw, base, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
    assert hashlib.sha256(raw).hexdigest() == EXPECTED
    iat = imports(raw, base, offset)
    expected = {0xD012C0: 'CreateFileW', 0xD012C4: 'GetFileSize', 0xD01350: 'CreateFileMappingW',
                0xD0134C: 'MapViewOfFileEx', 0xD012C8: 'UnmapViewOfFile', 0xD012B0: 'CloseHandle'}
    assert all(iat[address] == name for address, name in expected.items())
    engine = Cs(CS_ARCH_X86, CS_MODE_32)
    ranges = {}
    for name, (start, end) in RANGES.items():
        data = raw[offset(start):offset(end)]
        ranges[name] = dict(start=hex(start), end=hex(end), sha256=hashlib.sha256(data).hexdigest(),
            instructions=[dict(va=hex(a), mnemonic=m, operands=o) for a, _, m, o in engine.disasm_lite(data, start)])
    return dict(exe_sha256=EXPECTED, image_base=hex(base),
                imports={hex(address): name for address, name in expected.items()}, ranges=ranges,
                mapping=execute_mapping(raw, offset),
                limits=['Full openEncryptedFile and normal startup were not executed.',
                        'The temporary writable mapping is evidenced statically; cache reuse across launches was not verified.'])


def main():
    """显式生成或只比较证据，检查模式不更新基准。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true')
    args = parser.parse_args()
    path = ROOT / 'docs/pvf-script/evidence/pvf-storage-exe.json'
    result = report()
    if args.check:
        assert json.loads(path.read_bytes()) == result, 'PVF storage evidence changed'
    else:
        path.write_text(json.dumps(result, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')
    print(json.dumps(dict(passed=True, evidence=str(path.relative_to(ROOT)))))


if __name__ == '__main__':
    main()
