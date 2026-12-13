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
