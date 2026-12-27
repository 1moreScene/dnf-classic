"""独立执行原指针入口并核对基础状态，不连接用户桌面。"""
import unittest
from reference_game_cursor_exe import OriginalGameCursor
from viewport import INSET, SIZE


class GameCursor(unittest.TestCase):
    """用原机器码验证常量与状态门，Rust 完整接线另在真实会话测试中覆盖。"""
    def test_native_button_frames_and_draw_origin(self):
        """按下与释放先走原消息分支，绘制不得把源图热点另行偏移。"""
        original=OriginalGameCursor()
        self.assertEqual(original.mouse_transition(True),(1,1))
        self.assertEqual(original.mouse_transition(False),(8,0))
        for state,expected in [(0,62),(1,63),(2,62),(8,62)]:
            frame,draw=original.draw(state,(-3,479),173)
            self.assertEqual(frame,expected)
            self.assertEqual(draw,(0xfffffffd,479,0x2030000,0x3f800000,0x3f800000,0,0xadffffff,0x4f800000,0x4f800000))

    def test_native_skill_buttons(self):
        """将技能栏按钮写入的类型直接交给原指针，核对松开和按住时的帧。"""
        original = OriginalGameCursor()
        for button, expected, idle, down in ((1, 10, 157, 160), (2, 11, 161, 164)):
            mode = original.skill_button(button)
            self.assertEqual(mode, expected)
            original.proc(0, cursor_type=mode)
            self.assertEqual(original.draw(0, cursor_type=mode)[0], idle)
            self.assertEqual(original.draw(1, cursor_type=mode)[0], down)

    def test_both_mouse_inputs(self):
        """高位和窗口消息都能分别保持两个键，右键本身不产生手形按下帧。"""
        original = OriginalGameCursor()
        self.assertEqual(original.direct_input(1, 1), (1, 2, (1, 1, 1, 1)))
        self.assertEqual(original.direct_input(0, 1), (8, 2, (0, 0, 1, 1)))
        self.assertEqual(original.direct_input(0, 1), (8, 2, (0, 0, 1, 1)))
        self.assertEqual(original.direct_input(0, 0), (8, 16, (0, 0, 0, 0)))
        self.assertEqual(original.mouse_transition(True, right=True), (2, 1))
        self.assertEqual(original.render_control(0, 0)[0], [62])
        original.mouse_transition(True)
        self.assertEqual(original.render_control(0, 0)[0], [63])
        self.assertEqual(original.mouse_transition(False, right=True), (16, 0))
        self.assertEqual(original.render_control(0, 0)[0], [63])
        original.mouse_transition(False)
        self.assertEqual(original.render_control(0, 0)[0], [62])

    def test_native_hit_release(self):
        """执行两层原控件命中，核对释放目标、重叠顺序、双键同帧与释放码消费。"""
        original = OriginalGameCursor()
        root, back, front = 0x2040000, 0x2041000, 0x2042000
        original.control(back, (10, 10, 20, 20), kind=0)
        original.control(front, (20, 20, 20, 20), kind=0)
        original.control(root, (-INSET, 0, *SIZE), [back, front])
        none = 0xFFFFFFFF

        def hit(point, left, right):
            """模拟本帧清空命中结果并执行 BC9960，保留按键码供断言。"""
            original.write(0x107F0A0, none, none, none, none)
            original.write(0x12907C4, point, point, left, right)
            original.call(0xBC9960, root)
            return tuple(original.read(k) for k in (0x107F0A0, 0x107F0A4, 0x107F0A8,
                                                     0x12907CC, 0x12907D0))

        self.assertEqual(hit(10, 1, 0), (none, none, back, 1, 0))
        self.assertEqual(hit(20, 8, 0), (front, none, none, 0, 0))
        self.assertEqual(hit(39, 0, 2), (none, none, front, 0, 2))
        self.assertEqual(hit(19, 0, 16), (none, back, none, 0, 0))
        self.assertEqual(hit(25, 8, 16), (front, none, none, 0, 16))
        self.assertEqual(hit(40, 8, 16), (none, none, none, 8, 16))
        original.cpu.mem_write(front + 0x11, b'\x00')
        self.assertEqual(hit(25, 0, 16), (none, back, none, 0, 0))

    def test_native_control_layers(self):
        """验证回调身份、隐藏、拖拽原点、私商店浮标及普通手形覆盖顺序。"""
        original = OriginalGameCursor()
        self.assertEqual(original.render_control(1, 0, visible=False), ([], []))
        self.assertEqual(original.render_control(10, 0, same=False), ([], []))
        for kind in (1, 2):
            self.assertEqual(len(original.render_control(kind, 0)[1]), 1)
            frames, draws = original.render_control(kind, 0, held=0x2060000)
            self.assertEqual(frames, [62])
            self.assertEqual(draws[0], (85, 190, 0x2060000))
            self.assertEqual(draws[1][:2], (100, 200))
        for kind in (16, 17):
            self.assertEqual(original.render_control(kind, 0, mode=2)[0], [62])
            for now, alpha in ((0, 150), (225, 200), (675, 100), (900, 150)):
                frames, draws = original.render_control(kind, now)
                self.assertEqual(frames, [3, 62])
                self.assertEqual((draws[0][:2], draws[0][6] >> 24), ((85, 169), alpha))
                self.assertEqual(draws[1][:2], (100, 200))

    def test_native_right_release_modes(self):
        """非零模式经过技能窗和快捷栏，拖动保留，其他未消费模式在地图判断前清零。"""
        original = OriginalGameCursor()
        for kind in range(1, 35):
            self.assertEqual(original.release_over_skills(kind), kind if kind in (1, 2) else 0)

    def test_native_all_cursor_types(self):
        """遍历 0 到 34，核对完整回调在动画边界、按住左键和按住右键时的选帧。"""
        original = OriginalGameCursor()
        ends = {3: 67, 4: 67, 5: 71, 7: 117, 8: 134, 9: 113, 10: 160, 11: 164,
                12: 172, 13: 168, 14: 196, 15: 200, 19: 208, 20: 204, 21: 63,
                22: 63, 23: 232, 24: 254, 25: 262, 26: 258, 27: 266, 28: 270,
                29: 278, 30: 274, 31: 282, 32: 286, 33: 270, 34: 290}
        for kind in range(35):
            for now in sorted(set(range(0, 1001, 100)) | set(range(0, 901, 180))):
                if kind in ends:
                    down = ends[kind]
                    idle = down + (-3, -3, -3, -3, -3, -2, -1, 0, -1, -2)[now // 100 % 10]
                elif kind == 6:
                    idle = down = 9
                elif kind == 18:
                    idle = down = 4 + now // 180 % 5
                else:
                    idle, down = 62, 63
                for left, right, expected in ((False, False, idle), (False, True, idle),
                                              (True, True, down), (True, False, down)):
                    original.mouse_transition(left)
                    original.mouse_transition(right, right=True)
                    self.assertEqual(original.render_control(kind, now)[0][-1], expected,
                                     (kind, now, left, right))

    def test_native_npc_priority(self):
        """模拟 554EB0 返回单条记录，核对 216 覆盖技能、区域限制和目标编号例外。"""
        import struct
        original = OriginalGameCursor()
        original.npc()
        original.write(0x2073000, 0x2074000)
        original.cpu.mem_write(0x554EB0, b'\x8b\x44\x24\x04\xc7\x40\x04' + struct.pack('<I', 0x2073000)
                               + b'\xc7\x40\x08' + struct.pack('<I', 0x2073004) + b'\xc2\x08\x00')
        for value, flag, first in ((1, 0, 220), (2, 0, 216), (3, 0, 216), (1, 1, 216)):
            original.write(0x2074084, value)
            original.cpu.mem_write(0x20741B2, bytes([flag]))
            for step in range(5):
                original.proc(step * 180)
                self.assertEqual(original.draw(0, (200, 110))[0], first + step % (3 if first == 220 else 4))
        original.write(0x108BDD8, 0x2075000)
        original.write(0x20754E8, 4)
        original.proc(0)
        self.assertEqual(original.draw(0, (200, 110))[0], 62)
        original.write(0x2060000, 0x16)
        self.assertEqual(original.draw(0, (200, 110))[0], 216)

    def test_native_action_cursor(self):
        """锁定、解除、装扮转换和镶孔生成器共享 EBE9B0 的十步动画，左键按下直接显示末帧。"""
        original = OriginalGameCursor()
        for kind, last in ((10, 160), (11, 164), (0x1C, 270), (0x21, 270)):
            for step, delta in enumerate((-3, -3, -3, -3, -3, -2, -1, 0, -1, -2, -3)):
                for time in (step * 100, step * 100 + 99):
                    original.proc(time, cursor_type=kind)
                    self.assertEqual(original.draw(0, cursor_type=kind)[0], last + delta)
                    self.assertEqual(original.draw(1, cursor_type=kind)[0], last)

    def test_native_town_character_and_cursor(self):
        """同一脚点按原顺序选中其他玩家，按下不覆盖悬停帧，离开后回到基础帧。"""
        original = OriginalGameCursor()
        near, far, local = 0x2050000, 0x2060000, 0x2070000
        actors = [far, near, local]
        for point in ((169, 300), (230, 300), (200, 199), (200, 310)):
            self.assertEqual(original.town_pick(point, actors, local), 0)
        self.assertEqual(original.town_pick((200, 300), [local], local), 0)
        for point in ((170, 200), (229, 309), (200, 300)):
            self.assertEqual(original.town_pick(point, actors, local), near)
        for now, expected in [(0,124), (179,124), (180,125), (360,126), (540,127), (719,127), (720,124)]:
            original.proc(now)
            for down in (0, 1):
                self.assertEqual(original.draw(down)[0], expected)
        original.town_pick((230, 300), actors, local)
        self.assertEqual(original.draw(0)[0], 62)

    def test_native_npc(self):
        """脚点 (200,300)、首帧高度 100。顶部第一像素仍是主体，随后才进入技能区。"""
        original=OriginalGameCursor()
        actor=original.npc()
        for x,y,part in [(99,110,0),(100,110,2),(299,110,2),(300,110,0),(200,99,0),
                         (200,100,1),(200,101,2),(200,186,2),(200,187,1),(200,309,1),(200,310,0)]:
            self.assertEqual(original.call(0x4a2d10,actor,x,y),part,(x,y))
            if part:
                for now in [0,179,180,359,360,539,540,719,720]:
                    original.proc(now)
                    frame=120+now//180%4 if part==1 else 220+now//180%3
                    self.assertEqual(original.draw(0,(x,y))[0],frame,(x,y,now))
        original.write(0x2071014,1)
        original.proc(0)
        self.assertEqual(original.draw(0,(200,110))[0],120)
        for mode,idle,down in [(3,64,67),(4,64,67),(5,68,71),(6,9,9),(7,114,117)]:
            original.proc(0,cursor_type=mode)
            self.assertEqual(original.draw(0,cursor_type=mode)[0],idle)
            self.assertEqual(original.draw(1,cursor_type=mode)[0],down)

    def test_native_held_button_idle_timer(self):
        """静止按住任意键时持续刷新时间，松开本身不刷新空闲时间。"""
        for right in (False, True):
            original = OriginalGameCursor()
            original.mouse_transition(True, right=right)
            for now in (2000, 4000, 6000):
                original.now = now
                original.call(0xA6BAA0, original.object)
                self.assertEqual(original.read(original.object + 0x4C), now)
            original.mouse_transition(False, right=right)
            self.assertTrue(original.proc(7999))
            self.assertFalse(original.proc(8000))

    def test_native_idle_movement_buttons_and_resident_slots(self):
        """逐一覆盖两秒边界、移动、左右按住标志与常驻窗口条件。"""
        original=OriginalGameCursor()
        self.assertTrue(original.proc(1999))
        self.assertFalse(original.proc(2000))
        self.assertTrue(original.proc(3000,position=(1,0)))
        self.assertFalse(original.proc(5000,position=(1,0)))
        self.assertTrue(original.proc(5000,position=(1,0),left_pressed=True))
        self.assertFalse(original.proc(7000,position=(1,0)))
        self.assertTrue(original.proc(7000,position=(1,0),right_pressed=True))
        self.assertTrue(original.proc(10000,position=(1,0),resident=True))
        self.assertFalse(original.proc(12000,position=(1,0)))

    def test_native_other_modes_and_forced_visibility(self):
        """记录原其它模式及类型十七的显示门，不据此编造业务类型名称。"""
        for mode in [0,2,5]:
            original=OriginalGameCursor()
            self.assertTrue(original.proc(5000,mode=mode))
        original=OriginalGameCursor()
        self.assertTrue(original.proc(5000,cursor_type=17))
        self.assertFalse(original.proc(5000,cursor_type=0))


if __name__=='__main__':
    unittest.main()
