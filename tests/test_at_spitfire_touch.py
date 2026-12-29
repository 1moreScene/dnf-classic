"""通过客户端 Rust 用例驱动实际多指、技能环、场景与画布，再独立核对宽屏图像。"""
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

from test_ui_runtime import png

ROOT = Path(__file__).resolve().parents[1]


class AtSpitfireTouch(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        """可复用同次构建的客户端单元测试程序，避免并发会话重复占用 Cargo 目录。"""
        replay = os.environ.get('DNF_AT_SPITFIRE_TOUCH_REPLAY')
        if replay:
            # 若本次合集已经跑完三个 Rust 用例，同一组 PNG 可供 Python 单独复核。
            cls.folder = Path(replay).resolve(strict=True)
            for name in ['scope-6', '1040-c4-thrown', '1040-scope-safe']:
                if not (cls.folder / f'{name}.png').is_file():
                    raise FileNotFoundError(f'帧集不完整，缺少 {name}.png')
            return
        output = os.environ.get('DNF_AT_SPITFIRE_TOUCH')
        if output:
            cls.folder = Path(output).resolve()
            cls.folder.mkdir(parents=True, exist_ok=True)
        else:
            tmp = tempfile.TemporaryDirectory(prefix='at_spitfire_touch_')
            cls.addClassCleanup(tmp.cleanup)
            cls.folder = Path(tmp.name)
        binary = os.environ.get('DNF_AT_SPITFIRE_CLIENT')
        if binary:
            command = [binary]
        else:
            command = ['cargo', '--offline', '--locked', 'test', '-p', 'dnf-client', '--lib', '--']
        cases = ['touch_pad::tests::at_spitfire::at_spitfire_mobile_grenades',
                 'actor_view::at_spitfire_hud::at_spitfire_scope_hud',
                 'actor_view::at_spitfire_hud::at_spitfire_scope_mobile_safe_area']
        subprocess.run([*command, '--exact', *cases], check=True, cwd=ROOT,
                       env={**os.environ, 'DNF_AT_SPITFIRE_TOUCH': str(cls.folder)})

    def frame(self, name, expected):
        """按 PNG 自身尺寸计算行宽，宽屏留边按实际画布处理。"""
        width, height, rows = png(self.folder / f'{name}.png')
        self.assertEqual((width, height), (expected, 480))
        self.assertTrue(all(len(row) == width * 3 for row in rows))
        return rows

    def test_grenades(self):
        """装填后、跳起、空投和空仓 CD 的触屏像素应能区分。"""
        for be, he in [(2868, 1320), (2400, 1080), (2340, 1080)]:
            width = (be * 480 + he - 1) // he
            seq = [self.frame(f'{width}-{stage}', width)
                   for stage in ('loaded', 'jump', 'thrown', 'cooldown')]
            for a, b in zip(seq, seq[1:]):
                self.assertGreater(sum(u != v for u, v in zip(a, b)), 0)
            # 中央物品栏之上的余次框应随实际库存删除。避开两侧手势按键。
            x = (width - 640) // 2 + 176
            self.assertTrue(any(seq[0][i][x*3:(x+58)*3] != seq[3][i][x*3:(x+58)*3]
                                for i in range(240, 409)))

    def test_c4(self):
        """手雷右侧的 C4 余量栏应从准备时的库存减一，右边快捷环动画不计入。"""
        width = 1040
        ready, thrown = (self.frame(f'{width}-c4-{s}', width) for s in ('ready', 'thrown'))
        x = (width - 640) // 2 + 177 + 58
        last_digit = slice((x + 40) * 3, (x + 55) * 3)
        self.assertTrue(any(ready[y][last_digit] != thrown[y][last_digit] for y in range(240, 410)))

    def test_mobile_scope(self):
        """宽屏下装填条完整显示在本次物品栏或 C4 槽的上方。"""
        for width, bottom in [(1043, 409), (1067, 376), (1040, 376)]:
            rows = self.frame(f'{width}-scope-safe', width)
            left = (width - 640) // 2
            for a, b in [(166, 320), (320, 474)]:
                columns = slice((left + a)*3, (left + b)*3)
                self.assertTrue(any(rows[y][columns] != rows[bottom - 1][columns]
                                    for y in range(bottom - 14, bottom - 1)))

    def test_scope(self):
        """以 854×480 的原坐标范围检查弹壳和镜像展开后装填条的左右两段。"""
        idle = self.frame('scope-0', 854)
        moving = self.frame('scope-2', 854)
        ready = self.frame('scope-4', 854)
        # 出现段先覆盖左边，常驻段两边均为 monolayer。遮罩覆盖整列本身是原版结果。
        self.assertEqual({r[:3] for r in moving}, {ready[0][:3]})
        self.assertEqual({r[-3:] for r in moving}, {idle[0][-3:]})
        self.assertEqual({r[:3] for r in ready} | {r[-3:] for r in ready}, {ready[0][:3]})
        self.assertLess(sum(ready[0][:3]), sum(idle[0][:3]))
        fire = self.frame('scope-5', 854)
        left = (854 - 640) // 2
        for x0, x1 in [(166, 320), (320, 474)]:
            rect = slice((left+x0)*3, (left+x1)*3)
            self.assertTrue(any(idle[y][rect] != ready[y][rect] for y in range(415, 429)))
        x0, x1 = (left + 560) * 3, (left + 608) * 3
        self.assertTrue(any(ready[y][x0:x1] != fire[y][x0:x1] for y in range(200, 216)))


if __name__ == '__main__':
    unittest.main()
