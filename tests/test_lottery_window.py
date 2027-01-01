"""袖珍罐的城镇回环与宽屏离屏回放。DNF_LOTTERY_FRAMES 可指定留存截图的目录。"""
from contextlib import closing
import os
from pathlib import Path
import shutil
import unittest

import mysql_database
from reference_characters import region
import test_booster as booster
from test_booster import OPEN, checkpoint, click, pointer, right_click
from test_ui_runtime import png


def tick(milliseconds):
    """只推进离屏角色会话的时钟，回包另行等待。"""
    return dict(type='tick', milliseconds=milliseconds)


def control(point, name):
    """按当前重建后的控件顺序取状态，避免跨帧缓存控件编号。"""
    return point['ui']['states'][point['control_names'].index(name)]


def spaces(point):
    """从该帧同步后的客户端背包读取实例和余量。"""
    return point['game_ui']['data']['inventory']['spaces']


class LotteryWindow(unittest.TestCase):
    """共用礼包测试的随机端口、独占临时库和桌面输入。"""
    for method in ('setUp', 'start', 'stop', 'tearDown', 'peer', 'ui', 'seed'):
        locals()[method] = getattr(booster.BoosterSession, method)

    def test_legacy(self):
        """51 号普通罐开罐四秒，原罐图标只轻微晃动，进度条必须持续推进。"""
        self.check_window(7000, 51, 4000, (0, 500, 1980, 3420), (260, 241, 161, 8))

    def test_upgradable_legacy(self):
        """106 号木罐的袖珍罐（圣职者武器）分开核对罐身动画、进度和实得结果。"""
        self.check_window(7191, 106, 5000, (0, 99, 100, 500, 2010, 2120, 2600, 3010, 3160, 4100, 4200, 4800),
                          (238, 306, 161, 8))

    def check_window(self, item, window, duration, samples, bar):
        """同一堆先取消再开罐，检查两次截止点、模态边界、频道发奖及关闭后的库存。"""
        self.seed([(0, 41, item, 2, 0, b'', 0)]).close()
        files = {}

        def capture(name):
            """以物品编号和开罐相对时刻区分每个宽屏检查点。"""
            files[name] = self.root.resolve() / f'{item}-{name}.png'
            return dict(type='checkpoint', name=str(name), screenshot=str(files[name]))

        wait = dict(type='wait_server')
        # 第五页位于两个弹窗之外。相同点击在弹窗关闭后必须恢复正常。
        switch = click('inventory:page:4')
        open_jar = right_click(348, 220) + [pointer(30, 30)]
        events = OPEN + [click('inventory:page:1')] + open_jar
        events += [tick(500), switch, checkpoint('blocked'), click('dialog-cancel'),
                   tick(duration), wait, checkpoint('cancelled')]
        events += open_jar
        last = 0
        for elapsed in samples:
            if elapsed > last:
                events.append(tick(elapsed - last))
            events.append(capture(elapsed))
            last = elapsed
        events += [tick(duration - last - 1), checkpoint('before'), tick(1), wait, capture('reply'),
                   tick(2200), capture('result'), switch, checkpoint('result_blocked'),
                   click('dialog-ok'), switch, tick(duration), wait, checkpoint('closed')]
        report, _ = self.ui(events, f'lottery-{item}')
        # 客户端独占创建截图。每次都先写入本次回放的临时目录，允许重复留存到同一目录。
        if output := os.environ.get('DNF_LOTTERY_FRAMES'):
            folder = Path(output).resolve()
            folder.mkdir(parents=True, exist_ok=True)
            for path in files.values():
                shutil.copyfile(path, folder / path.name)
        points = report['checkpoints']
        for key in ('blocked', 'result_blocked'):
            self.assertEqual(points[key]['game_ui']['inventory']['page'], 1)
        self.assertEqual(points['closed']['game_ui']['inventory']['page'], 4)
        for key in ('cancelled', 'closed'):
            self.assertIsNone(points[key]['flow']['modal'])
            self.assertFalse(any(n.startswith('lottery:') for n in points[key]['control_names']))
        for key in ('blocked', 'cancelled', 'before', 'reply', 'result', 'closed'):
            source = spaces(points[key])['0']['41']
            self.assertEqual(source['id'], item)
            self.assertEqual(source['additional'], 2 if key in ('blocked', 'cancelled', 'before') else 1)
        for key in ('blocked', 'before'):
            modal = points[key]['flow']['modal']
            self.assertEqual((modal['type'], modal['window'], modal['item']), ('lottery', window, item))
            self.assertFalse(modal['sent'])
        self.check_result(points, item, window)
        self.check_layout(points, window)
        # 两次启动分别由取消和到期停止，重绘或确认结果不得重播。
        tag, group = ('GAMBLE_OPEN_LOOP', 4) if window == 51 else ('DANJIN_GAMBLE_JAR', 8)
        commands = report['audio']['commands']
        tags = [c['Play']['tag'] for c in commands if 'Play' in c]
        self.assertEqual(tags.count(tag), 2)
        self.assertEqual(commands.count({'Stop': {'Object': [0xffff, group]}}), 2)
        self.assertEqual(tags.count('GAMBLE_RESULT_COMMON') + tags.count('GAMBLE_RESULT_GOOD'), 1)

        # ui 已检查各 PNG 的 854×480 画布。region 在取样时把界面坐标换算成截图坐标。
        def frame(name):
            """按截图自身的行距解码，返回完整 RGB 画布。"""
            return b''.join(png(files[name])[2])

        bars, animation = set(), set()
        center = (263, 180, 114, 101)
        for elapsed in samples:
            point = points[str(elapsed)]
            if elapsed:
                self.assertIn('lottery:progress', [n for n in point['control_names'] if n.startswith('lottery:')])
            pixels = frame(elapsed)
            bars.add(region(pixels, bar))
            if window == 106:
                # 只取动画中心，避开候选名、进度条、鼠标和城镇背景。
                animation.add(region(pixels, center))
        self.assertGreaterEqual(len(bars), 3, '开罐进度条未随时间推进')
        if window == 106:
            self.check_jar(points)
            self.assertGreaterEqual(len(animation), 3, '开罐动画中心画面没有连续变化')
            self.assertTrue(region(frame('reply'), center) != region(frame('result'), center),
                            '开罐结果没有从白闪过渡到实得物品')

    def check_layout(self, points, window):
        """核对原内容区坐标、标题和正文分栏。宽屏左右留边只参与像素检查。"""
        if window == 51:
            title, text, button = [206, 164], [212, 201], [292, 275]
            name, icon = [212, 240], [225, 231]
            self.assertNotIn('lottery:name', points['500']['control_names'])
            self.assertEqual(control(points['500'], 'lottery:shade')['alpha'], 0x33)
        else:
            title, text, button = [200, 106], [206, 143], [293, 333]
            name, icon = [206, 290], [307, 213]
            self.assertEqual(control(points['500'], 'lottery:background')['position'], [217, 163])
            self.assertEqual(control(points['500'], 'lottery:name')['position'], name)
            self.assertIn('木罐的袖珍罐', control(points['500'], 'message-title')['text'])
        for key, action in [('500', 'dialog-cancel'), ('result', 'dialog-ok')]:
            point = points[key]
            self.assertEqual(control(point, 'message-title')['position'], title)
            self.assertTrue(control(point, 'message-title')['text'])
            self.assertEqual(control(point, 'lottery:title')['position'], text)
            self.assertEqual(control(point, action)['position'], button)
        self.assertEqual(control(points['result'], 'lottery:name')['position'], name)
        self.assertEqual(control(points['result'], 'lottery:icon')['position'], icon)
        self.assertEqual(control(points['result'], 'message-title')['text'],
                         control(points['500'], 'message-title')['text'])

    def check_jar(self, points):
        """核对首次预览、罐身破碎分段及白闪，避免只剩进度条和随机偏移也能通过。"""
        self.assertFalse(control(points['99'], 'lottery:icon')['visible'])
        self.assertTrue(control(points['100'], 'lottery:icon')['visible'])
        names = {control(points[key], 'lottery:name')['text'] for key in ('100', '500', '2120', '2600')}
        self.assertGreater(len(names), 1)
        self.assertTrue(all(names))
        for key, stage in [('500', 0), ('2120', 1), ('3160', 2), ('4200', 3)]:
            self.assertEqual(control(points[key], 'lottery:shell')['image']['frame'], stage)
        self.assertFalse(control(points['2010'], 'lottery:burst')['visible'])
        self.assertTrue(control(points['2120'], 'lottery:burst')['visible'])
        self.assertFalse(control(points['2600'], 'lottery:burst')['visible'])
        self.assertTrue(control(points['3160'], 'lottery:scatter')['visible'])
        for key, alpha in [('4100', 0), ('4200', 25), ('4800', 178)]:
            self.assertEqual(control(points[key], 'lottery:flash')['alpha'], alpha)
        self.assertEqual(control(points['result'], 'lottery:flash')['alpha'], 0)

    def check_result(self, points, item, window):
        """实得物品应同时出现在结果窗、客户端库存和临时库，确认按钮不能再发一次。"""
        result = points['result']
        modal = result['flow']['modal']
        self.assertEqual((modal['type'], modal['window']), ('lottery_result', window))
        self.assertEqual((modal['source'], modal['count']), (item, 1))
        self.assertEqual(points['result_blocked']['flow']['modal'], modal)
        self.assertTrue(control(result, 'lottery:icon')['visible'])
        name = control(result, 'lottery:name')['text']
        self.assertTrue(name)
        # 7191 的奖池还含帽子装扮，不能假设所有奖励都进入主背包装备页。
        with closing(mysql_database.Session(self.root / 'characters.json')) as db:
            rows = db.execute('SELECT space,slot,item_id,attribute FROM character_items WHERE item_id<>?',
                              (item,)).fetchall()
            self.assertEqual(db.execute('SELECT additional FROM character_items WHERE item_id=?',
                                        (item,)).fetchall(), [(1,)])
        self.assertEqual(len(rows), 1)
        space, slot, reward, attr = rows[0]
        self.assertEqual((modal['item'], modal['attribute']), (reward, attr))
        for key in ('result', 'closed'):
            instance = spaces(points[key])[str(space)][str(slot)]
            self.assertEqual((instance['id'], instance['attribute']), (reward, attr))
        if space == 0 and 9 <= slot < 41 and attr & 31:
            self.assertTrue(name.startswith(f'+{attr & 31} '), name)
