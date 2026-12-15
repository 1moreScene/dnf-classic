"""提取同版本物品类型与库存槽段，并在隔离 x86 中执行空槽查找公共函数。"""
import argparse
import hashlib
import json
import struct
import sys
from pathlib import Path

from capstone import Cs, CS_ARCH_X86, CS_MODE_32
from exe_disasm import ROOT, load_pe

sys.path.insert(0, str(ROOT/'tests'))
from reference_physics_exe import OriginalPhysics
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_ESP

OUTPUT = ROOT/'docs/resources/evidence/inventory-grant.json'
REFERENCE = ROOT/'docs/resources/evidence/inventory-grant-reference.json'
RANGES = {
    'STK类型读取': (0x8D8424, 0x8D88D8),
    'STK堆叠上限读取': (0x8D8D85, 0x8D8DAE),
    'STK堆叠上限缺省': (0x8E665F, 0x8E6678),
    'STK实例类型': (0x4806D4, 0x4806EF),
    '物品库存空间': (0x483B40, 0x483BBA),
    '物品槽段': (0x485E80, 0x485F33),
    '槽段容量': (0x4860E0, 0x4861E2),
    '首个空槽': (0x486720, 0x4867D2),
    '仓库自动移动目标': (0xA27D68, 0xA27DCB),
    '物品页起点': (0x974B10, 0x974B68),
}


def method_excerpt(text, marker):
    """按声明与完整花括号边界保存参考函数，记录原始行号以便复核。"""
    begin = text.index(marker)
    first = text.index('{', begin)
    arrow = text.find('=>', begin, first)
    if arrow >= 0:
        end = text.index(';', arrow)+1
    else:
        depth = 1
        end = first+1
        while depth:
            if text[end] == '{':
                depth += 1
            elif text[end] == '}':
                depth -= 1
            end += 1
    body = text[begin:end]
    return dict(begin_line=text.count('\n', 0, begin)+1, end_line=text.count('\n', 0, end)+1,
                sha256=hashlib.sha256(body.encode('utf8')).hexdigest(), text=body)


def reference_snapshot(server):
    """保存本机完整参考服务端的公共解析、事务、合并与通知链，不把它标记为官方服务端。"""
    prefix = server/'src/Citris60.Server'
    requests = {
        'Pvf/PvfScriptHelpers.cs': ['    public static bool HasShortcutStacks(', '    public static ItemDefinition ParseItemDefinition('],
        'Data/CharacterStore.Core.cs': ['    public StoreItemResult GrantGmItem('],
        'Data/Inventory/CharacterStore.Trade.cs': ['        StoreItemResult StoreGrants('],
        'Data/Inventory/CharacterStore.Inventory.cs': ['    internal StoreItemResult StoreItemSplitLocked(', '    private StoreItemResult StoreItemCoreLocked('],
    }
    files = []
    for name, markers in requests.items():
        raw = (prefix/name).read_bytes()
        text = raw.decode('utf-8-sig')
        files.append(dict(path='src/Citris60.Server/'+name, sha256=hashlib.sha256(raw).hexdigest(),
                          excerpts=[method_excerpt(text, marker) for marker in markers]))
    name = 'Handlers/Core/GmHandlers.cs'
    raw = (prefix/name).read_bytes()
    lines = raw.decode('utf-8-sig').splitlines(keepends=True)
    excerpts = []
    for first, last in [(368,430), (600,654)]:
        body = ''.join(lines[first-1:last])
        excerpts.append(dict(begin_line=first, end_line=last,
                            sha256=hashlib.sha256(body.encode('utf8')).hexdigest(), text=body))
    files.append(dict(path='src/Citris60.Server/'+name, sha256=hashlib.sha256(raw).hexdigest(), excerpts=excerpts))
    return dict(source='Citris60-Server 本机参考实现；非官方服务端', files=files)


def wide(raw, offset, address):
    """按原映像地址读取 UTF-16 字符串，不从名称猜测类型编号。"""
    begin = end = offset(address)
    while raw[end:end+2] != bytes(2):
        end += 2
    return raw[begin:end].decode('utf-16le')


class Inventory(OriginalPhysics):
    """原 486720 保留分组、加密数值读取、升序扫描和失败返回，不运行文件与网络接口。"""
    def __init__(self):
        """构造固定容量的库存及双份一致的原数值保护表。"""
        super().__init__()
        singleton, left, right = 0x2070000, 0x2071000, 0x2072000
        self.slots = 0x2073000
        self.write_i(0x1298BC8, singleton)
        self.write_i(0x1298BCC, 0)
        self.write_i(singleton+0x44, left)
        self.write_i(singleton+0x48, right)
        self.write_i(self.obj+0x10, self.obj+0x10+1)
        self.write_i(self.obj+0x14, 1)
        for table in (left, right):
            self.write_i(table+4, 232 ^ (table+4))
        self.write_i(self.obj+0x20, self.slots)

    def invoke(self, address, argument):
        """执行原 thiscall 至私有返回地址，不替换待测函数与其槽段辅助函数。"""
        stack = 0x200F000
        self.write_i(stack, self.stop)
        self.write_i(stack+4, argument)
        self.cpu.reg_write(UC_X86_REG_ECX, self.obj)
        self.cpu.reg_write(UC_X86_REG_ESP, stack)
        self.cpu.emu_start(address, self.stop, count=100000)
        result = self.cpu.reg_read(UC_X86_REG_EAX)
        return result if result < 0x80000000 else result - 0x100000000

    def first_free(self, group, occupied):
        """只把外部库存存储填入原扫描器，目标选择仍由原代码完成。"""
        for slot in range(232):
            self.write_i(self.slots+slot*4, int(slot in occupied))
        return self.invoke(0x486720, group)


def build():
    """记录原版本、完整指令范围以及独立运行的边界结果，明确不包含官方控制端结算。"""
    path = ROOT/'raw-exe/DNF.exe'
    raw, base, _, offset = load_pe(path)
    engine = Cs(CS_ARCH_X86, CS_MODE_32)
    engine.skipdata = True
    ranges = {}
    for name, (start, end) in RANGES.items():
        body = raw[offset(start):offset(end-1)+1]
        ranges[name] = dict(begin=hex(start), end=hex(end), sha256=hashlib.sha256(body).hexdigest(),
            instructions=[dict(address=hex(a), mnemonic=m, operands=o) for a, _, m, o in engine.disasm_lite(body, start)])
    types = []
    name = None
    for row in ranges['STK类型读取']['instructions']:
        instruction, operand = row['mnemonic'], row['operands']
        if instruction == 'push' and operand.startswith(('0xe', '0xd')):
            name = wide(raw, offset, int(operand, 0))
        if instruction == 'mov' and operand.startswith('dword ptr [esi + 0xa4],'):
            value = operand.split(', ')[1]
            number = {'edi': 0, 'ebx': 7}.get(value)
            types.append(dict(name=name, code=number if number is not None else int(value, 0)))
    cpu = Inventory()
    groups = []
    for start, end in [(9,41), (41,73), (73,105), (105,137), (137,169), (169,232)]:
        native = [cpu.invoke(0x485E80, slot) for slot in range(start, end)]
        assert native == [start]*(end-start)
        empty = cpu.first_free(start, set())
        second = cpu.first_free(start, {start})
        last = cpu.first_free(start, set(range(start, end-1)))
        full = cpu.first_free(start, set(range(start, end)))
        assert (empty, second, last, full) == (start, start+1, end-1, -1)
        groups.append(dict(start=start, end=end, capacity=cpu.invoke(0x4860E0, start),
                           empty=empty, second=second, last=last, full=full))
    reference = json.loads(REFERENCE.read_bytes())
    for file in reference['files']:
        for excerpt in file['excerpts']:
            assert hashlib.sha256(excerpt['text'].encode('utf8')).hexdigest() == excerpt['sha256']
    pet_capacities = struct.unpack_from('<3I', raw, offset(0xEAE860))
    assert pet_capacities == (140,49,49)
    return dict(exe=dict(path='raw-exe/DNF.exe', sha256=hashlib.sha256(raw).hexdigest(), image_base=hex(base)),
        scope='同版本客户端的脚本字段、空间选择、槽段与首空槽；不包含官方服务端发放、堆叠合并和宠物生命周期',
        stackable_types=types, groups=groups, ranges=ranges,
        creature_page_capacities=dict(address='0xeae860', values=pet_capacities),
        reference_snapshot_sha256=hashlib.sha256(REFERENCE.read_bytes()).hexdigest(),
        reference_server=dict(path='references/Citris60-Server/tests/test_citris60_e2e.py',
            sha256=hashlib.sha256((ROOT/'references/Citris60-Server/tests/test_citris60_e2e.py').read_bytes()).hexdigest()))


def main():
    """显式生成或逐字节复核证据，不自动更新来源版本。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true')
    parser.add_argument('--server', type=Path)
    args = parser.parse_args()
    if args.server:
        snapshot = (json.dumps(reference_snapshot(args.server), ensure_ascii=False, indent=2)+'\n').encode('utf8')
        if args.check:
            assert REFERENCE.read_bytes() == snapshot, 'reference server source differs'
        else:
            REFERENCE.write_bytes(snapshot)
    data = (json.dumps(build(), ensure_ascii=False, indent=2)+'\n').encode('utf8')
    if args.check:
        if OUTPUT.read_bytes() != data:
            raise SystemExit('inventory grant evidence differs')
    else:
        OUTPUT.write_bytes(data)
    print('inventory grant evidence verified')


if __name__ == '__main__':
    main()
