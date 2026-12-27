"""同版本原 938670、9388C0、524430 与 PVF 参数的离线对照。"""
from pathlib import Path
import struct
import re
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_ECX, UC_X86_REG_EIP,
                               UC_X86_REG_ESI, UC_X86_REG_ESP)
from reference_attack_info_exe import OriginalAttackInfo
from reference_pvf import Archive


class OriginalActiveStatus(OriginalAttackInfo):
    """提供 PVF 数值、角色等级和私有存储。状态分派、向量写入、等级换算执行原 EXE。"""
    def __init__(self, actor_level=1):
        """表的地址取自 937F20、937FC0 和 938670。"""
        super().__init__()
        pvf = Archive.open(Path(__file__).resolve().parents[1] / 'dnf-client/Script.pvf')
        raw = pvf.read('etc/activestatustable_ex.etc').decode('ascii')

        def values(name):
            """独立获取标签下连续的原数值。"""
            return re.split(r'\[', raw.split('['+name+']')[1])[0].split()

        self.protect(0x114f790, int(values('active status max level')[0]))
        for i, value in enumerate(values('active status duration')):
            self.protect(0x114f7a0 + 8*i, int(value))
        for addr, name in [(0x114f0b0, 'active status power 1'), (0x114f1e8, 'active status etc parameters')]:
            for i, value in enumerate(values(name)):
                self.cpu.mem_write(addr + i*8, struct.pack('<f', float(value)))
        for entry, addr, name in ((0x8b3078, 0x114f830, 'active status level rate'),
                                  (0x8b30b1, 0x114f1dc, 'active status level absolute rate')):
            self.load_rate(entry, addr, int(values(name)[0]))

        # 普通场景，来源和目标共用同一角色。外部对象查询和临时内存释放不替换状态计算。
        self.write_i(0x108bdd8, 0x20b7000)
        self.protect(0x20b7018, 0)
        for offset in range(0x4b8, 0x540, 8):
            self.protect(self.attributes + offset - 0x90, 0)
            self.protect(self.attributes + offset, 0)
        self.write_i(self.actor_table+0x1dc, self.code+0x3500)
        self.cpu.mem_write(self.code+0x3500, b'\xb8' + struct.pack('<I', actor_level) + b'\xc3')
        self.cpu.mem_write(0xbd4970, bytes.fromhex('c20400'))
        self.cpu.mem_write(0xbd4fc0, bytes.fromhex('c3'))
        self.cpu.mem_write(0xc5abe3, bytes.fromhex('c3'))

    def load_rate(self, entry, addr, integer):
        """从 899580 的返回值执行到 404540 入参，保留 D15FF4 的单精度常量和 8B314B 的写回精度。"""
        frame = 0x200e000
        self.cpu.reg_write(UC_X86_REG_EBP, frame)
        self.cpu.reg_write(UC_X86_REG_ESP, frame - 0x300)
        self.cpu.reg_write(UC_X86_REG_EAX, integer)
        self.cpu.emu_start(entry, 0x8b314e, count=20)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == 0x8b314e
        assert self.cpu.reg_read(UC_X86_REG_ECX) == addr
        pointer = self.read_i(self.cpu.reg_read(UC_X86_REG_ESP))
        assert pointer == frame - 0x10
        self.cpu.mem_write(addr, bytes(self.cpu.mem_read(pointer, 4)))

    def request_duration(self, kind, level, duration):
        """普通角色 +368(3) 提供零装备加值，原循环决定哪些槽在等级差换算前调整。"""
        frame = 0x200e000
        self.cpu.reg_write(UC_X86_REG_EBP, frame)
        self.cpu.reg_write(UC_X86_REG_ESP, frame - 0x300)
        self.cpu.reg_write(UC_X86_REG_ESI, self.actor)
        self.write_i(frame + 8, kind)
        self.write_i(frame + 0xc, level)
        self.write_i(frame + 0x18, duration)
        self.cpu.emu_start(0x4bfa50, 0x4bfac6, count=2000)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == 0x4bfac6
        return self.read_i(frame + 0x18)

    def generate(self, kind, level):
        """按普通角色的对象标记调用时长和专有参数函数。"""
        vec = self.allocate(16)
        duration = self.call(0x938670, [kind, level, 0x111, 1, 1])
        self.call(0x9388c0, [kind, level, 0, vec, 0])
        duration = self.request_duration(kind, level, duration)
        out = self.allocate(16)
        pair = self.allocate(8)
        self.write_i(pair, level)
        self.write_i(pair+4, duration)
        self.call(0x524430, [out, kind, self.actor, self.actor, vec, pair, pair+4])
        return self.read_i(pair+4), self.contents(out)

    def contents(self, vec):
        """用原 402180 校验原生向量的双副本。"""
        a, b = struct.unpack('<II', self.cpu.mem_read(vec+4, 8))
        return [self.call(0x402180, [], receiver=i) for i in range(a,b,8)]
