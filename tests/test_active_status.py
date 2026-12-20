"""离屏鼠标回放走正式 BasicComboBox 和 BasicButton，不操作系统窗口。"""
import unittest
import tempfile
from test_hit_hud import Replay, capture, play, tap, png, pixels

KINDS = ('slow', 'freeze', 'poison', 'stun', 'curse', 'blind', 'lightning', 'stone', 'sleep',
         'burn', 'weapon break', 'bleeding', 'haste', 'bless', 'element', 'confuse', 'hold', 'armor break')


def click(r, x, y):
    """按下、跨帧保持、松开，覆盖场景重建期间的捕获续接。"""
    r.events.extend([dict(type='pointer', x=x, y=y), dict(type='mouse', down=True)])
    r.tick(16)
    r.events.extend([dict(type='mouse', down=False), dict(type='pointer_leave')])
    r.tick(16)


def select(r, index, x=80):
    """点击组合框箭头再选择原列表行。"""
    click(r, x, 17)
    click(r, x-24, 36+16*index)


def apply(r, index):
    """先选状态再按确定。"""
    select(r, index)
    click(r, 190, 17)


class ActiveStatus(unittest.TestCase):
    """逐槽核对状态、定时、属性、击中追伤与独立绘制。"""

    def test_bleeding_lifetime(self):
        """真实循环 ANI 归出血槽。叠加、跳血、部分到期、全部到期和主动移除都核对。"""
        r = Replay()
        r.tick(32)
        apply(r, 11)
        r.checkpoint('start')
        r.tick(1600)
        r.checkpoint('ticks')
        # 第二条用一级，避免两次完整的五级出血杀死测试目标。
        select(r, 0, 146)
        click(r, 190, 17)
        r.tick(600)
        r.checkpoint('stack')
        r.tick(8000)
        r.checkpoint('partial')
        r.tick(2000)
        r.checkpoint('expired')
        r.tick(1200)
        r.checkpoint('later')
        apply(r, 11)
        r.tick(600)
        r.checkpoint('again')
        click(r, 252, 17)
        r.checkpoint('removed')
        results = {k: v['target'] for k, v in play(0, r, True, 1).items()}
        for name, count in dict(start=1, ticks=1, stack=2, partial=1, expired=0,
                                later=0, again=1, removed=0).items():
            actor = results[name]
            self.assertEqual(len(actor['statuses'].get('[bleeding]', [])), count, name)
            self.assertEqual(actor['status_layers'], ['common/activestatus/animation/bleeding.ani']
                             if count else [], name)
        self.assertLess(results['ticks']['hp']['value'], results['start']['hp']['value'])
        self.assertEqual(results['expired']['hp'], results['later']['hp'])

    def test_bleeding_frames(self):
        """用出血 ANI 的第二帧和空帧对照同一块背景，移除后跨过下一轮仍须没有血花。"""
        with tempfile.TemporaryDirectory() as folder:
            r = Replay()
            r.tick(32)
            apply(r, 11)
            r.tick(120)
            active = capture(r, folder, 'active')
            # 原 ANI 六帧各 80 毫秒，最后一帧留空 400 毫秒。
            r.tick(480)
            gap = capture(r, folder, 'gap')
            click(r, 252, 17)
            r.tick(368)
            removed = capture(r, folder, 'removed')
            r.tick(880)
            later = capture(r, folder, 'later')
            states = play(0, r, True, 1)
            self.assertIn('[bleeding]', states['gap']['target']['statuses'])
            self.assertFalse(states['removed']['target']['status_layers'])

            def above(path):
                """取受击者头顶两侧，避开动作、血条与伤害数字。"""
                return pixels(png(path)[2], 389, 212, 121, 27)

            self.assertNotEqual(above(active), above(gap))
            self.assertEqual(above(gap), above(removed))
            self.assertEqual(above(gap), above(later))

    def test_list(self):
        """不经状态注入逐行验证全部十八个编号、移除和技能 HUD 共存。"""
        r = Replay()
        r.tick(32)
        r.checkpoint('before')
        for i, name in enumerate(KINDS):
            apply(r, i)
            r.tick(96)
            r.checkpoint(name)
            click(r, 252, 17)
            r.checkpoint('clear'+name)
        states = play(0, r, True, 1)
        before = states['before']['target']
        for i, name in enumerate(KINDS):
            with self.subTest(name=name):
                target = states[name]['target']
                self.assertEqual(list(target['statuses']), ['['+name+']'])
                instance = target['statuses']['['+name+']'][0]
                self.assertEqual(instance['level'], 5)
                self.assertEqual(instance['source']['identity'], [0, 1])
                self.assertGreater(instance['duration'], 0)
                self.assertEqual(target['frozen'], i in (1, 7))
                self.assertEqual(target['fire'], before['fire'] - (20 if i == 1 else 0))
                cleared = states['clear'+name]['target']
                self.assertEqual(cleared['statuses'], {})
                self.assertEqual(cleared['stats'], before['stats'])
                self.assertEqual(cleared['fire'], before['fire'])
                self.assertFalse(cleared['frozen'])
        self.assertLess(states['curse']['target']['stats'][0], before['stats'][0])
        self.assertGreater(states['bless']['target']['stats'][0], before['stats'][0])
        self.assertLess(states['poison']['target']['hp']['value'], before['hp']['value'])
        self.assertEqual(len(states['before']['skill_slots']), 12)

    def test_original_parameters(self):
        """真实组合框的三档、十八行逐一对照原参数生成和等级差函数。"""
        from reference_active_status_exe import OriginalActiveStatus
        original = OriginalActiveStatus()
        for row, level in enumerate((1, 5, 150)):
            r = Replay()
            for index, name in enumerate(KINDS):
                tap(r, 'F2')
                select(r, row, 146)
                apply(r, index)
                r.checkpoint(name)
            states = play(0, r, True, 1)
            for i, name in enumerate(KINDS):
                with self.subTest(status=name, level=level):
                    duration, params = original.generate(i, level)
                    if name == 'element':
                        self.assertEqual(duration, 0)
                        # 只有测试入口显式提供该观察时间，仍经过角色请求换算。
                        duration = original.request_duration(i, level, 3000)
                    entry = states[name]['target']['statuses']['['+name+']'][0]
                    self.assertEqual((entry['level'], entry['duration'], entry['parameters']),
                                     (level, duration, params))

    def test_time(self):
        """主体暂停期间仍显示冰层，先行结束和自然结束均能释放。"""
        with tempfile.TemporaryDirectory() as directory:
            r = Replay()
            r.tick(16)
            idle = capture(r, directory, 'idle')
            apply(r, 1)
            r.tick(800)
            frozen = capture(r, directory, 'frozen')
            r.tick(1900)
            r.checkpoint('expired')
            apply(r, 2)
            click(r, 190, 17)
            r.tick(600)
            r.checkpoint('stack')
            apply(r, 13)
            select(r, 18)
            click(r, 252, 17)
            r.checkpoint('clear')
            select(r, 2, 146)
            apply(r, 16)
            r.checkpoint('max')
            tap(r, 'F2')
            r.checkpoint('reset')
            s = play(0, r, True, 1)
            self.assertNotEqual(pixels(png(idle)[2], 395, 216, 110, 145),
                                pixels(png(frozen)[2], 395, 216, 110, 145))
            self.assertTrue(s['frozen']['target']['frozen'])
            self.assertFalse(s['expired']['target']['statuses'])
            self.assertEqual(len(s['stack']['target']['statuses']['[poison]']), 2)
            self.assertLess(s['stack']['target']['hp']['value'], s['expired']['target']['hp']['value'])
            self.assertFalse(s['clear']['target']['statuses'])
            self.assertEqual(s['max']['target']['statuses']['[hold]'][0]['level'], 150)
            self.assertFalse(s['reset']['target']['statuses'])

    def test_attached_particles(self):
        """PTL 内的初始坐标由宿主坐标覆盖，祝福的四组粒子应出现在角色附近。"""
        with tempfile.TemporaryDirectory() as directory:
            r = Replay()
            paths = []
            for kind in (None, 13):
                tap(r, 'F2')
                if kind is None:
                    r.tick(96)
                else:
                    apply(r, kind)
                r.tick(530)
                paths.append(capture(r, directory, str(kind)))
            play(0, r, True, 1)
            idle, blessed = [pixels(png(p)[2], 386, 156, 154, 234) for p in paths]
            self.assertNotEqual(idle, blessed)

    def test_secondary(self):
        """由到期石化、三秒灼伤触发原 OBJ，对方受到灼伤范围伤害。"""
        r=Replay()
        for index in [7,9]:
            tap(r,'F2')
            select(r,0,146)
            apply(r,index)
            r.checkpoint(str(index)+'in')
            r.tick(1300 if index==7 else 3200)
            r.checkpoint(str(index)+'out')
        snapshots=play(0,r,True,1)
        self.assertEqual(snapshots['7out']['target']['status_object'],48011)
        self.assertLess(snapshots['7out']['target']['hp']['value'],snapshots['7in']['target']['hp']['value'])
        self.assertEqual(snapshots['9out']['target']['status_object'],48039)
        self.assertLess(snapshots['9out']['hp'],snapshots['9in']['hp'])

    def test_hit(self):
        """同一攻击输入核对感电追伤、睡眠唤醒。"""
        def hit(index, key="KeyX"):
            """新建相同随机时钟的测试场景。"""
            r = Replay()
            if index is not None:
                apply(r, index)
            r.tick(300)
            tap(r, key)
            r.tick(240)
            r.checkpoint('hit')
            return play(0, r, True, 1)['hit']['target']
        plain, lightning, lying = [hit(i) for i in (None, 6, 8)]
        # 睡眠进入真实倒地帧，站立平砍从上方掠过，上挑能打中倒地目标。
        self.assertFalse(lying['hits'])
        self.assertIn('[sleep]', lying['statuses'])
        sleeping = hit(8, 'KeyZ')
        self.assertTrue(sleeping['hits'])
        self.assertTrue(plain['hits'])
        self.assertEqual(lightning['status_object'],46002)
        self.assertLess(lightning['hp']['value'], plain['hp']['value'])
        self.assertNotIn('[sleep]', sleeping['statuses'])


if __name__ == '__main__':
    unittest.main()
