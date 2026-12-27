"""直接执行 23067 的状态、附层、声源、三组碎片、六组火焰及命中回调。"""
import struct
import unittest
from pathlib import Path

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_ESP, UC_X86_REG_EBP, UC_X86_REG_ESI
from reference_pvf import Archive
from reference_ani import parse
from reference_skill_exe import OriginalSkills


class WitchPluto(unittest.TestCase):
    """场景、控制席、图形生成器和 ANI 仅提供接口，保留状态分派、坐标、组索引和时间比较。"""

    def setUp(self):
        """从 D879AC 读取实际入口。只为外部对象及状态提交安装空返回接口。"""
        m = self.m = OriginalSkills()
        self.obj, self.ani, scene, camera = [m.actor+i for i in (0x1000, 0x2000, 0x2400, 0x2600)]
        obj = self.obj
        self.entry = {i: m.read_i(0xd879ac+i) for i in (0xb0, 0x118, 0x194, 0x238, 0x268)}
        self.assertEqual(self.entry, {0xb0: 0x4084f0, 0x118: 0x4a5f60, 0x194: 0x69eb00,
                                     0x238: 0x69ee00, 0x268: 0x69eaa0})
        self.calls = []
        self.hooks = {}
        for ix, (slot, code) in enumerate({
            0xc: 'c20400', 0x1c: '8bc1c3', 0x28: 'c20c00', 0x2c: '8b4150c20400',
            0x38: '8b4120c3', 0x5c: '8b44240431d2895004895008c20400', 0x60: '8b81d4000000c3',
            0x80: 'b8'+struct.pack('<I', self.ani).hex()+'c20400',
            0x98: '8b4140c3', 0x9c: '8b4144c3', 0xa0: '8b4148c3', 0xcc: '8b414cc3',
            0xfc: 'c20400', 0x104: 'c22800', 0x108: 'c20400', 0x118: 'c21000',
            0x170: 'c20400', 0x198: '8b4154c3', 0x23c: '8b4158c3', 0x2a0: 'c21400',
            0x428: 'c21c00', 0x434: '8b4154c20400',
        }.items()):
            fn = m.code+0x4000+16*ix
            m.write_i(m.actor_table+slot, fn)
            m.cpu.mem_write(fn, bytes.fromhex(code))
            self.hooks[fn] = slot
        m.write_i(m.actor_table+0xb0, self.entry[0xb0])
        for fn, code in {0x4aa9e0: 'c21000', 0xad9bc0: 'c20400', 0xadabe0: 'c3', 0x520160: 'c21400',
                         0x548e20: 'c20800', 0xc5ba03: '8b442404c3', 0x4aae90: 'c3',
                         0x4aa6d0: 'c20c00', 0x735a10: 'c3', 0x54a540: 'c22400'}.items():
            m.cpu.mem_write(fn, bytes.fromhex(code))
            self.hooks[fn] = fn
        for offset, value in [(0, m.actor_table), (0x40, 420), (0x44, 230), (0x48, 14),
                              (0x54, m.actor), (0xd4, scene), (0xd8, self.ani)]:
            m.write_i(obj+offset, value)
        m.write_i(scene+0x114, camera)
        m.write_i(camera+0x48, m.actor)
        m.write_i(m.actor+0x58, 45)
        self.streams = [m.actor+0x3000+0x80*i for i in range(27)]
        for i, node in enumerate(self.streams):
            m.write_i(node, m.actor_table)
            if i < 3:
                m.write_i(obj+0x884+i*4, node)
            else:
                group, part = divmod(i-3, 4)
                pointer = m.actor+0x2800+0x18*group
                m.write_i(obj+0x890+group*4, pointer)
                m.write_i(pointer+8+part*4, node)

        def record(cpu, address, size, user):
            """记录原指令序列向即时接口提交的 this 和原始栈参数，保留原 +B0 与 6B8810。"""
            slot = self.hooks.get(address)
            if slot is not None:
                sp = cpu.reg_read(UC_X86_REG_ESP)
                self.calls.append((slot, cpu.reg_read(UC_X86_REG_ECX),
                                   struct.unpack('<10i', cpu.mem_read(sp+4, 40))))

        m.cpu.hook_add(UC_HOOK_CODE, record)

    def args(self, slot, count):
        """按调用次序取指定虚接口或函数的前若干个实参。"""
        return [values[:count] for s, _, values in self.calls if s == slot]

    def test_construction(self):
        """604530 传入实际固定伤害，69F220 创建三份独立 PTL，6B93A0 每组选择四份火焰。"""
        m, obj = self.m, self.obj
        for fn, code in {0x49c040: 'c20800', 0x401e80: 'c3', 0xc487d4: 'c3', 0xb305f0: 'c3',
                         0x4b07e0: '8bc1c20c00', 0x456850: '8bc1c20800'}.items():
            m.cpu.mem_write(fn, bytes.fromhex(code))
            self.hooks[fn] = fn

        def allocate(cpu, address, size, user):
            """为每个原始分配请求保留同尺寸的私有块。"""
            if address in (0x401e80, 0xc487d4):
                cpu.reg_write(UC_X86_REG_EAX, m.allocate(m.read_i(cpu.reg_read(UC_X86_REG_ESP)+4)))

        def wide(ptr):
            """读取 EXE 内存中的格式串和元素名。"""
            return bytes(m.cpu.mem_read(ptr, 160)).decode('utf-16-le').split('\0')[0]

        m.cpu.hook_add(UC_HOOK_CODE, allocate)
        m.protect(obj+0x5d8, 0)
        m.call(0x604530, [23067, 321], obj)
        self.assertEqual(m.read_i(obj), 0xd879ac)
        self.assertEqual(m.call(0x402180, [], obj+0x5d8), struct.unpack('<i', struct.pack('<f', 321.))[0])
        self.assertEqual(wide(0xdc6bb8), 'Particle/PlutoPunchDestroy%d.ptl')
        self.assertEqual(wide(0xdca140), 'PassiveObject/Common/Particle/%sExplosionParticle%d.ptl')
        self.assertEqual(wide(0xdc3c84), 'Fire')
        self.assertEqual(self.args(0xb305f0, 4), [(0, 0xdc6bb8, i, obj) for i in range(1, 4)] +
                         [(0, 0xdca140, 0xdc3c84, i) for i in range(1, 5)]*6)
        self.assertEqual(len(self.args(0x4b07e0, 3)), 3)
        self.assertEqual(len(self.args(0x456850, 2)), 24)
        for i in range(6):
            group = m.read_i(obj+0x890+4*i)
            rate, = struct.unpack('<f', m.cpu.mem_read(group+4, 4))
            self.assertAlmostEqual(rate, 1.1+0.1*i, places=6)
            self.assertEqual(len(set(struct.unpack('<4I', m.cpu.mem_read(group+8, 16)))), 4)

    def test_frames(self):
        """从同版脚本独立读取六份攻击动画的声音、攻击框及自然时长。"""
        pvf = Archive.open(Path(__file__).resolve().parents[1]/'dnf-client/Script.pvf')
        durations, boxes, sounds = [], [], []
        for slot in range(1, 7):
            path = 'passiveobject/character/mage/animation/plutopunch/attack%d.ani' % slot
            frames = parse(pvf.read(path))['frames']
            time = 0
            for i, frame in enumerate(frames):
                for entry in frame['boxes']:
                    if entry['code'] == 15:
                        boxes.append((slot, i, entry['value']['value']))
                for item in frame['parameters']:
                    if item['code'] == 12:
                        time += item['value']['value']
                    if item['code'] == 16:
                        sounds.append((slot, i, item['value']['value']['text']))
            durations.append(time)
        self.assertEqual(durations, [1040, 1480, 560, 1040, 1480, 560])
        self.assertEqual(boxes, [(1, 2, [0, -75, -40, 470, 150, 240]),
                                 (1, 3, [165, -75, -40, 438, 150, 240])])
        self.assertEqual(sounds, [(1, 2, 'FCRAFT_PLUTO_PUNCH')])

    def test_attack(self):
        """原 +B0 的 300 传到 +16C。第 2 帧只通知一次，角色退场不截断拳击。"""
        m, obj = self.m, self.obj
        m.write_i(obj+0x7f4, 3)
        m.write_i(obj+0x87c, 5000)
        for now in [3999, 4000, 4999, 5000]:
            m.write_i(m.attributes+0x20, now)
            m.call(self.entry[0x194], [], obj)
            self.assertEqual(self.args(0x118, 1), [(0xdc6b38,)] if now >= 4000 else [])
            self.assertEqual(self.args(0x2a0, 1), [(4,)] if now == 5000 else [])
        self.calls.clear()
        m.call(self.entry[0x238], [4, 0, 1, 1], obj)
        self.assertEqual(self.args(0x80, 1), [(i,) for i in range(1, 8)])
        self.assertEqual([(v[0], v[6]) for v in self.args(0x104, 10)],
                         [(-4, 0), (-3, 0), (-2, 0), (-1, 0), (1, 1)])
        self.assertEqual(m.read_i(obj+0xd0), 300)
        for direction, x in [(0, 120), (1, 720)]:
            m.write_i(obj+0x4c, direction)
            m.cpu.reg_write(UC_X86_REG_ESI, obj)
            m.cpu.reg_write(UC_X86_REG_EBP, m.actor+0x700)
            m.cpu.reg_write(UC_X86_REG_ESP, 0x200f000)
            m.cpu.emu_start(0x4a89ca, 0x4a8a3b)
            self.assertEqual(struct.unpack('<3f', m.cpu.mem_read(obj+0x16c, 12)), (x, 230, 14))
        m.write_i(obj+0x7f4, 4)
        for frame in [1, 2, 3, 12]:
            m.write_i(self.ani+0xf8, frame)
            m.write_i(self.ani+0x168, 0x20 if frame == 12 else 0)
            m.call(self.entry[0x194], [], obj)
            self.assertEqual(self.args(0x735a10, 0), [()] if frame >= 2 else [])
            self.assertEqual(self.args(0x548e20, 2), [(20, 200)] if frame >= 2 else [])
            self.assertEqual(self.args(0x2a0, 1), [(5,)] if frame == 12 else [])
            if frame == 2:
                m.write_i(m.actor+0x58, 0)
        self.assertEqual(self.args(0x54a540, 2), [(0x3f866666, 50)])
        for phase in [2, 3]:
            self.calls.clear()
            m.write_i(obj+0x7f4, phase)
            m.write_i(obj+0x87c, 7000)
            m.write_i(self.ani+0x168, 0)
            m.call(self.entry[0x194], [], obj)
            self.assertEqual(self.args(0x2a0, 1), [(5,)])

    def test_exit(self):
        """两个方向执行状态五与共享的 6B8810，逐个核对发射中心、翻转、截止和首组销毁时刻。"""
        m, obj = self.m, self.obj
        groups = [(160, 20, 5, 20), (0, -20, 5, 90), (80, 0, 5, 170),
                  (50, 120, 5, 70), (120, 280, 5, 140), (0, 400, 5, 100)]
        for direction, sign in [(0, -1), (1, 1)]:
            self.calls.clear()
            m.write_i(obj+0x4c, direction)
            m.write_i(obj+0x7f4, 4)
            m.write_i(m.attributes+0x20, 1500)
            m.call(self.entry[0x238], [5, 0, 1, 1], obj)
            self.assertEqual(m.read_i(obj+0x8a8), 1500)
            self.assertEqual(self.args(0xc, 1), [(0,)]*3)
            self.assertEqual(self.args(0x28, 3), [(420, 230, 114), (420+sign*375, 230, 94),
                                                 (420+sign*166, 230, 102)])
            self.assertEqual(self.args(0x520160, 3), [(obj, 2, 0)]*3)
            self.assertEqual(self.args(0x118, 1), [(0xdc6b6c,)])
            self.assertEqual(self.args(0x548e20, 2), [(15, 200)])
            self.assertEqual(self.args(0x735a10, 0), [()])
            m.write_i(obj+0x7f4, 5)
            for now in [0, 49, 50, 79, 80, 119, 120, 159, 160, 199, 200, 249, 250, 319, 320, 359, 360]:
                self.calls.clear()
                m.write_i(m.attributes+0x20, 1500+now)
                centres = []
                for index, (delay, x, y, z) in enumerate(groups):
                    node = self.streams[3+index*4]
                    m.write_i(node+0x20, max(now-delay, 0))
                    if delay <= now < delay+200:
                        centres.extend([(420+sign*x, 230+y, 14+z)]*4)
                m.call(self.entry[0x194], [], obj)
                self.assertEqual(self.args(0x28, 3), centres)
                self.assertEqual(self.args(0x520160, 3), [(obj, 2, 0)]*len(centres))
                for slot, stream, _ in self.calls:
                    if slot == 0x5c:
                        self.assertEqual(m.read_i(stream+0x58), int(not direction))
                self.assertEqual(self.args(0x170, 1), [(0,)] if now == 360 else [])

    def test_hold(self):
        """命中、STUCK、非活动对象与无束缚分别走原 +268，核对解除参数。"""
        m = self.m
        for stuck, active, held in [(1, 1, 1), (0, 0, 1), (0, 1, 0), (0, 1, 1)]:
            self.calls.clear()
            m.write_i(m.actor+0x50, active)
            m.write_i(m.actor+0x54, held)
            m.call(self.entry[0x268], [m.actor, 0, stuck], self.obj)
            self.assertEqual(self.args(0x2c, 1), [] if stuck else [(17,)])
            self.assertEqual(self.args(0x434, 1), [(16,)] if not stuck and active else [])
            self.assertEqual(self.args(0x428, 7), [(16, 0, 0, 0, 0, 0, 0)]
                             if not stuck and active and held else [])
            self.assertEqual(self.args(0x4aa6d0, 3), [(m.actor, 0, stuck)])


if __name__ == '__main__':
    unittest.main()
