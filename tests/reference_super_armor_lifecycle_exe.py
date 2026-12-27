"""原 CNSuperArmor 的附加、列表更新、期限、替换、来源离场与解除次序。"""
import hashlib
import json
import struct
from pathlib import Path
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_EIP, UC_X86_REG_ESP
from reference_game_windows_exe import OriginalGameWindows

ROOT = Path(__file__).resolve().parents[1]


class LifecycleOracle:
    """保留原附加管理器、类别上限、有效位、基础期限及派生解除函数。"""

    def __init__(self):
        """只有资源构造、数值容器 getter、时钟与标准容器边界使用固定替身。"""
        self.m = m = OriginalGameWindows()
        self.actor, self.table, self.manager, self.vector, self.sentinel, self.options = (
            m.manager + n for n in (0x1000, 0, 0x5000, 0x6000, 0x7000, 0x8000))
        m.write(self.actor, self.table)
        m.write(self.manager + 4, self.vector, self.vector, self.vector + 0x100)
        m.write(self.manager + 0x18, self.sentinel)
        m.write(self.sentinel, self.sentinel)
        m.write(0x108BDD8, self.options)
        m.write(self.options + 0x15C, 2)
        self.now = 0
        self.starts = {}
        self.duration = {}
        self.calls = []
        self.override = False
        self.virtual = {}
        for i, (slot, count) in enumerate(((0x3E8, 0), (0x300, 0), (0x304, 0), (0x2FC, 2), (0x158, 4))):
            stub = m.stop + 0x100 + i * 0x20
            m.write(self.table + slot, stub)
            m.cpu.mem_write(stub, b'\xc2' + struct.pack('<H', count * 4))
            self.virtual[stub] = (slot, count)
        self.attach_stub = m.stop + 0x300
        m.cpu.mem_write(self.attach_stub, b'\xc3')
        # 内存搬移是 CRT 边界；列表中的逐项查询、删除次序和回调均保留原指令。
        for address, code in ((0x402180, 'c3'), (0xBC3B90, 'c3'), (0xBC3C70, 'c3'),
                (0xBC3BF0, 'c20800'), (0x57A640, 'c20400'), (0x578520, 'c20800'),
                (0xC5A890, '56578b7c240c8b7424108b4c24148bc7f3a45f5ec3')):
            m.cpu.mem_write(address, bytes.fromhex(code))
        m.cpu.hook_add(UC_HOOK_CODE, self.record)

    def call(self, entry, receiver, *args):
        """只接受原函数真实返回，不以执行上限耗尽作为完成。"""
        value = self.m.call(entry, receiver, *args)
        assert self.m.cpu.reg_read(UC_X86_REG_EIP) == self.m.stop, hex(entry)
        return value

    def record(self, cpu, address, size, user):
        """动态返回值从数据字段读取，循环中不改任何已经翻译的 stub 指令。"""
        m = self.m
        sp, receiver = cpu.reg_read(UC_X86_REG_ESP), cpu.reg_read(UC_X86_REG_ECX)
        if address in self.virtual:
            slot, count = self.virtual[address]
            args = [m.read(sp + 4 + i * 4) for i in range(count)]
            self.calls.append([hex(slot), args])
            if slot == 0x3E8:
                cpu.reg_write(UC_X86_REG_EAX, self.manager)
            elif slot == 0x300:
                cpu.reg_write(UC_X86_REG_EAX, int(self.override))
            elif slot == 0x304:
                cpu.reg_write(UC_X86_REG_EAX, 1)
            elif slot == 0x2FC:
                self.override = bool(args[0])
        elif address == 0x402180:
            assert receiver in self.duration, hex(receiver)
            cpu.reg_write(UC_X86_REG_EAX, self.duration[receiver])
        elif address == 0xBC3B90:
            assert receiver in self.starts, hex(receiver)
            cpu.reg_write(UC_X86_REG_EAX, (self.now - self.starts[receiver]) & 0xFFFFFFFF)
        elif address == 0xBC3C70:
            self.starts[receiver] = self.now
        elif address == 0x57A640:
            value = m.read(m.read(sp + 4))
            end = m.read(receiver + 8)
            assert end < self.vector + 0x100
            m.write(end, value)
            m.write(receiver + 8, end + 4)
        elif address == 0x578520:
            m.write(m.read(sp + 4), self.sentinel)
        elif address == self.attach_stub:
            m.write(receiver + 0x70, 0)
            self.calls.append(['attach', [receiver]])

    def create(self, index, duration, category, now, source=None):
        """完整 578F40 执行类别表查询、原替换回调、时钟重启与登记。"""
        m = self.m
        app, table = m.manager + 0xA000 + index * 0x200, m.manager + 0xC000 + index * 0x100
        if m.read(app) == 0:
            m.cpu.mem_write(table, bytes(m.cpu.mem_read(0xDCF334, 0x94)))
            m.write(table + 0x1C, self.attach_stub)
            m.write(app, table)
            m.write(app + 0x3C, 0)
        self.now = now
        self.duration[app + 0x40] = duration
        self.call(0x578F40, app, self.actor, source or self.actor, 1, 0, category, -1, 0)
        assert m.read(app + 0x4C) == self.manager
        assert m.read(app + 0x5C) == category
        assert bytes(m.cpu.mem_read(app + 0x50, 1)) == b'\x01'
        assert self.instances().count(app) == 1
        return app

    def instances(self):
        """读取原管理器实际向量，作为有效实例与移除结果。"""
        m = self.m
        return [m.read(p) for p in range(m.read(self.manager + 4), m.read(self.manager + 8), 4)]

    def tick(self, now):
        """完整 579E40 先更新全部有效项，再经完整 579D00 解除失效项。"""
        self.now = now
        self.calls.clear()
        self.call(0x579E40, self.manager)
        return dict(now=now, instances=self.instances(), armored=self.override, calls=list(self.calls))

    def departed(self, source):
        """完整 579780 → 578DA0 仅清来源，原实例与初始时钟保留。"""
        before = {app: (self.m.read(app + 4), self.starts[app + 8]) for app in self.instances()}
        self.call(0x579780, self.manager, source)
        for app in self.instances():
            assert before[app] == (self.m.read(app + 4), self.starts[app + 8])
            assert self.m.read(app + 0x38) != source
        return [dict(app=app, source=self.m.read(app + 0x38), start=self.starts[app + 8]) for app in self.instances()]


def execution_evidence():
    """涵盖无限期限、零时钟、相邻期限、同时过期、同类替换与来源注销。"""
    results = []
    for ends in ((0, 200), (100, 200), (200, 100), (100, 100)):
        o = LifecycleOracle()
        a = o.create(0, ends[0], 0, 0)
        b = o.create(1, ends[1], 3, 0)
        states = [o.tick(t) for t in (0, 1, 99, 100, 101, 199, 200, 201)]
        assert states[0]['armored']
        if ends == (100, 200):
            assert not states[3]['armored'] and states[4]['armored']
        results.append(dict(durations=list(ends), objects=[a,b], states=states))
    o = LifecycleOracle()
    a = o.create(0, 1000, 0, 10)
    b = o.create(1, 2000, 3, 10)
    o.tick(11)
    departed = o.departed(o.actor)
    assert o.instances() == [a,b]
    states = [o.tick(t) for t in (999, 1009, 1010, 1011, 2009, 2010)]
    assert a in states[1]['instances'] and a not in states[2]['instances']
    results.append(dict(kind='source-departure', departed=departed, states=states))
    o = LifecycleOracle()
    a = o.create(0, 1000, 0, 10)
    b = o.create(1, 2000, 3, 10)
    o.tick(11)
    c = o.create(2, 3000, 3, 100)
    assert o.instances() == [a,c] and o.m.read(b + 0x4C) == 0
    assert not o.override
    state = o.tick(101)
    assert state['armored']
    results.append(dict(kind='category-replacement', before=b, after=c, state=state))
    # FD63D8 类别零不限个数，两个 EQU 来源不折成一个最长期限。
    o = LifecycleOracle()
    a = o.create(0, 100, 0, 10)
    b = o.create(1, 200, 0, 10)
    assert o.instances() == [a,b]
    results.append(dict(kind='unlimited-equipment', objects=[a,b], states=[o.tick(t) for t in (11,110,111,210)]))
    o = LifecycleOracle()
    a = o.create(0, 1000, 0, 10)
    b = o.create(1, 2000, 3, 10)
    o.tick(11)
    before = bytes(o.m.cpu.mem_read(b, 0x94))
    o.call(0x4CD500, o.manager)
    assert bytes(o.m.cpu.mem_read(b, 0x94)) == before
    assert o.instances() == [a,b]
    results.append(dict(kind='death-callback', callback=hex(o.m.read(0xDCF334+0x40)),
        state=o.tick(1009)))
    return dict(exe_sha256=hashlib.sha256((ROOT/'raw-exe/DNF.exe').read_bytes()).hexdigest(),
        scope='完整578F40/57A020/579E40/578EA0/5BB7B0/579D00/5BBA50/579780/578DA0；CRT向量搬移、追加与空关联表查找为标准容器边界；配置数值getter、时钟和资源attach为外部边界。未执行5504B0完整世界重建。',
        category_limits={str(i):LifecycleOracle().m.read(0xFD63D8+i*4) for i in (0,3)},
        room_callbacks={hex(slot):hex(o.m.read(0xDF2044+slot)) for slot in (0x10,0x5C,0x164,0x168)},
        death_callbacks={name:dict(vtable=hex(table),callback=hex(o.m.read(table+0x40)))
            for name,table in (('IRDAppendage',0xD1FDAC),('CNChangeStatus',0xD20144),
                               ('CNSuperArmor',0xD1FF8C),('CNSuperArmorForFighter',0xDCF334))},
        common_buff_factories={'175':'4770B0 -> D20144','176':'4F5920 -> D20144','180':'4725A0 -> D1FDAC'},
        scenarios=results)


def evidence():
    """在原指令执行结果之外按历史次序计算全部反编译文本摘要。"""
    result = execution_evidence()
    scenarios = result.pop('scenarios')
    result['room_function_sources'] = {
        name:hashlib.sha256((ROOT/'artifacts/noirpera/native/c'/f'{name}.c').read_bytes()).hexdigest()
        for name in ('005504b0','0051daa0','0051f090','006d8a80','004d3ce0','004bdb60','004fc320',
                     '004083e0','006e17f0','004db0d0','004a5fe0','006f89a0','004d2000','004e5f70','004c2700','00579780','00578da0')
    }
    result['scenarios'] = scenarios
    return result


def split_room_evidence():
    """读取 4D3D17 尾跳两侧的机器码与 18 个入口的独立导出。绝不从期待摘要填充实测结果。"""
    from exe_disasm import load_pe
    pe, _, _, off = load_pe(ROOT / 'raw-exe/DNF.exe')
    if pe[off(0x4d3d17)] != 0xe9 or 0x4d3d1c + struct.unpack_from('<i', pe, off(0x4d3d18))[0] != 0x4e5c50:
        raise ValueError('4D3D17 不再尾跳到 4E5C50')
    code = {}
    for start, end in ((0x4d3ce0, 0x4d3d1c), (0x4e5c50, 0x4e5f63)):
        code[f'{start:08x}'] = dict(end_exclusive=f'{end:08x}',
            code_sha256=hashlib.sha256(pe[off(start):off(end)]).hexdigest())
    folder = ROOT / 'artifacts/noirpera/native/room'
    if not folder.is_dir():
        raise FileNotFoundError('请先运行 tools/export_super_armor_room.py 导出同版的 18 个入口')
    sources = {p.stem: hashlib.sha256(p.read_bytes()).hexdigest() for p in folder.glob('*.c')}
    for key, item in code.items():
        item['decompiled_lf_sha256'] = sources.pop(key)
    return code, sources


if __name__ == '__main__':
    print(json.dumps(evidence(), indent=2, ensure_ascii=False))
