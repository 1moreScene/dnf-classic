"""决斗房间目录、等待室和对战地图的桌面宽屏回环。独立频道、临时配置与角色库，不操作桌面。"""
import os
from pathlib import Path
import unittest
from unittest.mock import patch

import test_pvp as pvp
from test_options import ENTER, click, point
from test_ui_runtime import png


def wait(name):
    """等待客户端收到房间快照，避免按固定延时假定联网已完成。"""
    return dict(type='wait_status', control=name)


def bounds(frame, name):
    """从最终登记的非空命中框读取控件大小，排除零尺寸的不可拖动标题。"""
    index = frame['control_names'].index(name)
    return next(h['rect'] for h in frame['ui']['hits'] if h['control'] == index and h['rect'][2])


def channel():
    """通过常驻导航进入实际初级修练场频道。"""
    target = 'game-window:pvp:channel:51'
    return [click('hud:navigation:2'), click('contents:pvp'), wait(target), click(target)]


class WidePanel(unittest.TestCase):
    """继承既有临时频道夹具，按显示坐标验证顶层面板和下方 HUD 的边界。"""

    setUp = pvp.Pvp.setUp
    tearDown = pvp.Pvp.tearDown
    start = pvp.Pvp.start
    stop = pvp.Pvp.stop
    peer = pvp.Pvp.peer
    players = pvp.Pvp.players
    select = pvp.Pvp.select
    ui = pvp.Pvp.ui

    def set_scale(self, scale):
        """仅向本用例的 DNF.cfg 写入桌面快捷栏比例。"""
        (self.root / 'DNF.cfg').write_text(f'[LOCAL WINDOW]\nHUD PERCENT={scale}\n', encoding='utf-16')
        self.folder = Path(os.environ.get('DNF_PVP_SCREENSHOTS', self.root)) / f'wide-{scale}'
        self.folder.mkdir(parents=True, exist_ok=True)
        self.enterContext(patch.dict(os.environ, DNF_PVP_SCREENSHOTS=str(self.folder)))

    def verify(self, frame, name, left, bottom):
        """854 列画面逻辑区为 [-107,747)，面板的可视和可点击区域均止于 HUD 底图上沿。"""
        self.assertEqual(bounds(frame, name), [left, 0, 747 - left, bottom])
        for h in frame['ui']['hits']:
            control = frame['control_names'][h['control']]
            if control.startswith('pvp:'):
                x, y, w, height = h['rect']
                self.assertGreaterEqual(x, left, control)
                self.assertLessEqual(x + w, 747, control)
                self.assertLessEqual(y + height, bottom, control)

    def test_host_large_hud(self):
        """以 125% 建房，跨帧按压右侧按钮，选地图和选队后返回目录。"""
        self.set_scale(125)
        host = self.peer()
        host.roster()
        host.create('房主甲')
        host.close()
        report, _ = self.ui(ENTER + channel() + [
            wait('pvp:create'), pvp.shot('list'),
            *point(662, 333), pvp.shot('form'), click('pvp:confirm'), wait('pvp:map'),
            pvp.shot('room'), *pvp.hold_button(609, 106, 'map'),
            *point(653, 166), *point(687, 321), pvp.shot('picked'),
            *point(680, 128), pvp.shot('teams'), *point(661, 156), pvp.shot('selected'),
            *point(502, 350), wait('pvp:create'), pvp.shot('back'),
        ])
        cp = report['checkpoints']
        self.verify(cp['list'], 'pvp-header', 473, 370)
        self.verify(cp['room'], 'pvp-room', 476, 370)
        form = cp['form']
        title = form['ui']['states'][form['control_names'].index('pvp:title')]['position']
        self.assertEqual(title, [747 - 204 - 12 + 40, 370 - 78 - 11 + 11])
        self.assertIn('pvp:map-confirm', cp['map-up']['control_names'])
        self.assertNotIn('pvp:map-confirm', cp['picked']['control_names'])
        self.assertIn('pvp:side:2', cp['teams']['control_names'])
        self.assertNotIn('pvp:side:2', cp['selected']['control_names'])
        self.assertIn('pvp:create', cp['back']['control_names'])
        w, h, pixels = png(self.folder / 'room.png')
        self.assertEqual((w, h), (854, 480))
        for x in (0, 747):
            self.assertTrue(any(row[3*x:3*(x+107)] != b'\x10' * 321 for row in pixels))
        # 125% 时操作框到第 369 行。原 MP 球凹口中心与按钮间木纹逐行相同，含两行黑边。
        for row in pixels[355:370]:
            self.assertEqual(row[815*3:816*3], row[629*3:630*3])
        # 目录末段沿用原中段的半透明材质，不能露出无任何遮罩的城镇地板。
        _, _, listing = png(self.folder / 'list.png')
        self.assertLessEqual(max(max(row[800*3:850*3:3]) for row in listing[355:370]), 255 - 179)

    def test_guest(self):
        """以 100% 从原可视边缘以外点房间行，打开人员确认，入房准备再退房。"""
        self.set_scale(100)
        host, = self.players(1)
        self.assertEqual(pvp.request(host, 53, bytes([1, 0, 0, 0, 0])), bytes([1]))
        guest = self.peer()
        guest.roster()
        guest.create('访客乙')
        guest.close()
        sync = dict(type='wait_server')
        report, _ = self.ui([sync, dict(type='key', key='ArrowRight'), dict(type='key', key='Enter'), sync,
                             *channel(), wait('pvp:join:1'), pvp.shot('browse'), *point(696, 57),
                             pvp.shot('confirmation'), click('pvp:accept'), wait('pvp:ready'), pvp.shot('guest'),
                             *point(650, 371), dict(type='wait_status', control='pvp:ready', button_frame=29),
                             *point(502, 372), wait('pvp:join:1')])
        cp = report['checkpoints']
        self.verify(cp['browse'], 'pvp-header', 473, 392)
        self.verify(cp['guest'], 'pvp-room', 476, 392)
        self.assertIn('pvp:accept', cp['confirmation']['control_names'])

    def test_maps(self):
        """逐图检查开战后原 640 列以外的场景，避开顶部计时和底部快捷栏。"""
        self.set_scale(100)
        for map_id in pvp.Pvp.play_maps(self):
            with self.subTest(map_id=map_id):
                w, h, rows = png(self.folder / f'{map_id}.png')
                self.assertEqual((w, h), (854, 480))
                inset = (w - 640) // 2
                for x in (*range(inset), *range(w - inset, w)):
                    column = {row[3*x:3*x+3] for row in rows[120:350]}
                    self.assertGreater(len(column), 1, f'{map_id} 侧边无场景 x={x}')


if __name__ == '__main__':
    unittest.main()
