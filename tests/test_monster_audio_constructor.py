"""用 Citris-60 的隔离原指令与生成表复核怪物对象声音，不访问设备。"""
from collections import Counter
from pathlib import Path
import re
import sys
import unittest

from unicorn.x86_const import (
    UC_X86_REG_EBX, UC_X86_REG_ECX, UC_X86_REG_EDI, UC_X86_REG_ESI,
    UC_X86_REG_ESP, UC_X86_REG_EBP,
)

ROOT = Path(__file__).resolve().parents[1]
sys.path[:0] = [str(ROOT / 'tests'), str(ROOT / 'tools')]
from reference_passive_action import PassiveActionMachine
from monster_audio import OUTPUT, generate, read_slots
from audit_death_actions import original_monster_archive, registry


class ConstructorAudio(unittest.TestCase):
    """保持对象状态机和 x86 参数传递，替换音频设备、动画和时钟依赖。"""

    def setUp(self):
        """建立虚表的播放与停止端，保留完整入口参数。"""
        m = self.m = PassiveActionMachine()
        self.play = m.stop + 0x520
        self.stop = m.stop + 0x540
        m.write(m.obj, m.slots)
        m.write(m.slots + 0x118, self.play, self.stop)
        m.stub(self.play, 4, 4)
        m.stub(self.stop, 1, 1)
        m.stub(0x4498c0, 0, 4)

    def execute(self, start, end, *, edi=0, ebx=0):
        """清空日志后进入指定的原版分支，禁止跳过约定的终点。"""
        m = self.m
        m.log.clear()
        for reg, value in [
            (UC_X86_REG_ECX, m.obj), (UC_X86_REG_ESI, m.obj),
            (UC_X86_REG_EDI, edi), (UC_X86_REG_EBX, ebx),
            (UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack - 0x100),
        ]:
            m.cpu.reg_write(reg, value)
        m.run(start, end)
        return [(pc, args) for pc, _, args in m.log]

    def install(self, slot, pointer):
        """以原宽字符串指针和非短字符串的容量标志构造对应实例槽。"""
        self.m.write(self.m.obj + slot + 4, pointer)
        self.m.write(self.m.obj + slot + 0x18, 32)

    def test_factory(self):
        """核对完整 656 项工厂的有效赋值、覆盖、空槽和两个间接安装入口。"""
        table = read_slots()
        self.assertEqual(generate(table), OUTPUT.read_text(encoding='utf-8'))
        self.assertEqual(len(table), 332)
        self.assertEqual(Counter(slot for fields in table.values() for slot in fields), {
            '1F3C': 72, '1F7C': 311, '1FF4': 303, '20E4': 146, '2698': 183,
            '29F8': 26, '118': 8, '30CC': 20, '30E8': 20,
        })
        self.assertEqual(table[1014]['1FF4'][0], 'R_LOOGER_DIE ')
        self.assertEqual(table[600]['1FF4'][0], 'WATERSOUL_DIE')
        self.assertEqual(table[50069]['1FF4'][1], '82AA9E')
        self.assertEqual(table[50066]['30CC'][0], 'R_DEFEN_GUARD_ALIVE')
        self.assertNotIn('29F8', table.get(31, {}))
        self.assertEqual(table[53]['1FF4'][0], 'FDRG_DIE')
        self.assertNotIn('29F8', table[53])

    def test_spirit_cast(self):
        """82B802 检查状态十八和已绑定目标，失去目标不能凭吞食 ANI 发声。"""
        m = self.m
        self.install(0x3040, 0xe782c4)
        m.write(m.obj + 0x3090, 0)
        self.assertEqual(self.execute(0x82b802, 0x82ba05, edi=18), [])
        m.write(m.obj + 0x3090, m.last)
        self.assertEqual(self.execute(0x82b802, 0x82b83d, edi=18),
                         [(self.play, [0xe782c4, 0xffffffff, 0, 0])])

    def test_spirit_no_frame_table(self):
        """82734F 的 +3080 为空时即使 +306C 登记两项，也不播放原槽零或一的攻击帧声。"""
        m = self.m
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01c3'))
        m.write(m.obj + 0x3080, 0, 0, 0)
        m.write(m.obj + 0x3070, m.last, m.last + 0x38)
        for slot in [0, 1]:
            m.write(m.obj + 0x20dc, slot)
            self.assertEqual(self.execute(0x82734f, 0x8273ff), [])

    def test_dog_cry(self):
        """87539B 和 875407 按 D1 判断是否请求 18。零阈值连最小随机数也不满足。"""
        pvf = original_monster_archive()
        monsters = registry(pvf, 'monster')
        for idx in [1073, 1074, 1075, 1076, 55006]:
            script = pvf.read(monsters[idx]).decode('cp949', 'replace')
            script = re.sub(r'//[^\n]*|/\*.*?\*/', '', script, flags=re.S)
            data = re.search(r'\[int data\]([^\[]+)', script)[1].split()
            self.assertEqual(int(data[1]), 0, idx)
        m = self.m
        getter = m.stop + 0x600
        m.write(m.slots + 0x1d8, getter)
        m.stub(getter, 1, 1, result=0)
        m.stub(0x92b830, 0, 1, result=0)
        for mode, end in [(4, 0x8753dd), (13, 0x875449)]:
            start = m.read(0x8754a4 + m.cpu.mem_read(0x8754c4 + mode, 1)[0] * 4)
            self.assertEqual(self.execute(start, end), [(getter, [1]), (0x92b830, [0])])
        self.assertEqual(self.execute(0x875092, 0x8750a7),
                         [(self.play, [0xe7e104, 0xffffffff, 0, 0])])

    def test_slots(self):
        """4BDD19 接收组零和延迟，4CAE37 停止同组，攻击、受击及唤醒默认组为负一。"""
        for start, end, slot, pointer, group, delay in [
            (0x4bdcf5, 0x4bdd1f, 0x1f3c, 0xe7a9f8, 0, 5000),
            (0x7a6e20, 0x7a6e3e, 0x1f7c, 0xe7a9dc, 0xffffffff, 0),
            (0x4cb7ee, 0x4cb816, 0x20e4, 0xe7e0f0, 0xffffffff, 0),
            (0x80d0b2, 0x80d0e0, 0x30cc, 0xe6c6c4, 0xffffffff, 0),
            (0x80b74d, 0x80b775, 0x30e8, 0xe6c6a0, 17, 0),
        ]:
            self.install(slot, pointer)
            self.assertEqual(self.execute(start, end), [(self.play, [pointer, group, 0, delay])])
        self.install(0x1ff4, 0xe7a9c0)
        self.assertEqual(self.execute(0x4cae0f, 0x4cae43), [
            (self.play, [0xe7a9c0, 0xffffffff, 0, 0]), (self.stop, [0]),
        ])

    def test_appear(self):
        """没有实际目标不消费，怪物类型 3、8 使用全局接口。"""
        m = self.m
        m.write(m.obj + 0x2430, 0)
        self.assertEqual(self.execute(0x50b54c, 0x50b5f0), [])
        m.write(m.obj + 0x2430, m.last)
        for kind in [0, 3, 8]:
            m.write(m.obj + 0x2268, kind)
            self.install(0x2698, 0xe7e13c)
            target = self.play if kind == 0 else 0x4498c0
            self.assertEqual(self.execute(0x50b54c, 0x50b5c5),
                             [(target, [0xe7e13c, 0xffffffff, 0, 0])])

    def test_delay(self):
        """执行 BEA215 的延迟链表。差一毫秒不发声，到期提交并移除，后续更新不再调用。"""
        m = self.m
        head, node = m.obj + 0x8000, m.obj + 0x8100
        m.write(m.obj + 0x1a94, head, 1)
        m.write(head, node, node)
        m.write(node, head, head, 0xe7a9f8, m.obj + 0x16c, 0, 5000, 0, 320, 0)
        m.stub(0xbea000, 8, 8)
        m.stub(0xc5abe3, 0, 1)
        m.write(m.stack + 8, 4999)
        self.assertEqual(self.execute(0xbea215, 0xbea292, edi=m.obj), [])
        self.assertEqual(m.read(node + 0x14), 1)
        m.write(m.stack + 8, 1)
        self.assertEqual(self.execute(0xbea215, 0xbea292, edi=m.obj), [
            (0xbea000, [0xe7a9f8, m.obj + 0x16c, 0, 0, 0, 320, 0, 0]), (0xc5abe3, [node]),
        ])
        self.assertEqual(m.read(m.obj + 0x1a98), 0)
        self.assertEqual(self.execute(0xbea215, 0xbea292, edi=m.obj), [])

    def test_timed_ambient(self):
        """5042C0 在任一间隔为空时不播放。到期后只按当前时刻重抽一次。"""
        m = self.m
        self.install(0x29f8, 0xe6a4b0)
        m.stub(0x402180, 0, result=5000)
        m.stub(0xbc3b90, 0, result=5000)
        m.stub(0xbc3c70, 0)
        m.stub(0x92b830, 0, 1, result=9999)
        m.stub(0xbc3bf0, 2, 2)
        for pair in [(0, 10000), (5000, 0)]:
            m.write(m.obj + 0x2a44, *pair)
            self.assertEqual(self.execute(0x5042c0, 0x504352), [])
        m.write(m.obj + 0x2a44, 5000, 10000)
        self.assertEqual(self.execute(0x5042c0, 0x504352)[2:], [
            (self.play, [0xe6a4b0, 0xffffffff, 0, 0]), (0xbc3c70, []),
            (0x92b830, [0]), (0xbc3bf0, [9999, 0]),
        ])

    def test_dog(self):
        """分开执行犬类原攻击槽与 +268 的命中条件，STUCK、撕咬和非攻击状态不触发 DOG_HIT。"""
        m = self.m
        self.assertEqual(m.read(0xe5210c + 0x268), 0x875720)
        self.assertEqual(m.read(0xe5210c + 0x238), 0x874ff0)
        vector = m.obj + 0x2c00
        m.write(vector + 4, vector + 8)
        m.skip(0x875126, 0x875162)
        for slot, end, tags in [(0, 0x875177, [0xe7e0f0]), (1, 0x8751ad, [0xe7e0d8, 0xe7e0c4]),
                                (2, 0x875177, [])]:
            m.write(vector + 8, slot)
            self.assertEqual(self.execute(0x87511e, end, edi=vector),
                             [(self.play, [tag, 0xffffffff, 0, 0]) for tag in tags])
        # 隔离映像以当前对象字段代替 402180 访问器的返回值。
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01c3'))
        for state, slot, stuck in [(0, 0, 0), (8, 1, 0), (8, 0, 1), (8, 0, 0)]:
            m.write(m.obj + 0x1e20, state)
            m.write(m.obj + 0x20dc, slot)
            m.write(m.stack + 0x10, stuck)
            expected = [(self.play, [0xe7e168, 0xffffffff, 0, 0])] if (state, slot, stuck) == (8, 0, 0) else []
            self.assertEqual(self.execute(0x875828, 0x87585f, ebx=m.obj + 0x1e20), expected)


if __name__ == '__main__':
    unittest.main()
