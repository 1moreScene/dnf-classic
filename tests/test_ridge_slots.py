"""用斯顿雪域怪物原始 MOB 和实际虚表验证原生追摔、起身及普通攻击入口。"""
import re
import struct
import unittest
from pathlib import Path

from audit_death_actions import registry
from reference_passive_action import PassiveActionMachine
from reference_pvf import Archive

ROOT = Path(__file__).resolve().parents[1]
TABLE = {1012: 0xE42DCC, 1013: 0xE434CC, 55010: 0xE434CC, 50085: 0xE449BC, 50503: 0xE449BC,
         50088: 0xE457BC, 50089: 0xE450BC, 50079: 0xE43BBC, 1014: 0xE442BC}


class RidgeSlots(unittest.TestCase):
    """从原表取得攻击、构造器与整数参数，验证调用者发出的槽号。"""

    @classmethod
    def setUpClass(cls):
        """读取同一份 PVF 以免副本和塔的同类放置被混用。"""
        pvf = Archive.open(ROOT/'dnf-client/Script.pvf')
        paths = registry(pvf, 'monster')
        for path, count in [('beanimation/specialattack.ani', 20), ('bashanimation/basturk_hook.ani', 5),
                            ('emreanimation/emre_hook.ani', 4)]:
            raw = pvf.read('monster/bantu/'+path)
            if struct.unpack_from('<H', raw)[0] != count:
                raise AssertionError(f'{path} 动作帧数改变')
        cls.scripts = {i: pvf.read(paths[i]).decode('cp949', 'replace') for i in TABLE}

    def rows(self, index, tag):
        """读取该 MOB 的完整数值行，保留空 int data 和全部零值。"""
        return list(map(int, re.search(r'\['+tag+r'\]\s*(.*?)\[', self.scripts[index], re.S)[1].split()))

    def actor(self, index, draw, controller=True):
        """使用原 43E640 读取整数。拦截文本、通用对象更新、随机源和发送边界。"""
        m = PassiveActionMachine()
        table = TABLE[index]
        m.write(m.obj, table)
        row = self.rows(index, 'int data')
        m.write(m.obj + 0x208, m.slots, m.slots + len(row) * 4)
        if row:
            m.write(m.slots, *row)
        m.stub(0xC5ABCD, 0)
        m.stub(0x403410, 2)
        m.stub(0xBC3C70, 0)
        m.stub(0x50D200, 0)
        m.stub(0x500A60, 0)
        m.stub(0x402180, 0)
        m.stub(0x92B830, 0, result=draw)
        m.stub(0x4A8E70, 0, result=int(controller))
        m.stub(0x407070, 1, 1)
        m.stub(0x557BF0, 0)
        m.stub(m.read(table + 0x2A0), 5, 5)
        m.stub(m.read(table + 0x2A4), 0)
        if index in (1013, 55010):
            m.call(0x8614B0, m.obj)
        else:
            m.call(0x866820, m.obj)
            if index != 1012:
                m.call({50079: 0x862D80, 1014: 0x862EC0}.get(index, 0x8616B0), m.obj)
        m.log.clear()
        return m

    def requests(self, m, slots):
        """检查只申请状态八，参数为 407070 插入的原槽号。"""
        request = m.read(m.read(m.obj) + 0x2A0)
        self.assertEqual([a[0] for pc, _, a in m.log if pc == request], [8] * len(slots))
        self.assertEqual([m.read(a[0]) for pc, _, a in m.log if pc == 0x407070], slots)

    def target(self, m, ms, frame, state, xx, yy):
        """给 861100 和 866080 提供同一个目标、动作长度、帧号及坐标接口。"""
        m.write(m.obj + 0x2430, m.custom)
        m.write(m.custom, 0xE434CC)
        m.stub(0xBC3B90, 0, result=ms)
        m.stub(0xC5BA03, 0, result=m.custom)
        motion = m.slots + 0x400
        m.write(motion + 0xF8, frame)
        m.stub(0x4A0170, 0, result=4)
        for offset, value in [(0x39C, motion), (0x100, motion), (0x23C, state), (0xD0, xx), (0xD4, yy)]:
            m.stub(m.read(0xE434CC + offset), int(offset in (0xD0, 0xD4)), result=value)

    def test_amazones(self):
        """追击和普通受击只能通往攻击 0，核对两个版本的脚本反击和 EXE 指定请求。"""
        for index in (1013, 55010):
            text = self.scripts[index]
            counter = text.split('[counter attack]')[1].split('[/counter attack]')[0]
            self.assertEqual(re.findall(r'\[attack index\].*?(\d+)', counter, re.S), ['0'])
            for draw, xx, yes in [(29, 59, True), (30, 59, False), (29, 60, False)]:
                m = self.actor(index, draw)
                self.target(m, 0, 3, 4, xx, 9)
                m.stub(m.read(TABLE[index]+0x56C), 2)
                m.call(m.read(TABLE[index]+0x194), m.obj)
                self.requests(m, [0] if yes else [])

    def test_throw(self):
        """构造后执行原 +194 中 867880→866080，核对两轴、时钟、末帧和概率端点。"""
        for index in (1012, 50085, 50503, 50088, 50089, 50079, 1014):
            w, h = {50079: (66, 11), 1014: (72, 12)}.get(index, (60, 10))
            values = self.rows(index, 'int data') or [0] * 4
            rate, now = values[3], values[1]
            for xx, yy, ms, frame, state, draw, gate in [
                (w, h-1, now, 3, 4, 0, False), (w-1, h, now, 3, 4, 0, False),
                (w-1, h-1, max(0, now-1), 3, 4, 0, not now),
                (w-1, h-1, now, 2, 4, 0, False), (w-1, h-1, now, 3, 3, 0, False),
                (w-1, h-1, now, 3, 4, rate, True), (w-1, h-1, now, 3, 4, max(0, rate-1), True),
            ]:
                m = self.actor(index, draw)
                self.assertEqual([m.read(m.obj + off) for off in (0x3064, 0x3068, 0x3038, 0x3050)],
                                 [w, h, rate, now])
                self.target(m, ms, frame, state, xx, yy)
                m.call(0x867880, m.obj)
                self.assertEqual(any(pc == 0x92B830 for pc, _, _ in m.log), gate, index)
                self.requests(m, [2] if gate and draw < rate else [])
                self.assertEqual(m.read(m.obj + 0x306C), ms if gate and draw >= rate else 0)

    def test_get_up(self):
        """按原 +5F4 入口处理起身；女战士每次触发，艾穆利按整数七，鲁乌格固定上勾拳。"""
        for index, rate, slot in [(1013, 100, 3), (55010, 100, 3), (1014, 100, 3), (50089, 50, 5)]:
            for controller, draw in [(True, rate-1), (True, rate % 100), (False, 0)]:
                m = self.actor(index, draw, controller)
                m.call(m.read(TABLE[index] + 0x5F4), m.obj)
                self.requests(m, [slot] if controller and draw < rate else [])

    def test_selection(self):
        """整行攻击数据交给 50B660、505800、504E30。保留开关、范围和三项抽签及最后一次选取。"""
        from test_monster_control import OriginalMaster
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_ESP

        for index, eligible, ordinary in [
            (1012, [0,1,2], [0,2]), (1013, [0], [0]), (55010, [0], [0]),
            (50085, [0,1,2,3], [0,1,2]), (50503, [0,1,2,3], [0,1,2]),
            (50088, [0,1,2,3,4], [0,1,2,4]), (50089, [0,1,2,3,4,5], [0,4]),
            (50079, [0,1,2,3], [0,2]), (1014, [0,1,2,3,4,5], [0,1,2,3,4]),
        ]:
            u = OriginalMaster()
            cpu = u.cpu
            row, target, draw = 0x2060000, 0x2061000, 0x2062000
            kinds = self.rows(index, 'attack kind')
            n = len(kinds)//12
            u.write(u.obj + 0x2610, row, row + 96*n)
            u.write(u.obj + 0x1B1C, u.arr, u.arr + 4*n)
            u.write(u.obj + 0x25B8, int(self.scripts[index].split('[attack delay]')[1].split()[0]))
            u.write(u.obj + 0x25FC, -1)
            u.write(u.obj + 0x2624, 60000)
            u.write(u.obj + 0x480, 1, -1)
            u.write(u.world + 0x90, u.arr, u.arr + 4)
            u.write(u.arr, target)
            u.write(u.obj + 24, 1)
            u.write(target, u.table, 504, 100, 0x111)
            self.assertEqual(u.read(TABLE[index]+0x62C), 0x505800)
            u.write(u.table + 0x62C, 0x505800)
            u.write(u.table + 0x6BC, 0x504E30)
            u.write(u.table + 0x2A0, 0x4FC5B0)
            for slot, code in {
                0x98: '8b4104 c3', 0x9C: '8b4108 c3', 0xCC: '8b4118 c3',
                0x1D0: 'b864000000 c3', 0x208: 'b814000000 c3', 0x20C: 'b80c000000 c3',
                0x23C: '8b411c c3', 0x400: '31c0 c3', 0x434: '31c0 c20400',
                0x46C: 'b001 c20400', 0x488: '31c0 c20400',
            }.items():
                address = 0x2063000 + slot * 8
                u.write(u.table + slot, address)
                cpu.mem_write(address, bytes.fromhex(code))
            cpu.mem_write(0x438B60, bytes.fromhex('d901 c3'))
            cpu.mem_write(0x4FB700, bytes.fromhex('b001 c20400'))
            cpu.mem_write(0x4F8DF0, bytes.fromhex('31c0 c3'))
            cpu.mem_write(0x4A8E70, bytes.fromhex('b001 c3'))
            cpu.mem_write(0x92B830, struct.pack('<BIB', 0xA1, draw, 0xC3))
            for i in range(n):
                values = kinds[12*i:12*i+12]
                base = row + i*96
                u.write(base, values[3])
                for j, value in enumerate(values[:3]):
                    cpu.mem_write(base + 8 + 8*j, struct.pack('<f', value))
                for j, value in enumerate(values[4:]):
                    u.write(base + 0x28 + 16*(j//2) - 8*(j%2), value)

            checked = []
            def record(c, pc, size, data):
                """仅观察 50B660 实际送往 +62C 的原槽。"""
                checked.append(u.read(c.reg_read(UC_X86_REG_ESP)+4))
            cpu.hook_add(UC_HOOK_CODE, record, begin=0x505800, end=0x505800)
            u.call(0x50B660, u.obj)
            self.assertEqual(checked, eligible, index)
            # 1012 的普通许可包含 0 和 2，最低随机数加一选第二项。保留真实 4FC5B0 写出的状态和整行参数。
            if index == 1012:
                u.write(draw, 1)
                u.write(u.obj+0x243C, 0)
                u.call(0x50B660, u.obj)
                state, args = u.read(u.obj+0x484), u.obj+0x488
                self.assertEqual((state, u.read(u.read(args+4))), (8, 2))
                u.write(u.table+0x238, 0x867540)
                # 当前目标站立。保留 867748 和 86775D 的回退，仅截取最终 50EF20 收到的状态。
                cpu.mem_write(0x404540, bytes.fromhex('8b442404 8b00 8901 c20400'))
                cpu.mem_write(0xC5BA03, struct.pack('<BIB', 0xB8, target, 0xC3))
                cpu.mem_write(0x50EF20, bytes.fromhex('8b442404 8981201e0000 c21000'))
                u.write(u.obj+0x2430, target)
                u.write(u.obj+0x50, 3001)
                u.write(u.obj+0x3050, self.rows(index, 'int data')[1])
                u.write(u.table + 0x39C, 0x2066690)
                u.write(u.table + 0x100, 0x2066690)
                cpu.mem_write(0x2066690, struct.pack('<BIB', 0xB8, target, 0xC3))
                u.call(u.read(u.table+0x238), u.obj, state, args, 0, 0)
                self.assertEqual(u.read(u.obj+0x20DC), 0xFFFFFFFF)
                self.assertEqual(u.read(u.obj+0x1E20), 0)
                u.write(draw, 0)
            # 扫描整行的有效距离，最低随机数为零。直接按概率测量与 enabled 合并前的 +62C。
            active = set()
            for dx, dy in [(1,0),(4,0),(9,0),(14,0),(19,0),(40,0),(55,0),(90,30),(115,40)]:
                u.write(target+4, 500+dx,100+dy)
                for i in eligible:
                    if u.call(0x505800, u.obj, i) & 255:
                        active.add(i)
            self.assertEqual(sorted(active), ordinary, index)
            if index == 50088:
                # 巴斯图鲁的 1 号攻击首列为 1。505800 将百分率乘百，再比较万分位抽签。
                u.write(target+4, 504, 100)
                for value in (0, 99, 100, 9999):
                    u.write(draw, value)
                    self.assertEqual(u.call(0x505800, u.obj, 1) & 255, int(value < 100), value)
                u.write(draw, 0)
            # 倒地且非睡眠的单一敌人不能作为普通攻击的资格来源。
            u.write(target+4, 504,100)
            u.write(target+28, 4)
            self.assertFalse(any(u.call(0x505800, u.obj, i) & 255 for i in eligible), index)

    def test_counters(self):
        """真实整数表交给 8616B0、862EC0。执行对象来源 +1C0、怪物 +274 与鲁乌格下一次更新。"""
        for index, rate, slot in [(50085, 20, 3), (50503, 20, 3), (50088, 0, 3), (50089, 20, 3), (1014, 10, 5)]:
            for projectile, draw, dead in [(1, max(0, rate-1), 0), (1, rate, 0), (0, 0, 0), (1, 0, 1)]:
                m = self.actor(index, draw)
                table = TABLE[index]
                m.write(m.custom, 0xD4CB04)
                m.write(m.custom+0xC8, m.slots+0xA00)
                m.write(m.slots+0xA78, projectile)
                self.assertEqual(m.read(0xD4CB04+0x1C0), 0x4F8D30)
                m.stub(m.read(0xD4CB04+0x2C), 1, 1, result={0x21: 1})
                m.stub(m.read(table+0x23C), 0)
                m.stub(m.read(table+0x5D8), 0, result=m.slots+0xC00)
                m.stub(0x50A220, 3)
                if index == 1014:
                    m.write(m.obj+0x3084, m.slots+0xD00)
                    m.write(m.slots+0xD00, 0xE426D4)
                    m.stub(m.read(0xE426D4+0x400), 0, result=dead)
                    m.stub(m.read(table+8), 2, result=51)
                    m.stub(0x8631D0, 1)
                    m.stub(0x571010, 1, result=1)
                    # 申请槽 5 后余下是台词、死亡、状态时钟和基础更新，独立验证。
                    m.skip(0x8641EC, 0x8644D8)
                m.call(m.read(table+0x274), m.obj, m.custom, 0, 1)
                if index == 1014:
                    m.call(m.read(table+0x194), m.obj)
                expect = projectile and draw < rate and (index != 1014 or not dead)
                self.requests(m, [slot] if expect else [])

    def test_requests_in_bantu_code(self):
        """固定此版本自有方法中可定位的 +2A0、+238 调用点，区分明确请求和仅能被动接收的状态。"""
        m = PassiveActionMachine()
        start = 0x860F80
        code = bytes(m.cpu.mem_read(start, 0x867AB1-start))
        sites = [start+hit.start() for hit in re.finditer(rb'\xff[\x90-\x93\x95-\x97]\xa0\x02\0\0', code)]
        attacks = [
            0x861801, 0x8618B6,  # 女战士 0、3
            0x861BBC, 0x861D9E,  # 精锐攻击三第十八帧续 1、远程反击 3
            0x8637ED, 0x8638A5, 0x863951,  # 鲁乌格起身 3、拉比纳落地 3、艾穆利起身 5
            0x8641BF, 0x865732, 0x867A6B,  # 鲁乌格 5、同伴 8、战士追摔 2
        ]
        others = [
            0x862008, 0x8620B8, 0x86244A, 0x8626F1, 0x864147, 0x864331, 0x86438C, 0x8643F4,
            0x8652F5, 0x8653C5, 0x865A2B, 0x865BAA, 0x8663EF, 0x86644C, 0x86648A, 0x866B6E,
            0x866BAA, 0x866C8F, 0x866CBF, 0x866E8B, 0x8670A2, 0x8671EA, 0x86735C, 0x86742A,
            0x867521, 0x8675D1, 0x8676D3, 0x867964,
        ]
        self.assertEqual(sites, sorted(attacks+others))
        self.assertEqual([pc for pc in sites if b'\x6a\x08' in code[pc-start-5:pc-start]], attacks)
        self.assertFalse(any(b'\x6a\x17' in code[pc-start-10:pc-start] for pc in sites))
        self.assertEqual([start+hit.start() for hit in re.finditer(rb'\xff[\x90-\x93\x95-\x97]\x38\x02\0\0', code)],
                         [0x86775D])

        # 独立四字节 1014 还有六个分支相对位移和一处连续编号初始化。只把 86C0CE 的对象号比较计作怪物引用。
        text = bytes(m.cpu.mem_read(0x401000, 0x900000))
        def occurrences(number):
            """在同版代码段中保留小端立即数的位置，随后用前导操作码区分指令。"""
            pattern = re.escape(struct.pack('<I', number))
            return [0x401000+match.start() for match in re.finditer(pattern, text)]

        self.assertEqual(occurrences(0xFE9C5C), [0x86C0DD])
        self.assertEqual(occurrences(TABLE[1014]), [0x7BDE4C, 0x7BDED1])
        expected = {
            0x4A347A: '0f85', 0x726DD6: '0f8c', 0x7CD301: '0f85', 0x86C0D4: '81b8d8010000',
            0xA49C77: '0f84', 0xA505FD: 'e9', 0xC6CCA5: '0f85', 0xCFC3D3: '68',
        }
        self.assertEqual(occurrences(1014), list(expected))
        for pc, opcode in expected.items():
            code = bytes.fromhex(opcode)
            self.assertEqual(bytes(m.cpu.mem_read(pc-len(code), len(code))), code)
        self.assertEqual(occurrences(0x1160E28), [0xCFC3E7])

    def test_looger_scripts(self):
        """检查原图两行和脚本中明文编号 1014，排除把异界坐标误判为鲁乌格命令。"""
        pvf = Archive.open(ROOT/'dnf-client/Script.pvf')
        room = pvf.read('map/charnakridge/b5611.map')
        specific = room.split(b'[monster specific AI]')[1].split(b'[/monster specific AI]')[0]
        self.assertEqual(specific.split(), [b'`[zone', b'defence]`', b'0', b'0', b'`[normal]`'])
        refs = []
        for path in pvf.by_path:
            if not path.endswith(('.ai', '.act', '.obj', '.mob', '.dgn')):
                continue
            data = pvf.read(path)
            if re.search(rb'(?<!\d)1014(?!\d)', data):
                refs.append(path)
        self.assertEqual(refs, ['passiveobject/actionobject/monster/dimensiongate/cosmofiend/swaycle/action/midtrap2.act'])
        self.assertIn(b'[POS] 1014 269 0', b' '.join(pvf.read(refs[0]).split()))

    def test_slot_evidence(self):
        """按原基准第 21 列逐项核对表格与 MOB 引用，不允许漏行、重复、改槽序或混入状态 23。"""
        evid = ROOT/'docs/pvf-script/evidence'
        lines = (evid/'charnak.tsv').read_text().splitlines()[1:]
        expected = {}
        for row in lines:
            f = row.split('\t')
            index = int(f[3])
            if index in TABLE:
                self.assertEqual(int(f[10], 16), TABLE[index])
                for slot in f[20].split(','):
                    expected[index, int(slot)] = f
        self.assertEqual(len(expected), 24)
        found = set()
        for row in (evid/'charnak-ridge-slots.tsv').read_text().splitlines():
            index, slot, condition, native, proof, result = row.split('\t')
            key = int(index), int(slot)
            self.assertNotIn(key, found)
            found.add(key)
            f = expected[key]
            self.assertIn(f'MAP {f[1]} 第{f[2]}行', condition)
            self.assertIn('领主' if f[5] == '3' else '普通', condition)
            self.assertIn(Path(f[7]).name, native)
            self.assertRegex(native, r'[0-9A-F]{6}')
            self.assertIn('RidgeSlots.test_', proof)
            self.assertIn(result, ('已验证', '原版未使用', '仍待确认'))
            for tag in ('attack motion', 'attack info'):
                body = self.scripts[key[0]].split(f'[{tag}]')[1].split(f'[/{tag}]')[0]
                name = re.findall(r'`([^`]+)`', body)[key[1]]
                self.assertIn(Path(name).name, native)
        self.assertSetEqual(found, set(expected))

if __name__ == '__main__':
    unittest.main()
