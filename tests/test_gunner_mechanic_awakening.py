"""按当前本机原件重新计算机械战神证据，对比已登记的地址段和行为。"""
import json
import os
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'tools'))
from gunner_mechanic_awakening import EVIDENCE, evidence, original_calls


def verify_frames(folder, skill, stages):
    """用独立 RGB 解码器检查阶段时钟、宽屏行距和双向出拳相对收尾背景的横向变化。"""
    from test_ui_runtime import png
    from viewport import check_frame
    samples = {}
    centers = []
    for right in ('false', 'true'):
        previous = -1
        rows = []
        for phase in range(stages):
            path, = folder.glob(f'{skill}-{right}-{phase}-*.png')
            check_frame(path)
            time = int(path.stem.split('-')[-1])
            assert time > previous, path
            previous = time
            width, height, pixels = png(path)
            assert len(pixels) == height and all(len(row) == width * 3 for row in pixels)
            assert not rows or rows[-1] != pixels, path
            rows.append(pixels)
        samples[right] = rows
        if skill == 67:
            # 先按行去掉不变背景，列号必须从真实画布行首开始计数，不能减居中 UI 边距。
            count = moment = 0
            for before, after in zip(rows[2], rows[-1]):
                if before == after:
                    continue
                for x in range(width):
                    pos = x * 3
                    if before[pos:pos+3] != after[pos:pos+3]:
                        moment += x
                        count += 1
            centers.append(moment / count)
    assert samples['false'][1] != samples['true'][1]
    if skill == 67:
        assert centers[0] < centers[1], centers
    return centers


class MechanicAwakening(unittest.TestCase):
    """分别检查指令行为以及归档入口。"""

    def test_original_branches(self):
        """替换五字节和血量输入，观察原对象字段与分支是否改变。"""
        rows = original_calls()
        self.assertEqual(rows['gaebolg_fields'][1], [103, 489, 3])
        self.assertEqual([r[-1] for r in rows['hp_gate']], [True, True, False] * 2)
        self.assertNotIn(60019, rows['robots'])
        self.assertEqual([r[-1] for r in rows['reactions']][:5], [[]] * 5)
        self.assertEqual(rows['reactions'][5][-1], [1, 0, 0, 700, 117])
        self.assertEqual(rows['reactions'][6][-1], [0, 0, 0, 489, 30])
        self.assertEqual([r[:3] for r in rows['cast_frames'] if r[-1] == '0x71edea'], [[0, 4, 1], [0, 7, 1]])
        self.assertEqual(rows['spirit_mode'], [[0, 24], [13, 13], [24, 24]])
        self.assertEqual(rows['spirit_launch'][2][-1], [42, 43, 46, 0, 3])

    def test_awakening_entries(self):
        """同时复查男女技能来源、导师、专用机器人的 MOB、动画和程序代码段。"""
        self.assertEqual(json.loads(json.dumps(evidence())), json.loads(EVIDENCE.read_text()))

    if os.environ.get('DNF_MECHANIC_AWAKENING_FRAMES'):
        def test_rendered_stages(self):
            """要求先由客户端回放生成一套完整的 67 和 68 双向阶段图。"""
            folder = Path(os.environ['DNF_MECHANIC_AWAKENING_FRAMES'])
            verify_frames(folder, 67, 6)
            verify_frames(folder, 68, 4)


if __name__ == '__main__':
    unittest.main()
