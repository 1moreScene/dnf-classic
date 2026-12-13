"""复核个人信息预览与 HUD 定位所依据的原指令，完整像素回归在城镇会话测试中。"""
import unittest
from reference_game_ui_presentation_exe import OriginalGameUiPresentation


class GameUiPresentation(unittest.TestCase):
    """原图形边界只记录参数，不启动桌面客户端。"""
    @classmethod
    def setUpClass(cls):
        """共用固定哈希映像与独占测试 CPU。"""
        cls.original=OriginalGameUiPresentation()

    def test_original_preview_rectangle_offsets_and_scale_restore(self):
        """六个职业走原初始化分支；剪裁与人物原点不能按统一身高猜测。"""
        for job,(dx,dy) in enumerate([(-10,92),(2,91),(-3,120),(0,76),(-11,102),(0,109)]):
            for rect in [(129,129,100,81),(142,98,100,81)]:
                clip,draw=self.original.preview(job,rect)
                x,y,w,h=rect
                self.assertEqual(clip,(x,y,x+w,y+h))
                self.assertEqual(draw,(self.original.graphics,x+w//2+dx,y+h//2+dy,0,0))

    def test_original_level_center_and_baseline(self):
        """字体度量与绘制分开，原有符号中心运算在短文本及超宽文本均有确定结果。"""
        for width in [0,1,24,25,30,31,37,38,100]:
            self.assertEqual(self.original.level_position(width),(20+int((37-width)/2),467))


if __name__=='__main__':
    unittest.main()
