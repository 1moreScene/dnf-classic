"""在 Unicorn 的私有映像中复查进图读写和通道方向，不运行客户端进程。"""
from contextlib import closing
import mysql_database
import struct

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
                               UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP)
from reference_physics_exe import OriginalPhysics


def loading_data(root, name):
    """仅查询指定角色的货币和技能槽，避免将不同队员的数据合并。"""
    with closing(mysql_database.Session(root / 'characters.json')) as db:
        character, *currency = db.execute(
            'SELECT character_id,gold,revival_coins,win_points FROM character_progress '
            'JOIN characters USING(character_id) WHERE name=?', (name,)).fetchone()
        skills = db.execute('SELECT slot_index,skill_id,level FROM character_skills '
                            'JOIN character_skill_slots USING(character_id,skill_id) '
                            'WHERE character_id=? AND level>0', (character,)).fetchall()
    return currency, skills


class DungeonMachine(OriginalPhysics):
    """复用既有 PE 映射和固定版本校验，只提供外部输入，不重写字段读取器。"""

    def __init__(self):
        """接管最底层的缓冲区追加操作，保留命令头构造和原 B3CB00。"""
        super().__init__()
        self.bp = 0x200D000
        self.write_i(0x11646B0, self.obj)
        self.write_i(self.obj + 8, 1)
        self.write_i(self.owner + 0x28, self.table)
        self.cpu.mem_write(0xB80E70, bytes.fromhex('31c0 c20800'))
        self.cpu.hook_add(UC_HOOK_CODE, self.record, begin=0xB80E70, end=0xB80E70)

    def record(self, cpu, address, size, data):
        """拷出 B80E70 的实际指针和长度所指的数据。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        self.parts.append(bytes(cpu.mem_read(self.read_i(sp + 4), self.read_i(sp + 8))))

    def run(self, start, end, edi=None, esi=None):
        """只执行指定区间及其调用，禁止超出指令预算或提前退出。"""
        for reg, value in ((UC_X86_REG_EBP, self.bp), (UC_X86_REG_ESP, self.bp - 0x2000),
                           (UC_X86_REG_EBX, 0), (UC_X86_REG_ESI, self.owner if esi is None else esi),
                           (UC_X86_REG_EDI, self.table if edi is None else edi)):
            self.cpu.reg_write(reg, value)
        self.cpu.emu_start(start, end, count=3000)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == end

    def fixed_clock(self, elapsed):
        """时间保存在独立数据页，每帧读内存，避免重用仿真器缓存的立即数。"""
        self.write_i(self.vector + 0x2000, elapsed)
        self.cpu.mem_write(0xBC3B90, b'\xa1' + struct.pack('<I', self.vector + 0x2000) + b'\xc3')

    def click(self, target, hover, accepted=True, enabled=True):
        """执行原选图的命中分派和取参，截取选择、发包和声音调用，外部时钟保持未超时。"""
        for offset in (0x18, 0x1c):
            ctrl = self.vector + 0x40 * (offset - 0x18)
            self.write_i(self.owner + offset, ctrl)
            self.write_i(ctrl + 0xc, offset)
            self.write_i(ctrl + 0x11, int(enabled))
        self.write_i(0x107F0A0, target)
        self.write_i(self.owner + 0x198, self.table)
        self.write_i(self.owner + 0x19c, self.table + 2 * 0x38)
        self.write_i(self.owner + 0x1a4, 1)
        self.cpu.mem_write(self.table + 0x38, struct.pack('<II', 11, 2))
        self.fixed_clock(0)
        self.cpu.mem_write(0xB23520, bytes.fromhex('c20800'))
        self.write_i(self.vector + 0x2004, int(accepted))
        self.cpu.mem_write(0xB23760, b'\xa1' + struct.pack('<I', self.vector + 0x2004) + bytes.fromhex('c20800'))
        self.cpu.mem_write(0x4498C0, b'\xc3')
        calls = []

        def capture(cpu, address, size, data):
            """从原压栈参数读取所选记录和 UTF-16 声音标签。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            arg = self.read_i(sp + 4)
            if address == 0x4498C0:
                calls.append(bytes(cpu.mem_read(arg, 48)).decode('utf-16le', 'replace').split('\0')[0])
            else:
                calls.append((address, arg, self.read_i(sp + 8)))

        hooks = [self.cpu.hook_add(UC_HOOK_CODE, capture, begin=addr, end=addr)
                 for addr in (0x4498C0, 0xB23520, 0xB23760)]
        try:
            self.run(0xB262B2, 0xB2637D, hover)
            return calls
        finally:
            for hook in hooks:
                self.cpu.hook_del(hook)

    def cutscene(self, stage, elapsed):
        """只替换地下城查询、绘制和时钟，执行原插图阶段判断、插值与浮点转整数。"""
        self.write_i(0x108C6F0, self.vector)
        self.write_i(self.vector + 0x195c, 0)
        self.write_i(self.obj + 0x88, self.table)
        self.write_i(self.owner + 0x140, stage)
        self.fixed_clock(elapsed)
        for addr, value in [(0x496C90, self.obj), (0x402180, 1500)]:
            self.cpu.mem_write(addr, b'\xb8' + struct.pack('<I', value) + b'\xc3')
        self.cpu.mem_write(0xBCBAF0, bytes.fromhex('c20c00'))
        self.cpu.mem_write(0xBC3BF0, bytes.fromhex('c20800'))
        self.cpu.mem_write(0xBC3C70, b'\xc3')
        self.cpu.reg_write(UC_X86_REG_ECX, self.owner)
        done = self.integer(0xB22920) & 255
        return self.read_i(self.owner + 0x140), self.read_i(self.vector + 0x195c), done

    def command(self, loading=False, selection=(1, 0, 0)):
        """注入选图参数或两个加载值 getter 的返回值，截取真正提交之前的原始明文。"""
        self.parts = []
        self.write_i(self.obj + 0x21C, 0)
        if loading:
            for address, value in ((0x936050, 0x82345678), (0x936560, 0xF1D2B394)):
                self.cpu.mem_write(address, b'\xb8' + struct.pack('<I', value) + b'\xc3')
            self.run(0xB2667D, 0xB266CA)
        else:
            index, difficulty, mode = selection
            self.write_i(self.bp + 8, index)
            self.write_i(self.bp + 12, difficulty)
            self.write_i(self.table + 0x1BC, mode)
            self.run(0xB2387E, 0xB238D3)
        assert len(self.parts[0]) == 13 and self.parts[0][0] == 1
        return struct.unpack_from('<H', self.parts[0], 1)[0], b''.join(self.parts[1:])

    def move_map(self, position, direction, actor=None):
        """在私有映像执行换房正文构造，保留原方向表、席位遍历、浮点转换及每次写入。"""
        self.parts = []
        self.write_i(self.obj + 0x21C, 0)
        self.write_i(self.table + 0x234, self.vector)
        self.write_i(self.vector + 0x98, position[0])
        self.write_i(self.vector + 0x9C, position[1])
        self.write_i(0x10DC134, self.owner if actor else 0)
        if actor:
            self.write_i(self.owner, self.owner_table)
            for i, n in enumerate(actor):
                stub = self.code + 0x300 + i * 16
                self.write_i(self.owner_table + 0x98 + i * 4, stub)
                self.cpu.mem_write(stub, b'\xb8' + struct.pack('<I', n) + b'\xc3')
        # 仅给定外部取值，原 490004 至 490011 自行处理低字。
        self.write_i(0xD0128C, self.code + 0x340)
        for addr, value in ((0xBD3C60, 0x1234), (self.code + 0x340, 11), (0x402180, 0)):
            self.cpu.mem_write(addr, b'\xb8' + struct.pack('<I', value) + b'\xc3')
        self.cpu.mem_write(0x404540, bytes.fromhex('c20400'))
        self.write_i(0x108BDD8, 0)
        base = self.vector + 0x1000
        self.write_i(0x1087390, base)
        for i in range(4):
            self.cpu.mem_write(base + 0x70*i + 0x54, struct.pack('<f', 700 + i + 0.75))
            self.cpu.mem_write(base + 0x70*i + 0x6C, struct.pack('<f', 80000 + i + 0.5))
        self.run(0x48FF0D, 0x49022D, esi=direction)
        assert [len(p) for p in self.parts] == [13, 1, 1, 4, 4, 2, 2, 2, 2, 2, 4, 4, 4, 4, 2]
        return struct.unpack_from('<H', self.parts[0], 1)[0], b''.join(self.parts[1:])

    def integer(self, address, *args):
        """向原辅助函数提供四字节参数，读取未替换的执行结果。"""
        self.cpu.mem_write(self.bp - 0x2000, struct.pack('<I' + 'I'*len(args), self.stop, *args))
        self.run(address, self.stop)
        return self.cpu.reg_read(UC_X86_REG_EAX)

    def inventory(self, currency, worn, main, mask):
        """隔离执行 936050、45AC10、92AEB0 和 92AEF0，提供物品实例和外部数值存储。"""
        bag, rows, equipped, storage = 0x2070000, 0x2071000, 0x2072000, 0x2073000
        self.write_i(0x10DC134, self.owner)
        self.write_i(self.owner, self.owner_table)
        self.write_i(0x108C6F4, bag)
        self.write_i(bag + 0x20, rows)
        self.cpu.mem_write(rows, bytes(256 * 4))
        self.cpu.mem_write(equipped, bytes(32 * 4))
        self.write_i(0x1298BC8, storage)
        self.write_i(0x1298BCC, 0)
        for addr, index, value in [(bag + 0x10, 0, 256), (self.obj + 0x220, 1, mask)]:
            self.write_i(addr, addr + index)
            self.write_i(addr + 4, index)
            for offset in (0x44, 0x48):
                base = storage + offset * 16
                self.write_i(storage + offset, base)
                self.write_i(base + 4 * index, (base + 4 * index) ^ value)
        self.write_i(self.owner_table + 0x44C, self.code + 0x900)
        self.cpu.mem_write(self.code + 0x900, bytes.fromhex('8b442404 8b0485') +
                           struct.pack('<I', equipped) + bytes.fromhex('c20400'))
        # 提供类型转换、数值读取和临时整数的构造析构，不替换循环、算术或条件分支。
        for addr, code in [(0xC5BA03, '8b442404 8b400c c3'), (0x402180, '8b01 c3'),
                           (0x402320, '8b442404 c20400'), (0x4020F0, 'c3'),
                           (0xBD4970, 'c20400'), (0xBD4FC0, 'c3')]:
            self.cpu.mem_write(addr, bytes.fromhex(code))
        for offset, code in [(0x18, '89c8 c3'), (0x34, '8b4110 c3'), (0x44, '8b4114 c20400'),
                             (0xC8, '89c8 c3'), (0xF8, '8d4118 c3'), (0x10C, '8d4120 c3')]:
            stub = self.code + 0x300 + offset * 3
            self.write_i(self.table + offset, stub)
            self.cpu.mem_write(stub, bytes.fromhex(code))
        objects = [(rows, (slot, slot, amount, None, 0)) for slot, amount in enumerate(currency)]
        objects.extend((equipped, row) for row in worn)
        objects.extend((rows, row) for row in main)
        for n, (array, (slot, item, count, attribute, last)) in enumerate(objects):
            obj = 0x2080000 + n * 0x900
            self.write_i(array + slot * 4, obj)
            self.write_i(obj, self.table)
            self.write_i(obj + 8, item)
            self.write_i(obj + 12, obj if attribute is not None else 0)
            self.write_i(obj + 16, count)
            self.write_i(obj + 20, int(attribute is None))
            self.write_i(obj + 24, slot)
            self.write_i(obj + 0x28, attribute or 0)
            self.write_i(obj + 0x38, last)
            self.write_i(obj + 0x134, last)
            self.write_i(obj + 0x810, -1)
            self.write_i(obj + 0x814, -1)
        self.write_i(self.bp - 0x2000, self.stop)
        self.cpu.reg_write(UC_X86_REG_ESP, self.bp - 0x2000)
        self.cpu.emu_start(0x936050, self.stop, count=30000)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == self.stop
        return self.cpu.reg_read(UC_X86_REG_EAX)

    def loading(self, currency, skills, mask):
        """模拟管理器和数值读取，保留原 936560、56AB50、56BA00 的完整查槽和累计循环。"""
        self.write_i(self.vector, 0)
        items = self.integer(0x92AEF0, self.vector, *currency, mask)
        manager, slots = self.vector + 0x100, self.vector + 0x200
        self.write_i(0x10DC134, self.owner)
        self.write_i(self.owner, self.owner_table)
        self.write_i(self.owner_table + 0x760, self.code + 0x900)
        self.cpu.mem_write(self.code + 0x900, b'\xb8' + struct.pack('<I', manager) + b'\xc3')
        self.write_i(manager, 222)
        self.write_i(manager + 8, slots)
        self.write_i(manager + 12, slots + 222 * 4)
        self.cpu.mem_write(slots, bytes(222 * 4))
        for slot, skill, level in skills:
            assert 0 <= slot < 222 and self.read_i(slots + slot * 4) == 0
            obj = 0x2070000 + slot * 0x400
            self.write_i(slots + slot * 4, obj)
            self.write_i(obj + 8, skill)
            self.write_i(obj + 0x314, level)
        self.write_i(self.obj + 0x220, mask)
        self.cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
        self.write_i(self.bp - 0x2000, self.stop)
        self.cpu.reg_write(UC_X86_REG_ESP, self.bp - 0x2000)
        self.cpu.emu_start(0x936560, self.stop, count=30000)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == self.stop
        return struct.pack('<II', items, self.cpu.reg_read(UC_X86_REG_EAX))

    def spawn(self, rect, footprint, seed, passable):
        """仅提供角色尺寸和通行回调，原 48F550 抽样，4A61A0 搜索合法位置。"""
        self.write_i(self.obj, self.table)
        for offset, value, tail in ((0x2C, 1, b'\xc2\x04\x00'), (0x208, footprint[0], b'\xc3'),
                                    (0x20C, footprint[1], b'\xc3')):
            addr = self.code + 0x300 + offset * 2
            self.write_i(self.table + offset, addr)
            self.cpu.mem_write(addr, b'\xb8' + struct.pack('<I', value) + tail)
        x, y, area, rng = (self.vector + v for v in (0, 4, 8, 24))
        self.cpu.mem_write(area, struct.pack('<4iI', *rect, seed))
        self.integer(0x48F550, x, y, area, self.obj, rng)

        def check(cpu, address, size, data):
            """只对原函数逐个查询的整数点返回是否可通行。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            cpu.reg_write(UC_X86_REG_EAX, int(passable(self.read_i(sp + 4), self.read_i(sp + 8))))

        stub = self.code + 0x900
        self.write_i(self.table + 0xb8, stub)
        self.cpu.mem_write(stub, b'\xc2\x0c\x00')
        hook = self.cpu.hook_add(UC_HOOK_CODE, check, begin=stub, end=stub)
        try:
            self.cpu.reg_write(UC_X86_REG_ECX, self.obj)
            ok = self.integer(0x4A61A0, x, y, self.read_i(x), self.read_i(y), 200, 0xffffffff, 3)
            assert ok & 255
            return [self.read_i(x), self.read_i(y), 0]
        finally:
            self.cpu.hook_del(hook)

    def directions(self):
        """注入普通地下城状态，保留 48FB40 的原分派表与方向位测试。"""
        self.cpu.mem_write(0x402180, bytes.fromhex('b803000000 c3'))
        rows = []
        for shape in range(16):
            self.write_i(self.obj + 0x238, shape)
            row = []
            for direction in range(4):
                sp = self.bp - 0x2000
                self.cpu.mem_write(sp, struct.pack('<II', self.stop, direction))
                self.cpu.reg_write(UC_X86_REG_ECX, self.obj)
                self.run(0x48FB40, self.stop)
                row.append(bool(self.cpu.reg_read(UC_X86_REG_EAX) & 255))
            rows.append(row)
        return rows

    def packet(self, body, spans):
        """用真实 BC8210/BC8250/BC82A0 和全局读游标，在原日志调用前采集压栈参数。"""
        self.cpu.mem_write(self.vector, body)
        self.write_i(0x118C750, self.vector)
        self.write_i(0x118C754, len(body))
        rows = []
        for start, end, count in spans:
            self.run(start, end)
            if count:
                sp = self.cpu.reg_read(UC_X86_REG_ESP)
                rows.append(struct.unpack('<' + 'I' * count, self.cpu.mem_read(sp, count * 4)))
        assert self.read_i(0x118C754) == 0 and self.read_i(0x118C750) == self.vector + len(body)
        return rows

    def dungeon_info(self, body):
        """跳过实际迷宫分配，分别执行通知 28 两段取值。"""
        rows = self.packet(body, [(0x429D0F, 0x429D99, 5), (0x429E32, 0x429E5A, 0)])
        return (*rows[0], self.read_i(self.bp - 0x12B) & 255, self.read_i(self.bp - 0x151) & 255)

    def start_map(self, body):
        """一个非空怪物和物品样本，跳过分配器和世界对象构造，保留真实字段读取与栈参数。"""
        rows = self.packet(body, [(0x42A365, 0x42A3D9, 4), (0x42A464, 0x42A49A, 2),
                                  (0x42A560, 0x42A617, 7), (0x42A712, 0x42A720, 0),
                                  (0x42A752, 0x42A80A, 7), (0x42A888, 0x42A894, 0)])
        return (rows, self.read_i(0x108C651) & 255, self.read_i(self.bp - 0x8FC) & 65535,
                self.read_i(self.bp - 0x7B) & 255, self.read_i(0x108C72A) & 255)
