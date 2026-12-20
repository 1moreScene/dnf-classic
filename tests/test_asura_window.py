"""在临时频道进入真实洛兰房间，采集开启杀意波动前后的隐藏窗口实际提交。"""
from contextlib import closing
import json
import os
import sqlite3
from statistics import median, mean, quantiles
import subprocess
import unittest

import test_characters as characters
from test_dungeon_session import gate_events
from test_options import click, key, point, tap


@unittest.skipUnless(os.name == 'nt', '隐藏窗口使用 Windows 软件画布')
class AsuraWindow(unittest.TestCase):
    """只使用测试自己的频道、角色和配置。"""

    setUp = characters.CharacterTests.setUp
    start = characters.CharacterTests.start
    stop = characters.CharacterTests.stop
    tearDown = characters.CharacterTests.tearDown
    peer = characters.CharacterTests.peer

    def sample(self, enabled):
        """同一技能栏通过 Q 键选择施放或保持站立，回放结束后再由窗口真实时钟接管。"""
        events = gate_events()
        events[3:3] = [tap("KeyO"), *point(349, 126), click("option:save")]
        events.extend([click("worldmap-start"), dict(type="wait_server"), dict(type="pointer_leave"),
                       dict(type="tick", milliseconds=1000), dict(type="wait_server"),
                       dict(type="tick", milliseconds=2400), dict(type="tick", milliseconds=32),
                       dict(type="checkpoint", name="before"), key("KeyQ", enabled),
                       dict(type="tick", milliseconds=16), key("KeyQ", False)])
        events.extend(dict(type='tick', milliseconds=16) for _ in range(70))
        events.append(dict(type="checkpoint", name="after"))
        events_path = self.root / f'events-{enabled}.json'
        events_path.write_text(json.dumps(events), encoding='utf8')
        output = self.root / f'profile-{enabled}.json'
        frames = int(os.environ.get('DNF_AURA_FRAMES', '600'))
        path = self.root / f'frame-{enabled}.png'
        env = dict(os.environ, DNF_PASSWORD=characters.FIXTURE_PASSWORD, DNF_CONFIG_DIR=str(self.root),
                   DNF_FRAME_PROFILE=str(output), DNF_FRAME_PROFILE_FRAMES=str(frames),
                   DNF_FRAME_PROFILE_PNG=str(path), DNF_RENDERER='software')
        result = subprocess.run([str(characters.CLIENT), '--window-smoke', '--characters', '--account',
                                 'test', '--events', str(events_path), '--server',
                                 f'{self.address[0]}:{self.address[1]}'], cwd=characters.ROOT,
                                env=env, capture_output=True, timeout=90)
        self.assertEqual(result.returncode, 0, result.stderr.decode('utf8', 'replace'))
        report = json.loads(output.read_bytes())
        self.assertEqual(report['presented_frames'], frames)
        rows = report['frames'][frames//5:]
        values = {k: round(median(r[k] for r in rows)/1000, 1) for k in
                  ['update_ns', 'render_ns', 'present_ns', 'frame_work_ns']}
        print('aura', enabled, 'median us', values, 'dirty', median(r['draw_cache'][1] for r in rows),
              'controls', median(r['controls'] for r in rows), flush=True)
        print('mean us', {k: round(mean(r[k] for r in rows)/1000, 1) for k in values},
              'p95/p99 us', [round(v/1000, 1) for v in quantiles([r['frame_work_ns'] for r in rows], n=100)[94::4]],
              'ms', rows[-1]['scene_elapsed_ms']-rows[0]['scene_elapsed_ms'], flush=True)
        self.assertTrue(path.is_file())
        if folder := os.environ.get('DNF_ASURA_FRAMES'):
            from pathlib import Path
            Path(folder).mkdir(parents=True, exist_ok=True)
            (Path(folder) / path.name).write_bytes(path.read_bytes())
            (Path(folder) / output.name).write_bytes(output.read_bytes())
        return rows

    def test_aura_window(self):
        """固定洛兰入口、装备、脚本时间和帧数，观测时不设硬件相关帧率阈值。"""
        peer = self.peer()
        peer.roster()
        self.assertEqual(peer.create('波动测试')[0], b'\1')
        peer.close()
        with closing(sqlite3.connect(self.root / 'characters.sqlite')) as db, db:
            db.execute('UPDATE characters SET level=60,grow_type=4')
            db.execute('INSERT OR REPLACE INTO character_skills SELECT character_id,52,10 FROM characters')
            db.execute('INSERT OR REPLACE INTO character_skill_slots SELECT character_id,52,216 FROM characters')
        idle = self.sample(False)
        active = self.sample(True)
        self.assertGreater(median(r['controls'] for r in active), median(r['controls'] for r in idle))


if __name__ == '__main__':
    unittest.main()
