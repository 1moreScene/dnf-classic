"""在隔离的 Citris-60 原指令中检查 CNAIMonster 的两次选敌入口和目的地时序。"""
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP
from reference_game_windows_exe import OriginalGameWindows


class ScriptSearch(OriginalGameWindows):
    """只给出一只怪物和两名可控的敌人。保留原类型、队伍、伪装、距离、计分及时间比较。"""

    clock = 0x2001000
    actor, player, other = 0x2010000, 0x2020000, 0x2030000
    world, members, ai = 0x2050000, 0x2051000, 0x2060000
    table = 0xdf48a4

    def __init__(self, think=500, destination=500, change=None):
        """先执行原复位和模板复制，再按 61300 的 MOB 参数启动独立时钟。"""
        super().__init__()
        # 数值字段以裸值存放。时钟由测试给定，BC3B90、BC3BF0 等仍按原位标志运行。
        for address, code in [
            (0x402180, '8b01c3'), (0x404540, '8b4424048b008901c20400'),
            (0xbc3ed0, '8b4424048b002101c20400'), (0xbc3f30, '8b4424048b000901c20400'),
            (0x4106c0, '8b4424042b0500100002894118c20400'), (0xbd05e0, 'a100100002c3'),
            # 远距离攻击树返回 −1，目的地树返回 0。74 不通过 61300 的出招概率。
            (0x546140, 'b8010000002b442404c20400'), (0x92b830, 'b84a000000c3'),
            # +94 返回对象头预置的坐标，+434 无异常，+56C 只记录语音请求，+6B8 截断转向。
            (self.read(self.table + 0x94), '8b4424048b448104c20400'),
            (self.read(self.table + 0x434), '31c0c20400'),
            (self.read(self.table + 0x56c), 'c20800'), (self.read(self.table + 0x6b8), 'c3'),
        ]:
            self.cpu.mem_write(address, bytes.fromhex(code))
        self.write(self.actor, self.table, 720, 300)
        self.write(self.actor + 0xb4, 0x211, 0x211)  # +2C 的类型掩码和 +28 返回的对象类型
        self.write(self.actor + 0xd4, self.world)
        self.write(self.actor + 0x47c, 100)
        self.write(self.actor + 0x2d68, 61300)
        self.write(self.actor + 0x3008, self.ai)
        self.write(self.actor + 0x3018, 1)
        self.write(self.actor + 0x308c, -1)
        self.run(0xbc3cb0, self.actor + 0x305c, 1)
        self.run(0xbc3bf0, self.actor + 0x305c, 3000, 0)
        for target, x in [(self.player, 161), (self.other, 420)]:
            self.write(target, self.table, x, 300)
            self.write(target + 0xb4, 0x111, 0x111)
            self.write(target + 0x1e0, 45)
        self.candidates(self.player)
        self.run(0x5471e0, self.ai)
        self.write(self.ai, self.actor)
        self.write(self.ai + 0x334, self.actor)
        template = self.actor + 0x2d70
        self.run(0x4d7420, template)
        self.write(template + 4, think, destination)
        self.write(self.actor + 0x2fa8, 70, 70, 3000)
        self.write(template + 0x244, 400)
        if change is not None:
            self.write(template + 0x24c, int(change))
        self.run(0x9034c0, self.ai + 4, template)
        self.run(0x544c90, self.ai)
        self.events = []
        for address in (0x7ac995, 0x7ac9db, 0x7ac9f0, 0x7aca5c, 0x7abc10,
                        self.read(self.table + 0x56c), self.read(self.table + 0x64c)):
            self.cpu.hook_add(UC_HOOK_CODE, self.capture, begin=address, end=address)

    def run(self, address, instance, *args):
        """按 thiscall 调用原指令，执行超出预算不能计为返回。"""
        result = self.call(address, instance, *args)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == self.stop
        return result

    def candidates(self, *actors):
        """用给定次序填充世界 +90 的活动对象表。"""
        self.write(self.world + 0x90, self.members, self.members + 4 * len(actors))
        self.write(self.members, *actors)

    def capture(self, cpu, pc, size, user):
        """按实际调用次序记录搜索、两棵树、语音以及提交的坐标。"""
        if pc == self.read(self.table + 0x56c):
            self.events.append(('speech', self.read(cpu.reg_read(UC_X86_REG_ESP) + 4)))
        elif pc == self.read(self.table + 0x64c):
            sp = cpu.reg_read(UC_X86_REG_ESP)
            self.events.append(('move', self.read(sp + 4), self.read(sp + 8)))
        else:
            self.events.append({0x7ac995: 'empty', 0x7ac9db: 'periodic', 0x7ac9f0: 'attack',
                                0x7aca5c: 'select', 0x7abc10: 'destination'}[pc])

    def tick(self, now):
        """从 +38 许可检查进入 +6EC，停在独立的下一个计时消费者前。"""
        self.events.clear()
        self.write(self.clock, now)
        self.cpu.reg_write(UC_X86_REG_ESI, self.actor)
        self.cpu.reg_write(UC_X86_REG_ESP, self.stack)
        self.cpu.emu_start(0x7ada0f, 0x7ada24, count=50000)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == 0x7ada24
        return list(self.events)

    def target(self):
        """读取 4CD570 实际选择的命令或普通 AI 目标。"""
        return self.run(0x4cd570, self.ai)


class ScriptTargetSearchTests(unittest.TestCase):
    """按每次调用的实参顺序检查目标、目的地和两棵树的相互影响。"""

    think = ['periodic', 'attack', 'select']

    def test_start_and_first_destination(self):
        """取得目标不提前触发两钟，第一次目的地用模式 14，第二次才追击。"""
        m = ScriptSearch()
        self.assertEqual([m.read(m.ai + k) for k in (0x6c, 0x248, 0x24c, 0x250)],
                         [50, 400, 1500, 1])
        self.assertEqual([m.read(m.ai + k) for k in (0x2d0, 0x308, 0x3e8, 0x440, 0x444)],
                         [0, 0, 14, 0xffffffff, 0xffffffff])
        m.write(m.actor + 0x2430, m.other)
        self.assertEqual(m.tick(0), ['empty', ('speech', 25)])
        self.assertEqual(m.target(), m.player)
        self.assertEqual(m.read(m.actor + 0x2430), m.other)
        self.assertEqual(m.tick(499), [])
        self.assertEqual(m.tick(500), ['destination', ('move', 720, 300)] + self.think)
        self.assertEqual(m.read(m.ai + 0x3e8), 0)
        self.assertEqual(m.tick(1000), ['destination', ('move', 183, 300)] + self.think)
        self.assertEqual(m.read(m.actor + 0x265c), 183)

    def test_enter_vision_exactly_when_both_clocks_fire(self):
        """距离 560 时逐次重搜，进入 559 的当次仍先消费空目标，随后连续搜两次。"""
        m = ScriptSearch()
        m.write(m.player + 4, 160)
        for t in (0, 1, 499):
            self.assertEqual(m.tick(t), ['empty'])
        self.assertEqual(m.tick(500), ['destination', 'empty'] + self.think)
        self.assertEqual(m.target(), 0)
        m.write(m.player + 4, 161)
        self.assertEqual(m.tick(1000), ['destination', 'empty', ('speech', 25)] + self.think)
        self.assertEqual(m.target(), m.player)
        self.assertEqual(m.tick(1500), ['destination', ('move', 183, 300)] + self.think)

    def test_leave_vision_before_periodic_search(self):
        """本轮先按旧目标的新坐标提交，再丢失目标。下轮空目标不会覆盖此前的目的地。"""
        m = ScriptSearch()
        m.tick(0)
        m.tick(500)
        m.write(m.player + 4, 160)
        self.assertEqual(m.tick(700), [])
        self.assertEqual(m.target(), m.player)
        self.assertEqual(m.tick(1000), ['destination', ('move', 182, 300), 'periodic',
                                       ('speech', 26), 'attack', 'select'])
        self.assertEqual(m.target(), 0)
        self.assertEqual(m.tick(1001), ['empty'])
        self.assertEqual(m.tick(1500), ['destination', 'empty'] + self.think)
        self.assertEqual(m.read(m.actor + 0x265c), 182)

    def test_reselect_and_keep_first_on_tie(self):
        """仅周期搜索切换有效目标，同分保留世界列表首项，切换不发得失目标语音。"""
        m = ScriptSearch()
        m.tick(0)
        m.tick(500)
        m.candidates(m.player, m.other)
        self.assertEqual(m.tick(700), [])
        self.assertEqual(m.tick(1000), ['destination', ('move', 183, 300)] + self.think)
        self.assertEqual(m.target(), m.other)
        m.write(m.player + 4, 420)
        self.assertEqual(m.tick(1500), ['destination', ('move', 442, 300)] + self.think)
        self.assertEqual(m.target(), m.player)

    def test_recent_attacker_bonus(self):
        """61714 的前三项为 100、80、60，4BB120 通过 +5D8 读取基类最近攻击者。"""
        m = ScriptSearch()
        m.write(m.actor + 0x2d68, 61714)
        m.write(m.ai + 0x6c, 100, 80, 60)
        m.write(m.ai + 0x248, 640)
        m.write(m.player + 4, 570)
        m.write(m.other + 4, 370)
        m.candidates(m.player, m.other)
        m.write(m.ai + 0x2b4, m.other)
        self.assertEqual(m.tick(0), ['empty', ('speech', 25)])
        self.assertEqual(m.target(), m.player)
        self.assertEqual(m.run(0x546650, m.ai, m.other), 45)
        m.write(m.actor + 0x2434, m.other)
        self.assertEqual(m.run(0x4bb120, m.actor), m.other)
        self.assertEqual(m.run(0x546650, m.ai, m.player), 76)
        self.assertEqual(m.run(0x546650, m.ai, m.other), 125)
        self.assertEqual(m.tick(500), ['destination', ('move', 720, 300)] + self.think)
        self.assertEqual(m.target(), m.other)

    def test_command_overrides_ordinary_target_until_end_of_tick(self):
        """命令跳过空目标入口，仍更新普通目标，到期当轮仍按命令计算目的地。"""
        m = ScriptSearch()
        m.run(0x544dc0, m.ai, 1, 1000, m.other)
        self.assertEqual(m.tick(0), [])
        self.assertEqual(m.read(m.ai + 0x2d0), 0)
        self.assertEqual(m.tick(500), ['destination', ('move', 720, 300)] + self.think)
        self.assertEqual(m.read(m.ai + 0x2d0), m.player)
        self.assertEqual(m.target(), m.other)
        self.assertEqual(m.tick(1000), ['destination', ('move', 442, 300)] + self.think)
        self.assertEqual(m.read(m.ai + 0x2d4), 0xffffffff)
        self.assertEqual(m.target(), m.player)
        self.assertEqual(m.tick(1500), ['destination', ('move', 183, 300)] + self.think)

    def test_remove_object_clears_both_targets_before_expiry(self):
        """对象离场时清关联引用，命令号仍在也能立即重新搜索。"""
        m = ScriptSearch()
        m.tick(0)
        m.tick(500)
        m.run(0x544dc0, m.ai, 1, 1000, m.player)
        m.write(m.ai + 0x2b4, m.player)
        m.candidates(m.other)
        m.run(0x544ed0, m.ai, m.player)
        self.assertEqual([m.read(m.ai + k) for k in (0x2b4, 0x2d0, 0x308, 0x2d4)], [0, 0, 0, 1])
        self.assertEqual(m.tick(700), ['empty', ('speech', 25)])
        self.assertEqual(m.target(), m.other)
        self.assertEqual(m.tick(1000), ['destination', ('move', 442, 300)] + self.think)

    def test_no_change_target_rearms_one_search_after_death(self):
        """模板 +24C 为零时，死亡首次被检测到只恢复下一次改写许可。"""
        m = ScriptSearch(change=False)
        m.tick(0)
        m.tick(500)
        m.candidates(m.player, m.other)
        m.tick(1000)
        self.assertEqual((m.target(), m.read(m.ai + 0x48c)), (m.player, 0))
        m.write(m.player + 0x1e18, 1)
        m.tick(1500)
        self.assertEqual((m.target(), m.read(m.ai + 0x48c)), (m.player, 1))
        m.tick(2000)
        self.assertEqual((m.target(), m.read(m.ai + 0x48c)), (m.other, 0))

    def test_busy_actor_still_searches_empty_and_consumes_both_clocks(self):
        """动作中能发现目标，但错过的两个到期调用不会在恢复时补发。"""
        m = ScriptSearch()
        m.write(m.actor + 0x1e20, 8)
        self.assertEqual(m.tick(0), ['empty', ('speech', 25)])
        self.assertEqual(m.tick(500), [])
        m.write(m.actor + 0x1e20, 0)
        self.assertEqual(m.tick(600), [])
        self.assertEqual(m.tick(1000), ['destination', ('move', 720, 300)] + self.think)
        self.assertEqual(m.tick(1500), ['destination', ('move', 183, 300)] + self.think)

    def test_independent_intervals(self):
        """思考先到期时，首次计算目的地就能使用上次思考选中的模式。"""
        m = ScriptSearch(think=300, destination=500)
        self.assertEqual(m.tick(0), ['empty', ('speech', 25)])
        self.assertEqual(m.tick(299), [])
        self.assertEqual(m.tick(300), self.think)
        self.assertEqual(m.tick(500), ['destination', ('move', 183, 300)])
        self.assertEqual(m.tick(600), self.think)

    def test_dispatch_and_destination_permission(self):
        """区分怪物 +38 禁止分派和 +3018 禁止提交目的地。"""
        m = ScriptSearch()
        m.write(m.actor + 0x2d68, 0)
        self.assertEqual(m.tick(0), [])
        self.assertEqual(m.tick(500), [])
        m.write(m.actor + 0x2d68, 61300)
        m.write(m.actor + 0x3018, 0)
        self.assertEqual(m.tick(501), ['destination', 'empty', ('speech', 25)] + self.think)
        self.assertEqual(m.tick(1001), ['destination'] + self.think)
        self.assertEqual(m.target(), m.player)

    def test_restart_clocks_uses_actual_frame_time(self):
        """两钟从启动时刻开始，迟到后从实际执行时刻重计，跨多轮也只执行一次。"""
        m = ScriptSearch()
        m.write(m.clock, 1234)
        m.run(0x544c90, m.ai)
        self.assertEqual(m.tick(1234), ['empty', ('speech', 25)])
        self.assertEqual(m.tick(1733), [])
        self.assertEqual(m.tick(1810), ['destination', ('move', 720, 300)] + self.think)
        self.assertEqual(m.tick(2309), [])
        self.assertEqual(m.tick(2310), ['destination', ('move', 183, 300)] + self.think)

    def test_intelligence_overrides_next_destination(self):
        """智力计时到期时先提交旧落点，再令下一轮模式 2 在横距 460 时保持自己双轴。"""
        m = ScriptSearch()
        m.write(m.player + 4, 260, 350)
        m.tick(0)
        m.tick(500)
        self.assertEqual(m.tick(3000), ['destination', ('move', 282, 350), 'periodic', 'attack'])
        self.assertEqual((m.read(m.actor + 0x308c), m.read(m.ai + 0x3e8)), (4, 2))
        self.assertEqual(m.tick(3500), ['destination', ('move', 720, 300), 'periodic', 'attack'])
        self.assertEqual((m.read(m.actor + 0x265c), m.read(m.actor + 0x2658)), (720, 300))


if __name__ == '__main__':
    unittest.main()
