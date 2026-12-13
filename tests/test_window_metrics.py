"""在隐藏的真实游戏窗口上核对顶层绘制、提交时间和频道连接生命周期。"""
import json
import os
import subprocess
import unittest

import test_characters as characters
from test_ui_runtime import png


@unittest.skipUnless(os.name == 'nt', '当前隐藏窗口验证使用 Windows')
class WindowMetrics(unittest.TestCase):
    """沿用临时频道、独立账号和证书，只启动测试自己的客户端和服务端。"""
    setUp = characters.CharacterTests.setUp
    start = characters.CharacterTests.start
    stop = characters.CharacterTests.stop
    tearDown = characters.CharacterTests.tearDown
    peer = characters.CharacterTests.peer

    def capture(self, name, *args, frames=1, events=None):
        """保存同一次提交的帧计时和最后画布，禁止用离屏 tick 充当实际呈现。"""
        profile = self.root / (name + '.json')
        image = self.root / (name + '.png')
        command = [str(characters.CLIENT), '--window-smoke', *args]
        if events is not None:
            path = self.root / (name + '.events.json')
            path.write_text(json.dumps(events), encoding='utf-8')
            command += ['--characters', '--account', 'test', '--events', str(path),
                        '--server', f'{self.address[0]}:{self.address[1]}']
        env = dict(os.environ, DNF_PASSWORD=characters.FIXTURE_PASSWORD,
                   DNF_FRAME_PROFILE=str(profile), DNF_FRAME_PROFILE_FRAMES=str(frames),
                   DNF_FRAME_PROFILE_PNG=str(image))
        result = subprocess.run(command, cwd=characters.ROOT, env=env, capture_output=True, timeout=45)
        self.assertEqual(result.returncode, 0, result.stderr.decode('utf-8', errors='replace'))
        report = json.loads(profile.read_bytes())
        self.assertTrue(report['completed'])
        self.assertEqual(report['presented_frames'], frames)
        self.assertEqual(report['frames'][-1]['elapsed_wall_ns'], report['elapsed_wall_ns'])
        return report['frames'], image

    def test_town_frames_and_ping(self):
        """从每次实际提交的纳秒时间独立复算下一帧读数，并在光标覆盖区检查两行白字。"""
        peer = self.peer()
        peer.roster()
        self.assertEqual(peer.create('帧率测试')[0], b'\x01')
        peer.close()
        wait = dict(type='wait_server')
        frames, image = self.capture('town', frames=800, events=[
            wait, dict(type='key', key='Enter'), wait, dict(type='pointer', x=590, y=10)])
        times = [frame['elapsed_wall_ns'] for frame in frames]
        checks = []
        last = 0
        for i, now in enumerate(times):
            if now - times[last] >= 100_000_000:
                checks.append(i)
                last = i
        self.assertTrue(checks)
        updates = checks[::10]
        expected = '--'
        previous = 0
        for i, frame in enumerate(frames):
            fps, ping = frame['overlay'].splitlines()
            self.assertEqual(fps, f'fps : {expected}')
            self.assertRegex(ping, r'^ping : \d+ ms$')
            if i in updates:
                elapsed = times[i] - times[previous]
                expected = str(((i - previous) * 1_000_000_000 + elapsed // 2) // elapsed)
                previous = i
        self.assertNotIn('--', frames[-1]['overlay'])
        width, height, rows = png(image)
        self.assertEqual((width, height), (640, 480))
        for y in (10, 24):
            white = [x for row in rows[y:y+14] for x in range(width - 90, width)
                     if row[3*x:3*x+3] == b'\xff' * 3]
            self.assertGreater(len(white), 50)
            self.assertIn(max(white), range(width - 13, width - 9))

    def test_logout_offline_and_preview(self):
        """注销丢弃本次频道样本，离线动作窗口仍显示两项，控件预览不叠加。"""
        logout, _ = self.capture('logout', events=[dict(type='wait_server'),
                                                   dict(type='key', key='Escape')])
        offline, _ = self.capture('offline', '--action-test')
        for frame in (logout[0], offline[0]):
            self.assertEqual(frame['overlay'], 'fps : --\nping : -- ms')
        preview, _ = self.capture('preview')
        self.assertNotIn('overlay', preview[0])
