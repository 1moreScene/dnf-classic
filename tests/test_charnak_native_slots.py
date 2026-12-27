"""斯顿雪域四张怪物表的攻击行、状态来源及真实房间触发。"""
import csv
import re
import struct
import unittest
from itertools import product
from pathlib import Path

from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX, UC_X86_REG_EIP, UC_X86_REG_FPCW,
                               UC_X86_REG_ESI, UC_X86_REG_ESP)
from reference_passive_action import PassiveActionMachine
from audit_death_actions import original_monster_archive, placements, registry
from monster_reaction_evidence import Constructors
from reference_charnak_ice_tiger import REPORT, scan
from test_charnak import cargo_test
from test_monster_control import OriginalMaster

ROOT = Path(__file__).resolve().parents[1]
MONSTERS = {
    1016: ('icetiger/icetiger', 0xe41fdc, 0x86b890, 0x86d1a0, 0x86b460),
    1017: ('icetiger/shavante', 0xe426d4, 0x86cab0, 0x86d260, 0x86c2e0),
    600: ('spirit/waterspirit', 0xe31d34, 0x827450, 0x82ba20, 0x824f40),
    1030: ('coldboy/coldboy', 0xe47394, 0x869670, 0x8686c0, 0x867ce0),
}


def table(pvf, index, tag):
    """使用原包的零基表，保留未启用行。"""
    name = MONSTERS[index][0]
    doc = pvf.read('monster/' + name + '.mob').decode('cp949')
    return list(map(int, doc.split('[' + tag + ']')[1].split('[/' + tag + ']')[0].split()))


class Selector(OriginalMaster):
    """与 test_ai_scripts 共用原 505800 环境，增加真实行循环、候选表和初始开关。"""

    def __init__(self, pvf, index):
        """按 511947 和 5144C0 构造可选行，只替换属性接口、敌我判断和随机源。"""
        super().__init__()
        self.index = index
        _, vt, update, change, mode = MONSTERS[index]
        assert [self.read(vt + k) for k in (0x194, 0x238, 0x60c)] == [update, change, mode]
        assert self.read(vt + 0x6ac) == (0x82a4a0 if index == 600 else 0x50b660)
        assert self.read(vt + 0x62c) == 0x505800 and self.read(vt + 0x6bc) == 0x504e30
        self.write(self.table + 0x62c, self.read(vt + 0x62c))
        self.write(self.table + 0x6bc, self.read(vt + 0x6bc))
        body = table(pvf, index, 'attack kind')
        assert not len(body) % 12
        rows = 0x2060000
        self.count = len(body) // 12
        self.write(self.obj + 0x2610, rows, rows + self.count * 0x60)
        for n in range(self.count):
            row = rows + n * 0x60
            values = body[12*n:12*n+12]
            self.write(row, values[3])
            for i, chance in enumerate(values[:3]):
                self.cpu.mem_write(row + 8 + i*8, struct.pack('<f', chance))
            for i, bound in enumerate(values[4:]):
                self.write(row + 0x28 + 8*i, bound)
        self.target = 0x2061000
        self.random = 0x2062000
        self.write(self.obj + 0x1b1c, self.arr, self.arr + self.count * 4)
        self.write(self.obj + 0x25fc, -1)
        self.write(self.world + 0x90, self.arr, self.arr + 4)
        self.write(self.arr, *([self.target] * self.count))
        for slot, code in {
            0x98: '8b4104 c3', 0x9c: '8b4108 c3', 0xcc: '8b4118 c3', 0x1d0: '31c0 c3',
            0x208: 'b814000000 c3', 0x20c: 'b80c000000 c3', 0x23c: '31c0 c3',
            0x400: '31c0 c3', 0x46c: 'b001 c20400', 0x488: '31c0 c20400',
        }.items():
            address = 0x2063000 + slot * 8
            self.write(self.table + slot, address)
            self.cpu.mem_write(address, bytes.fromhex(code))
        self.cpu.mem_write(0x4a8e70, bytes.fromhex('b001 c3'))
        self.cpu.mem_write(0x438b60, bytes.fromhex('d901 c3'))
        self.cpu.mem_write(0x4fb700, bytes.fromhex('b001 c20400'))
        self.cpu.mem_write(0x4f8df0, bytes.fromhex('31c0 c3'))
        self.cpu.mem_write(0x92b830, struct.pack('<BIB', 0xa1, self.random, 0xc3))

    def candidates(self, dx, dy, roll, right, flags=0x111):
        """在 50B7F1 读取实际候选；不为任何一行指定 +62C 的结果。"""
        self.write(self.obj + 24, int(right))
        self.write(self.target, self.table, 500 + (dx if right else -dx), 100 + dy, flags)
        self.write(self.random, roll)
        for reg, value in [(UC_X86_REG_ESI, self.obj), (UC_X86_REG_ECX, self.obj),
                           (UC_X86_REG_EBP, self.stack), (UC_X86_REG_ESP, self.stack - 0x100)]:
            self.cpu.reg_write(reg, value)
        self.cpu.emu_start(0x50b76c, 0x50b7f1, count=100000)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == 0x50b7f1
        first, last = self.read(self.stack - 0x1c), self.read(self.stack - 0x18)
        return [self.read(p) for p in range(first, last, 4)]


class Shavante(PassiveActionMachine):
    """保留原构造、攻击请求、声音条件和命中回调，只隔离外部引擎调用。"""

    def __init__(self, pvf, *, ranged, roll, elapsed=0, controlling=True, trainer=False):
        """86B780 与 86C600 读取原始 MOB，真实初始化 +3030、+303C、+3040、+3048。"""
        super().__init__()
        self.cpu.reg_write(UC_X86_REG_FPCW, 0x27f)
        self.vt = MONSTERS[1017][1]
        self.write(self.obj, self.vt)
        self.write(self.obj + 0x1d8, 1017)
        self.write(self.obj + 0x2268, 3)
        values = self.obj + 0x14000
        body = table(pvf, 1017, 'int data')
        self.write(values, *body)
        self.write(self.obj + 0x208, values, values + 4*len(body))
        self.stub(0xbc3c70, 0)
        self.stub(0xbc3b90, 0, result=elapsed)
        self.stub(0xc5abcd, 0, 1, result=len('R_ICETIGER'))
        self.stub(0x403410, 2, 2)
        self.call(0x86b780, self.obj)
        self.call(0x86c600, self.obj)
        self.cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
        self.cpu.mem_write(self.read(self.vt + 0x23c), bytes.fromhex('8b81201e0000 c3'))
        self.cpu.mem_write(self.read(self.vt + 0x4dc), bytes.fromhex('8b81dc200000 c3'))
        self.stub(self.read(self.vt + 0x244), 0, result=1000)
        self.stub(0x4a8e70, 0, result=int(controlling))
        self.stub(0x92b830, 0, 1, result=roll)
        self.stub(0x500a60, 0)
        self.stub(0x86c050, 0, result=self.obj + 0x13000 if trainer else 0)
        self.stub(0x86b890, 0)
        self.stub(0x50a220, 3, 3)
        self.stub(0x507fa0, 3, 3)
        self.attacker = self.obj + 0x12000
        self.write(self.attacker, self.slots)
        self.write(self.slots + 0x1c0, self.stop + 0x900)
        self.stub(self.stop + 0x900, 0, result=int(ranged))
        for offset, count in [(0x2a0, 5), (0x2a4, 0), (0x118, 4), (0x11c, 1)]:
            self.stub(self.read(self.vt + offset), count, count)
        # 隔离 vector 分配和释放，将单元素的真实复制值保留在固定缓冲，供提交处分离读取。
        self.data = self.obj + 0x15000
        self.cpu.mem_write(0x407070, bytes.fromhex('8b442404 8b00 a3') + struct.pack('<I', self.data)
                           + bytes.fromhex('c20400'))
        self.stub(0x557bf0, 0)
        self.stub(0xc5abe3, 0)
        # 86D1A0 是共同的换动作器。只模拟它写入状态号和本次申请的槽号。
        self.cpu.mem_write(0x86d1a0, bytes.fromhex('8b442404 8981201e0000 a1')
                           + struct.pack('<I', self.data) + bytes.fromhex('8981dc200000 c21000'))

    def strikes(self):
        """在 2A0 提交时检查状态号并取本轮的实际参数。"""
        return [(args[0], self.read(self.data)) for pc, _, args in self.log
                if pc == self.read(self.vt + 0x2a0)]

    def sound(self):
        """读取 +118 接到的原声音名和分组号。"""
        return [(bytes(self.cpu.mem_read(args[0], 80)).decode('utf-16le', 'replace').split(chr(0))[0],
                 args[1]) for pc, _, args in self.log if pc == self.read(self.vt + 0x118)]

    def incoming(self):
        """从 +274 攻击送达到原生伤害处理函数。"""
        self.call(self.read(self.vt + 0x274), self.obj, self.attacker, 0, 0)
        return self.strikes()

    def tick(self):
        """执行 +194 派生更新，停止在普通冰虎的公共更新边界。"""
        self.call(self.read(self.vt + 0x194), self.obj)
        return self.strikes()


class CharnakNativeSlots(unittest.TestCase):
    """候选表、沙凡特被击、冲锋声音门和按房间触发的动作。"""

    @classmethod
    def setUpClass(cls):
        """各测试只读同一包。"""
        cls.archive = original_monster_archive()

    def test_tiger_dispatch(self):
        """执行 7C22C0 全登记分派，逐一排查同虚表、父类入口、跨类调用和三种 MOB 变体。"""
        constructors, callers = scan()
        self.assertEqual(callers, REPORT.read_text())
        machine = Constructors()
        by_ctor = {0x7bd980: [], 0x7bda60: []}
        ids = {}
        for index, path in registry(self.archive, 'monster').items():
            machine.selected = None
            machine.call(0x7c22c0, 0, index, 18, 0, 0)
            if machine.selected and machine.selected[1] in by_ctor:
                address, ctor = machine.selected
                by_ctor[ctor].append(address)
                mob = self.archive.read(path).decode('cp949')
                self.assertNotIn('[ai pattern]', mob)
                rows = mob.split('[attack kind]')[1].split('[/attack kind]')[0].split()
                self.assertEqual(rows[27], '0')
                ids[index] = (ctor, int(rows[24]))
        self.assertEqual(ids, {1016: (0x7bd980, 70), 10000: (0x7bd980, 20), 60111: (0x7bd980, 70),
                               1017: (0x7bda60, 0), 50086: (0x7bda60, 0)})
        self.assertEqual(constructors, [(0xe41fdc, [0x7bda89]+sorted(by_ctor[0x7bd980])),
                                        (0xe426d4, sorted(by_ctor[0x7bda60]))])

    def test_tiger_placements(self):
        """原地图表和召唤声明均只引用模板，不为怪物传入攻击 2。"""
        maps = {}
        for index, path in registry(self.archive, 'map').items():
            if index == 50000:  # 原 map.lst 的 random 占位值，无 MAP 文件。
                self.assertNotIn(path, self.archive.by_path)
                continue
            rows = placements(self.archive.read(path).decode('cp949'))
            ids = [n for kind, n in rows if kind == 'monster' and n in (1016, 1017, 10000, 50086, 60111)]
            if ids:
                maps[index] = ids
        self.assertEqual(maps, {5602: [1016]*4, 5611: [1017], 9200: [1016]*3})
        summons = {}
        pattern = re.compile(rb'\[(?:monster summons|summon monster)\]\s*(?:\[index\]\s*)?'
                             rb'(1016|1017|10000|50086|60111)\b', re.I)
        for path in self.archive.by_path:
            if path.endswith(('.equ', '.stk', '.act', '.mob', '.obj', '.ai', '.skl', '.aic')):
                for m in pattern.finditer(self.archive.read(path)):
                    summons[path] = int(m[1])
        self.assertEqual(summons, {
            'stackable/event/common/capsule_limiticetiger.stk': 1016,
            'stackable/event/chuseok/capsule_icetiger.stk': 1016,
            'stackable/horn_roar.stk': 1016,
            'equipment/character/mage/weapon/rod/rod_lugertiger.equ': 60111,
            'equipment/character/mage/weapon/rod/n_rod_lugertiger.equ': 60111,
        })

    def test_tiger_method(self):
        """仅验证 +6EC 函数体的边界。孤立执行这个方法不能证明正常 AI 会调用它。"""
        for index, dx, dy, expected in [(1016, 199, 220, []), (1016, 200, 0, [(8, 2)]),
                                        (1017, 200, 199, []), (1017, -200, 200, [(8, 5)])]:
            m = Shavante(self.archive, ranged=False, roll=0)
            vt = MONSTERS[index][1]
            m.write(m.obj, vt)
            m.write(m.obj + 0x1d8, index)
            m.write(m.obj + 0x2430, m.attacker)
            m.write(m.attacker, vt, 500+dx, 200+dy)
            m.write(m.obj + 4, 500, 200)
            m.cpu.mem_write(m.read(vt+0x98), bytes.fromhex('8b4104 c3'))
            m.cpu.mem_write(m.read(vt+0x9c), bytes.fromhex('8b4108 c3'))
            m.call(m.read(vt+0x6ec), m.obj)
            self.assertEqual(m.strikes(), expected)

    def test_tiger_modes(self):
        """执行 50B180、86B460、86C2E0、500D20 及 5009D0，记录进入模式、发言和声音的先后。"""
        for index in (1016, 1017):
            m = PassiveActionMachine()
            vt = MONSTERS[index][1]
            m.write(m.obj, vt)
            world, api = m.obj+0x7000, m.obj+0x8000
            m.write(0x108c6e8, api)
            m.write(api, m.slots)
            m.write(m.slots+0x8c, m.stop+0x400)
            m.write(world+0x98, 1280, 600)
            m.stub(m.stop+0x400, 0, result=world)
            m.stub(0x4a8e70, 0, result=1)
            m.stub(0x92b830, 0, 1)
            m.stub(0x4498c0, 0, 4)
            m.stub(0x86c050, 0)
            # 保留 +618 实际写回，隔离进入/退出模式、转向、坐标和台词的下层处理。
            for k, n, value in [(0x610, 1, 0), (0x614, 1, 0), (0x304, 0, 1), (0x23c, 0, 0),
                                (0x98, 0, 321), (0x9c, 0, 230), (0x56c, 2, 0)]:
                m.stub(m.read(vt+k), n, n, result=value)
            for role, early, zone in product((0, 3, 8), (False, True), (False, True)):
                with self.subTest(index=index, role=role, early=early, zone=zone):
                    m.write(m.obj+0x22dc, 0)
                    m.write(m.obj+0x2268, role)
                    m.write(m.obj+0x25c4, int(zone), 0, 0)
                    m.write(m.obj+0x2430, world if early else 0)
                    m.log.clear()
                    m.call(m.read(vt+0x60c), m.obj)
                    same_tick = index == 1017 and early
                    initial = 13 if role == 0 else 15
                    self.assertEqual(m.read(m.obj+0x22dc), 4 if same_tick else initial)
                    m.write(m.obj+0x2430, world)
                    m.call(m.read(vt+0x60c), m.obj)
                    if zone and not same_tick:
                        self.assertEqual(m.read(m.obj+0x22dc), 27)
                        m.call(m.read(vt+0x60c), m.obj)
                    self.assertEqual(m.read(m.obj+0x22dc), 4)
                    entries = [args[0] for pc, _, args in m.log if pc == m.read(vt+0x614)]
                    lines = [args for pc, _, args in m.log if pc == m.read(vt+0x56c)]
                    audio = [args[0] for pc, _, args in m.log if pc == 0x4498c0]
                    self.assertEqual(entries, [initial, 27, 4] if zone and not same_tick else [initial, 4])
                    self.assertEqual(lines, [[24, 1]] if same_tick and role == 0 else [])
                    self.assertEqual(audio, [0xe7d668] if not zone and not same_tick and role == 0 else [])
                    self.assertNotIn(0x86c050, [pc for pc, _, _ in m.log])

    def test_candidates(self):
        """以真实 50B76C 循环核对正反朝向、玩家和机关的候选集，保留原始的零概率行。"""
        # 600 唯一覆写 +6AC。先验 82A4A0 对真实编号只调用 50B660，没有专属治疗请求。
        m = PassiveActionMachine()
        vt = MONSTERS[600][1]
        m.write(m.obj, vt)
        m.write(m.obj+0x1d8, 600)
        m.stub(0x50b660, 0)
        m.call(m.read(vt+0x6ac), m.obj)
        self.assertEqual(m.log, [(0x50b660, m.obj, [])])
        expected = {1016: [0, 1], 1017: [0, 4, 5], 600: [0, 1], 1030: [0, 2, 3, 5]}
        for index, allowed in expected.items():
            u = Selector(self.archive, index)
            for right in (False, True):
                with self.subTest(index=index, right=right):
                    seen = set()
                    for dx, dy in [(0, 0), (30, 0), (75, 0), (170, 0), (210, 50), (360, 0)]:
                        for flags in (0x111, 0x221):
                            for roll in (0, 499, 500, 3000, 9999):
                                seen.update(u.candidates(dx, dy, roll, right, flags))
                    self.assertEqual(sorted(seen), allowed)
                    if index == 1030:
                        self.assertEqual(u.candidates(180, 75, 499, right), [5])
                        self.assertEqual(u.candidates(180, 75, 500, right), [])

    def test_report(self):
        """基准差集保持原样。报告须逐行覆盖四份 MOB 的全部差集，并核对其余普通入口。"""
        folder = ROOT / 'docs/pvf-script/evidence'
        with (folder / 'charnak.tsv').open() as file:
            _, *source = csv.reader(file, delimiter='\t')
        expected = set()
        for row in source:
            if row[3] not in {str(n) for n in MONSTERS}:
                continue
            index = int(row[3])
            count = len(table(self.archive, index, 'attack kind')) // 12
            self.assertEqual(list(map(int, row[15].split(','))), list(range(count)))
            expected.update((index, int(slot)) for slot in row[20].split(','))
        self.assertEqual(len(expected), 13)
        with (folder / 'charnak-native-slots.tsv').open() as file:
            rows = list(csv.reader(file, delimiter='\t'))
        self.assertEqual(len(rows), len(expected))
        actual = {}
        for index, slot, condition, address, test, verdict in rows:
            self.assertTrue(condition and address and test)
            self.assertIn(verdict, ('已验证', '原版未使用', '仍待确认'))
            actual[int(index), int(slot)] = verdict
        self.assertEqual(set(actual), expected)
        self.assertEqual({k for k, v in actual.items() if v == '已验证'},
                         {(1017, 6), (1017, 7), (1017, 8), (1030, 0), (1030, 2), (1030, 3), (1030, 5)})

    def test_shavante_damage(self):
        """累计值、严格的 3000 毫秒上限和控制席共同决定冲锋。"""
        for damage, elapsed, control, expected in [
                (150, 3000, True, []), (151, 3000, True, [(8, 6)]),
                (151, 3001, True, []), (151, 3000, False, [])]:
            m = Shavante(self.archive, ranged=False, roll=0, elapsed=elapsed, controlling=control)
            # 以两次公共伤害函数的返回值为输入，累计和重启计时器完全交给 86B800。
            m.cpu.mem_write(0x5074e0, bytes.fromhex('8b442404 c21800'))
            m.stub(0xbc3bf0, 2, 2)
            for value in (damage-1, 1):
                m.call(m.read(m.vt+0x314), m.obj, value, 0, 0, 0, 0, 0)
            self.assertEqual(m.read(m.obj+0x304c), damage)
            self.assertEqual([args for pc, _, args in m.log if pc == 0xbc3bf0], [[0, 0], [0, 0]])
            self.assertEqual(m.tick(), expected)
            self.assertEqual(m.read(m.obj + 0x304c), 150 if damage == 150 else 0)

    def test_shavante_melee(self):
        """近身命中不立即换槽，等普通攻击自然被选中后查询驯兽师和第七个整数。"""
        u = Selector(self.archive, 1017)
        normal = u.candidates(30, 0, 5000, True)
        self.assertEqual(normal, [0])
        for trainer, roll, expected in [(False, 9, []), (True, 10, []), (True, 9, [(8, 7)])]:
            m = Shavante(self.archive, ranged=False, roll=roll, trainer=trainer)
            self.assertEqual(m.incoming(), [])
            self.assertEqual(m.read(m.obj + 0x3045) & 0xff, 1)
            m.write(m.obj + 0x1e20, 8)
            m.write(m.obj + 0x20dc, normal[0])
            self.assertEqual(m.tick(), expected)
            self.assertEqual(m.read(m.obj + 0x3045) & 0xff, 0)

    def test_looger_order(self):
        """从 1014 的 +274 实际请求 5。把原请求参数送给本体换态的分派表，观察 1017 收到 8。"""
        doc = self.archive.read('monster/bantu/beastmasterlooger.mob').decode('cp949')
        chance = int(doc.split('[int data]')[1].split('[/int data]')[0].split()[21])
        for control, dead, roll in [(True, False, 9), (True, False, 10),
                                    (True, True, 9), (False, False, 9)]:
            m = Shavante(self.archive, ranged=True, roll=roll, controlling=control)
            trainer, table = m.obj+0x9000, 0xe442bc
            m.write(trainer, table)
            m.write(trainer+0x3084, m.obj)
            m.write(trainer+0x3128, 0, chance)
            m.stub(0x8631d0, 1, 1)
            m.stub(m.read(table+8), 2, result=51)
            m.stub(m.read(m.vt+0x400), 0, result=int(dead))
            m.call(m.read(table+0x274), trainer, m.attacker, 0, 1)
            sp = m.stack-0x140
            for reg, value in [(UC_X86_REG_EBP, sp), (UC_X86_REG_EBX, 0),
                               (UC_X86_REG_ESI, trainer), (UC_X86_REG_ESP, sp-0x100)]:
                m.cpu.reg_write(reg, value)
            m.run(0x86417c, 0x8641ec)
            if not control or dead or roll >= chance:
                self.assertEqual(m.strikes(), [])
                continue
            self.assertEqual(m.strikes(), [(8, 5)])
            m.log.clear()
            header = m.obj+0x16000
            m.write(header, 0, m.data, m.data+4)
            m.write(sp+0xc, header)
            # 替换公用封装整数赋值，保留实际的标量与分派表地址。
            m.cpu.mem_write(0x404540, bytes.fromhex('8b442404 8b00 8901 c20400'))
            m.run(0x865611, 0x865755)
            self.assertEqual(m.strikes(), [(8, 8)])
            self.assertEqual([this for pc, this, _ in m.log if pc == m.read(m.vt+0x2a0)], [m.obj])

    def test_shavante_get_up(self):
        """起身附加攻击的 86CEDE 以 0 为上界，即使最小随机数也到不了选 1 或 3 的分支。"""
        for roll in (0, 99):
            m = Shavante(self.archive, ranged=False, roll=roll)
            self.assertEqual(m.read(m.obj + 0x303c), 0)
            m.call(m.read(m.vt + 0x5f4), m.obj)
            self.assertIn(0x92b830, [pc for pc, _, _ in m.log])
            self.assertEqual(m.strikes(), [])

    def test_shavante_sound(self):
        """从原远攻受击请求跟到 86D260、86CD40，独立对照人为打开声音门的可观察差异。"""
        for roll, control in [(10, True), (9, False), (9, True)]:
            m = Shavante(self.archive, ranged=True, roll=roll, controlling=control)
            action = m.incoming()
            if roll == 10 or not control:
                self.assertEqual(action, [])
                continue
            self.assertEqual(action, [(8, 6)])
            self.assertEqual(m.read(m.obj + 0x3030) & 0xff, 0)
            m.call(m.read(m.vt + 0x238), m.obj, action[0][0], 0, 0, 0)
            m.call(m.read(m.vt + 0x268), m.obj, m.attacker, 0, 0)
            self.assertEqual(m.sound(), [('ICETIGER_DASH', 0xffffffff), ('R_ICETIGER_DASHATK', 0x408)])
            self.assertEqual(m.read(m.obj + 0x3030) & 0xff, 0)
            self.assertIn(0x507fa0, [pc for pc, _, _ in m.log])
            # 此处是读者条件的阳性对照，不作为原客户端自然到达的证据。
            m.cpu.mem_write(m.obj + 0x3030, b'\x01')
            m.call(m.read(m.vt + 0x268), m.obj, m.attacker, 0, 0)
            self.assertEqual(m.sound()[-1], ('ICETIGER_DASH_HIT', 0xffffffff))
            m.call(m.read(m.vt + 0x238), m.obj, 0, 0, 0, 0)
            self.assertEqual(m.read(m.obj + 0x3030) & 0xff, 0)

    def test_rooms(self):
        """真实 MAP 行、选招、伤害及驯兽师事件，所有测试都从怪物初始状态推进。"""
        cargo_test('dnf-game', 'charnak_native_slots::', '--nocapture')


if __name__ == '__main__':
    unittest.main()
