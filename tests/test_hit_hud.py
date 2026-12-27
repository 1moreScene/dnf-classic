"""打击测试使用与地下城相同的 HUD，在真实离屏窗口坐标回放键鼠事件。"""
from viewport import INSET, SIZE
from pathlib import Path
import tempfile
import unittest

from test_job_actions import Replay, play, tap
from test_ui_runtime import png


def icons(state):
    """按真实槽号取得当帧已经绑定的图标与冷却。"""
    return {row['slot']: row['icon'] for row in state['skill_slots'] if row['icon']}


def capture(replay, folder, name):
    """保留完整场景，避免只截取角色而隐藏 HUD。"""
    path = Path(folder) / (name + '.png')
    replay.events.append(dict(type='checkpoint', name=name, screenshot=str(path)))
    return path


def pixels(rows, x, y, width, height):
    """独立读取 RGB 图像中的控件矩形。"""
    return [row[3*(INSET+x):3*(INSET+x+width)] for row in rows[y:y+height]]


class HitHud(unittest.TestCase):
    """同一套角色属性、槽位、技能实例贯穿打击测试的每次场景重建。"""

    def test_jobs(self):
        """六职业与异职业目标配对，显示操作者的图标，普通动作测试保持原样。"""
        for job, first in enumerate([(5, 46), (5, 46), (4, 47), (11, 12), (1, 8), (4, 47)]):
            with self.subTest(job=job), tempfile.TemporaryDirectory() as folder:
                r = Replay()
                path = capture(r, folder, 'entry')
                entry = play(job, r, True, (job + 1) % 6)['entry']
                self.assertEqual([row['slot'] for row in entry['skill_slots']],
                                 [*range(6), *range(216, 222)])
                self.assertEqual({slot: icon['id'] for slot, icon in icons(entry).items()},
                                 {0: first[0], 1: first[1], 2: 169})
                self.assertEqual(png(path)[:2], SIZE)
        r = Replay()
        r.checkpoint('entry')
        self.assertNotIn('skill_slots', play(3, r)['entry'])

    def test_interaction(self):
        """鼠标跨帧拖拽及封印，快捷键消耗、冷却和重置同步反映在 HUD。"""
        with tempfile.TemporaryDirectory() as folder:
            r = Replay()
            r.tick(32)
            start = capture(r, folder, 'start')
            r.events.append(dict(type='pointer', x=388, y=449))
            hover = capture(r, folder, 'hover')
            r.events.append(dict(type='mouse', down=True))
            r.tick(48)
            r.events.extend([dict(type='pointer', x=388, y=414), dict(type='mouse', down=False),
                             dict(type='pointer_leave')])
            tap(r, 'KeyA')
            r.checkpoint('empty')
            tap(r, 'KeyQ')
            r.tick(96)
            used = capture(r, folder, 'used')
            r.events.extend([dict(type='pointer', x=418, y=449), dict(type='right_mouse', down=True),
                             dict(type='right_mouse', down=False), dict(type='pointer_leave')])
            r.checkpoint('seal')
            tap(r, 'F2')
            reset = capture(r, folder, 'reset')
            states = play(3, r, True, 0)
            self.assertNotIn(0, icons(states['empty']))
            self.assertEqual(states['empty']['mp'], states['start']['mp'])
            self.assertLess(states['used']['mp'], states['start']['mp'])
            icon = icons(states['used'])[216]
            self.assertEqual(icon['id'], 11)
            self.assertGreater(icon['remaining_ms'], 0)
            self.assertEqual(icon['remaining_ms'], states['used']['cooldowns']['11'] - states['used']['now_ms'])
            self.assertTrue(icons(states['seal'])[1]['command_blocked'])
            self.assertEqual(icons(states['reset'])[0]['id'], 11)
            self.assertFalse(icons(states['reset'])[1]['command_blocked'])
            self.assertFalse(states['reset']['cooldowns'])
            self.assertEqual(states['reset']['mp'], states['start']['mp'])
            before, tooltip, after, restored = [png(path)[2] for path in (start, hover, used, reset)]
            self.assertNotEqual(pixels(before, 320, 280, 130, 110), pixels(tooltip, 320, 280, 130, 110))
            self.assertEqual(pixels(before, 12, 407, 56, 56), pixels(after, 12, 407, 56, 56))
            self.assertNotEqual(pixels(before, 572, 407, 56, 56), pixels(after, 572, 407, 56, 56))
            self.assertEqual(pixels(before, 572, 407, 56, 56), pixels(restored, 572, 407, 56, 56))

    def test_reset_during_right_press(self):
        """F2 重建后仍显示原位置的指针，但不能把释放沿提交给新槽位。"""
        r = Replay()
        r.events.extend([dict(type='pointer', x=420, y=451), dict(type='right_mouse', down=True)])
        tap(r, 'F2')
        r.events.append(dict(type='right_mouse', down=False))
        r.checkpoint('reset')
        r.events.extend([dict(type='right_mouse', down=True), dict(type='right_mouse', down=False)])
        r.checkpoint('clicked')
        s = play(0, r, True)
        self.assertFalse(icons(s['reset'])[1]['command_blocked'])
        self.assertTrue(icons(s['clicked'])[1]['command_blocked'])
