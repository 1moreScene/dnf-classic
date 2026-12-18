"""独立执行原指针入口并核对基础状态，不连接用户桌面。"""
import unittest
from reference_game_cursor_exe import OriginalGameCursor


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

    def test_native_lock_cursor(self):
        """类型 10 和 11 共享 EBE9B0 的十步动画，左键按下直接显示末帧。"""
        original = OriginalGameCursor()
        for kind, last in ((10, 160), (11, 164)):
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
        for mode,idle,down in [(4,64,67),(5,68,71),(6,9,9),(7,114,117)]:
            original.proc(0,cursor_type=mode)
            self.assertEqual(original.draw(0,cursor_type=mode)[0],idle)
            self.assertEqual(original.draw(1,cursor_type=mode)[0],down)

    def test_native_idle_movement_buttons_and_resident_slots(self):
        """逐一覆盖两秒边界、移动、左右按下边沿与常驻窗口条件。"""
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
