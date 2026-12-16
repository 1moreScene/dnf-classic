"""同版本原 938670、9388C0、524430 与 PVF 参数的离线对照。"""
from pathlib import Path
import struct
import re
from reference_attack_info_exe import OriginalAttackInfo
from reference_pvf import Archive


class OriginalActiveStatus(OriginalAttackInfo):
    """提供 PVF 数值、角色等级和私有存储。状态分派、向量写入、等级换算执行原 EXE。"""
    def __init__(self):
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
        for addr, name in [(0x114f830, 'active status level rate'), (0x114f1dc, 'active status level absolute rate')]:
            self.cpu.mem_write(addr, struct.pack('<f', int(values(name)[0])*0.01))

        # 普通场景，来源和目标均为 1 级。外部对象查询和临时内存释放不替换状态计算。
        self.write_i(0x108bdd8, 0x20b7000)
        self.protect(0x20b7018, 0)
        self.write_i(self.actor_table+0x1dc, self.code+0x3500)
        self.cpu.mem_write(self.code+0x3500, bytes.fromhex('b801000000 c3'))
        self.cpu.mem_write(0xbd4970, bytes.fromhex('c20400'))
        self.cpu.mem_write(0xbd4fc0, bytes.fromhex('c3'))
        self.cpu.mem_write(0xc5abe3, bytes.fromhex('c3'))

    def generate(self, kind, level):
        """按普通角色的对象标记调用时长和专有参数函数。"""
        vec = self.allocate(16)
        duration = self.call(0x938670, [kind, level, 0x111, 1, 1])
        self.call(0x9388c0, [kind, level, 0, vec, 0])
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
