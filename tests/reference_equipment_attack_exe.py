"""隔离执行原 EQU 元素枚举和 463730；保护数值、元素树及单精度运算仍运行原指令。"""
import struct

from reference_attack_info_exe import OriginalAttackInfo
from exe_disasm import ROOT, load_pe


class OriginalEquipmentAttack(OriginalAttackInfo):
    """复用原 ATK 词元与分配边界，不在 Python 重写元素追加或命中修正公式。"""

    def __init__(self):
        """恢复父夹具替换过的保护浮点 getter，读取和相加都核对原双副本。"""
        super().__init__()
        raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
        self.cpu.mem_write(0x438b60, raw[offset(0x438b60):offset(0x438bcc)])
        # AD7F30 的堆分配转到已有的私有分配器，覆盖字段仍由原指令写入。
        self.cpu.mem_write(0x401e80, b'\xe9' + struct.pack('<i', 0xc487d4 - 0x401e85))

    def equipment_clock(self, duration, attempts):
        """原 45A270 和 45A2C0 读写同一实例，只替代持有者查询和 BC3B90 毫秒输入。"""
        address = self.allocate(0x8a0)
        table = self.allocate(0x12c)
        self.write_i(address, table)
        self.write_i(table + 0x128, self.code + 0xe60)
        self.cpu.mem_write(self.code + 0xe60, b'\xb8' + struct.pack('<I', self.actor) + b'\xc3')
        self.write_i(address + 0x894, duration)
        self.write_i(address + 0x898, -1)
        blocked = []
        for now, mark in attempts:
            self.write_i(0x20c7020, now)
            blocked.append(bool(self.call(0x45a270, [], address) & 255))
            if mark:
                self.call(0x45a2c0, [], address)
        return blocked

    def axis_modifier(self, y):
        """只代替角色取槽接口。4DC350 仍遍历 23 槽并调用原 +FC 与保护浮点 getter。"""
        old = bytes(self.cpu.mem_read(self.actor_table + 0x44c, 4))
        slots = self.actor + 0x1db0
        saved = bytes(self.cpu.mem_read(slots, 23*4))
        try:
            self.cpu.mem_write(self.code + 0xe40, bytes.fromhex('8b442404 8b8481b01d0000 c20400'))
            self.write_i(self.actor_table + 0x44c, self.code + 0xe40)
            self.cpu.mem_write(slots, bytes(23*4))
            if y is not None:
                weapon = self.allocate(0x400)
                self.write_i(slots + 9*4, weapon)
                self.write_i(weapon, 0xd4291c)
                self.protect(weapon + 0x170 + 0x1c8, struct.unpack('<I', struct.pack('<f', y))[0])
            return self.call(0x4dc350, [1], self.actor, floating=True)
        finally:
            self.cpu.mem_write(slots, saved)
            self.cpu.mem_write(self.actor_table + 0x44c, old)

    def element(self, text):
        """直接执行 ATK 和 EQU 共用的 899A30 原比较链，字符串只是受控输入。"""
        address = 0x20a0000
        self.cpu.mem_write(address, (text + '\0').encode('utf-16le'))
        return self.call(0x899a30, [address])

    def condition_element(self, text):
        """8D0AD0 使用原宽字符串布局，区分条件名与 ATK 的带括号名称。"""
        self.write_string(0x20a0000, text)
        return self.call(0x8d0ad0, [0x20a0000])

    def enchant(self, tokens, element, duration, elapsed):
        """执行模式 2 的原初始化、帧更新、附加对象遍历及着色，提供固定系统时钟和一个已挂接对象。"""
        self.install(tokens)
        effect = self.allocate(0xb8)
        self.cpu.mem_write(effect, bytes(0xb8))
        self.write_i(effect, 0xd201ec)
        for offset in (0x40, 0x74, 0x7c, 0x84, 0x8c):
            self.protect(effect + offset, 0)
        self.call(0x5b7a90, [], effect)
        self.write_i(0x20c7020, 0)
        self.write_i(0x10285e8, 87654321)
        self.cpu.mem_write(self.code + 0xe00, bytes.fromhex('31c0 c3'))
        self.write_i(0xd015f8, self.code + 0xe00)
        self.call(0x5b7bc0, [duration, element, 2], effect)
        self.call(0x4712a0, [1], effect)
        self.write_i(0x20c7020, elapsed)
        self.call(0x5b84f0, [], effect)
        self.write_vector(self.actor + 0x1b90, [effect], 4, self.write_i)
        self.call(0x4c5bd0, [self.attack], self.actor + 0x1b90)
        color = None
        if self.read_i(effect + 0x98) and self.call(0x4712b0, [], effect) & 255:
            layer = self.allocate(0x170)
            self.write_i(layer + 0x12c, 0)
            self.call(0x5b78c0, [layer], effect)
            override = self.read_i(layer + 0x12c)
            rgb = self.read_i(override + 12)
            color = [self.read_i(override + 4), [rgb & 255, (rgb >> 8) & 255,
                                                (rgb >> 16) & 255, self.read_i(override + 16) >> 24 & 255]]
        return self.read_i(effect + 0x9c), self.snapshot()['elemental_properties'], color

    def evaluate(self, tokens, sources):
        """每次从原 ATK 装载副本开始，再顺序执行各部位的原完整公共追加函数。"""
        self.install(tokens)
        for source in sources:
            instance = self.allocate(0x800)
            ability = self.allocate(0x340)
            # 反复装载 ATK 会复用上一个用例的堆块，清除可选攻击标志。
            self.cpu.mem_write(ability, bytes(0x340))
            self.write_i(instance + 0x124, source['slot'])
            self.write_i(instance + 0x750, 0)
            if source.get('weakness') is not None:
                extra = self.allocate(0x200)
                self.write_i(instance + 0x750, extra)
                for i, v in enumerate(source['weakness']):
                    self.protect(extra + 0x120 + 8*i, struct.unpack('<I', struct.pack('<f', v))[0])
            element = source.get('elemental_property')
            self.write_i(ability + 0x200, 4 if element is None else element)
            self.write_i(ability + 0x204, 18)
            self.protect(ability + 0x2ec, source.get('push_aside', 0) & 0xffffffff)
            self.protect(ability + 0x2f4, source.get('lift_up', 0) & 0xffffffff)
            for offset in (0x2fc, 0x308, 0x310, 0x318):
                value = source['stuck'] if offset == 0x2fc else 0.
                bits, = struct.unpack('<I', struct.pack('<f', value))
                self.protect(ability + offset, bits)
            self.call(0x463730, [ability, self.attack], receiver=instance)
        return self.snapshot()

    def hp_rate(self, hp, maximum, points):
        """执行原 45A2F0，参数次序按 5A9F25 的压栈顺序还原。"""
        values = [points[i] for i in (0, 2, 1, 3)]
        args = struct.unpack('<4I', struct.pack('<4f', *values))
        return self.call(0x45a2f0, [hp, maximum, *args], floating=True)

    def status_values(self, status, duration, power, bonus):
        """执行原时长换算、异常参数槽选择和实例倍率。输入为已经汇总的施加者加值。"""
        from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_ESP, UC_X86_REG_EAX,
                                       UC_X86_REG_FPCW)
        frame = 0x200e000
        self.cpu.reg_write(UC_X86_REG_EBP, frame)
        self.cpu.reg_write(UC_X86_REG_ESP, frame - 0x300)
        self.cpu.reg_write(UC_X86_REG_FPCW, 0x27f)
        self.cpu.reg_write(UC_X86_REG_EAX, 0)
        self.write_i(frame + 0x18, duration)
        self.cpu.emu_start(0x4bfa97, 0x4bfab4, count=1000)
        time = self.read_i(frame + 0x18)
        index = self.call(0x8cfe40, [status])
        assert 0 <= index < 5
        self.protect(self.attributes + 0x548 + 8 * index, bonus)
        modifier = self.call(0x525380, [index], self.attributes)
        value = self.allocate(8)
        self.protect(value, power)
        self.cpu.reg_write(UC_X86_REG_EBP, frame)
        self.cpu.reg_write(UC_X86_REG_ESP, frame - 0x300)
        self.cpu.reg_write(UC_X86_REG_EAX, modifier)
        self.write_i(frame - 0xb4, value)
        self.cpu.emu_start(0x52521a, 0x525254, count=1000)
        return time, self.call(0x402180, [], value)

    def weakness(self, seed, hp, monster):
        """原 4F92F0 概率和 4FD37A 伤害分支。只替换生命 getter 和目标 RTTI 查询。"""
        from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_ESP, UC_X86_REG_EBX)
        self.write_i(0x108c6e8, self.actor - 0x10a498 + 0x4000)
        self.write_i(self.actor + 0x4000, seed)
        if not (self.call(0x4f92f0, [self.attack]) & 255):
            return None
        self.cpu.mem_write(self.code + 0xe10, b'\xb8' + struct.pack('<i', hp) + b'\xc3')
        self.cpu.ctl_remove_cache(self.code + 0xe10, self.code + 0xe16)
        self.write_i(self.actor_table + 0x240, self.code + 0xe10)
        if monster is not None:
            self.write_i(self.actor + 0x2268, monster[0])
            self.write_i(self.actor + 0x26bc, int(monster[1]))
        old = bytes(self.cpu.mem_read(0xc5ba03, 6))
        try:
            self.cpu.mem_write(0xc5ba03, b'\xb8' + struct.pack('<I', self.actor if monster else 0) + b'\xc3')
            self.cpu.ctl_remove_cache(0xc5ba03, 0xc5ba09)
            frame = 0x200e000
            self.cpu.reg_write(UC_X86_REG_EBP, frame)
            self.cpu.reg_write(UC_X86_REG_ESP, frame - 0x300)
            self.cpu.reg_write(UC_X86_REG_EBX, self.attack)
            self.write_i(frame + 0x14, self.actor)
            self.cpu.emu_start(0x4fd37a, 0x4fd42e, count=10000)
            return self.read_i(frame - 0x2c)
        finally:
            self.cpu.mem_write(0xc5ba03, old)
            self.cpu.ctl_remove_cache(0xc5ba03, 0xc5ba09)
