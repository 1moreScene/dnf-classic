"""按本地 60 版 EXE 的怪物分派、移除回调及 16h 实参复核市政厅。"""
import hashlib
from pathlib import Path
import struct
import subprocess
import unittest

from reference_passive_action import PassiveActionMachine
from reference_pvf import Archive
from reference_relation_exe import OriginalRelation
from monster_reaction_evidence import Constructors

ROOT = Path(__file__).resolve().parents[1]
TABLE = 0xE5666C


class CityHall(unittest.TestCase):
    """使用原回调和循环，只替换世界、对象属性、随机数和图形接口。"""

    @classmethod
    def setUpClass(cls):
        """只从对应版本 MOB 的原始整数表装配测试，不把房间模板写入运行时。"""
        path = ROOT / 'dnf-client/Script.pvf'
        assert hashlib.sha256(path.read_bytes()).hexdigest() == '5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230'
        mob = Archive.open(path).read('monster/cityhallgate/cityhallgate.mob')
        cls.params = list(map(int, mob.split(b'[int data]')[1].split(b'[/int data]')[0].split()))

    def test_dispatch(self):
        """7C22C0 的实际派生类选择和本体移除入口。"""
        m = Constructors()
        m.call(0x7c22c0, 0, 1093, 51, 0, 0)
        self.assertEqual(m.selected, (0x7c4d57, 0x7c0580))
        self.assertEqual(m.read(0x7c05bd), TABLE)
        self.assertEqual(m.read(TABLE + 0x168), 0x874ce0)

    def test_mad_thief_team(self):
        """执行 1069 的构造写入、地图覆盖、周期回调和原版敌我判定。"""
        from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_ESI, UC_X86_REG_ESP
        factory = Constructors()
        factory.call(0x7c22c0, 0, 1069, 51, 0, 0)
        self.assertEqual(factory.selected, (0x7c4c67, 0x7bfe30))
        table = factory.read(0x7bfe6d)
        self.assertEqual((table, factory.read(table + 0x6a4), factory.read(table + 0x60c)),
                         (0xe52eec, 0x501820, 0x87a0a0))
        for elapsed, mode, state, expected in [
                (333, 0, 0, 100), (334, 0, 0, 101), (334, 0, 8, 100), (334, 25, 0, 100)]:
            m = PassiveActionMachine()
            m.write(m.obj, table)
            m.write(m.obj + 0x22dc, mode)
            m.write(m.obj + 0x2668, 0)
            m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
            m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x100)
            m.run(0x87afd6, 0x87afe2)
            self.assertEqual(m.call(m.read(table + 0x1d0), m.obj), 101)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x100)
            m.run(0x4954ec, 0x4954fb)
            self.assertEqual(m.call(m.read(table + 0x1d0), m.obj), 100)
            m.stub(0xbc3b90, 0, result=elapsed)
            m.stub(0x402180, 0, result=state)
            m.stub(0x879f40, 0)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x100)
            m.run(0x5018d5, 0x501948)
            self.assertEqual(m.call(m.read(table + 0x1d0), m.obj), expected)
        relation = OriginalRelation()
        for source, target, confused, enemy in [
                (101, 101, False, False), (101, 101, True, True),
                (101, 100, False, True), (100, 101, False, True)]:
            context = dict(target_present=True, attribute_source_present=True,
                           attribute_source_is_target=False, attribute_source_confused=confused,
                           target_flags=0x211, mode=0, attacker_character_present=False,
                           target_character_present=False, mode6_relation_flag=False,
                           attacker_team=source, target_team=target)
            self.assertEqual(relation.relation(dict(context=context, appendages=[]))['enemy'], enemy)

    def machine(self, control, age):
        """用原版 8743C0 校验控制和八字节跳跃参数，到 4FAB70 边界记录十六个参数。"""
        m = PassiveActionMachine()
        m.write(m.obj, TABLE)
        m.write(m.obj + 0x3014, *self.params[:7])
        m.stub(0x505d10, 1)
        m.stub(0xbc3b90, 0, result=age)
        m.stub(0x4a8e70, 0, result=control)
        m.stub(0x92b830, 0, result=299)
        m.stub(m.read(TABLE + 0x1d8), 1, 1, result=dict(enumerate(self.params)))
        for slot, value in [(0x1dc, 51), (0x98, 875), (0x9c, 151), (0xa0, 0)]:
            m.stub(m.read(TABLE + slot), 0, result=value)
        m.call(m.read(TABLE + 0x1cc), m.obj, 101)
        m.stub(0x4fab70, 16, 16)
        m.skip(0x874b51, 0x874cc3)
        return m

    def test_removal(self):
        """执行原始阈值两侧、移除别的对象、自身二次移除和非控制端。"""
        for age, count in [(0,14),(7999,14),(8000,12),(10999,12),(11000,10),(13999,10),
                           (14000,8),(16999,8),(17000,6),(19999,6),(20000,4)]:
            for controlling in (0, 1):
                m = self.machine(controlling, age)
                m.call(0x874ce0, m.obj, m.custom)
                self.assertFalse(any(pc == 0x4fab70 for pc, _, _ in m.log))
                for _ in range(2):
                    m.call(0x874ce0, m.obj, m.obj)
                    calls = [args for pc, _, args in m.log if pc == 0x4fab70]
                    self.assertEqual(len(calls), count * controlling)
                    for args in calls:
                        self.assertEqual(args[:8], [1069,101,51,886,176,0,1,1])
                        self.assertEqual(args[9:], [8,65535,0,0,0,0,0])
                        self.assertEqual(struct.unpack('<hhhBB', m.cpu.mem_read(args[8], 8)),
                                         (199,309,20,0,3))

    def test_leave_attack(self):
        """退出攻击状态不要求下一状态为站立，死亡中断也执行原 874535。"""
        for target in (0, 3, 5):
            m = self.machine(1, 0)
            m.stub(m.read(TABLE + 0x23c), 0, result=8)
            m.stub(0x50ef20, 4)
            m.stub(m.read(TABLE + 0x3b0), 1)
            m.stub(m.read(TABLE + 0x108), 1)
            m.stub(0xbc3c70, 0)
            m.stub(0xbc3bf0, 2)
            m.write(m.obj + 0x30c4, 0)
            m.call(0x8744c0, m.obj, target, 0, 0, 0)
            self.assertEqual(m.read(m.obj + 0x300c), 1)

    def test_intervals(self):
        """执行 874922 到 874A86，核对两种计时、独立上限及血量的严格比较。"""
        from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ESI, UC_X86_REG_ESP
        for age, fast, count, hp, state, expected_fast in [
            (2000, 0, 0, 200, False, 0), (2001, 0, 0, 200, True, 0),
            (2001, 0, 12, 200, False, 0), (101, 0, 0, 199, False, 1),
            (100, 1, 0, 199, False, 1), (101, 1, 9, 199, True, 1),
            (101, 1, 10, 199, False, 0),
        ]:
            m = self.machine(1, age)
            for slot, value in [(0x400, 0), (0x23c, 0), (0x244, 1000), (0x240, hp)]:
                m.stub(m.read(TABLE + slot), 0, result=value)
            m.stub(0x402180, 0)
            m.stub(0x407070, 1)
            m.stub(0x557bf0, 0)
            request = m.read(TABLE + 0x2a0)
            m.stub(request, 5, 5)
            m.write(m.obj + 0x300c + fast*4, count)
            m.write(m.obj + 0x30c9, fast)
            m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
            m.cpu.reg_write(UC_X86_REG_EBX, 0)
            m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x40)
            m.run(0x874922, 0x874a86)
            self.assertEqual([args[0] for pc, _, args in m.log if pc == request], [8] if state else [])
            self.assertEqual(m.read(m.obj + 0x30c9) & 255, expected_fast)

    def test_battle(self):
        """通过真实 PVF、地图、控制端与接收端回放检查运行时。"""
        subprocess.run(['cargo','test','--locked','--offline','-p','dnf-game','--lib','city_hall'],
                       cwd=ROOT, check=True)

    def test_pixels(self):
        """离屏隐藏开门附层、盗匪与残骸，核对真实 MAP 的可见变化。"""
        subprocess.run(['cargo','test','--locked','--offline','-p','dnf-client','--lib','city_hall_pixels'],
                       cwd=ROOT, check=True)
