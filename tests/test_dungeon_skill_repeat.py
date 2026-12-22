"""用临时频道、正式键盘设置和洛兰首房检查持续按 Z 时的客户端重绘。"""
import json
import os
import subprocess
import unittest

import test_characters as characters
import test_dungeon_session as session
import test_key_repeat as repeat


class DungeonSkillRepeat(unittest.TestCase):
    """不向游戏写入角色状态，所有输入只交给测试进程。"""
    setUp = characters.CharacterTests.setUp
    tearDown = characters.CharacterTests.tearDown
    start = characters.CharacterTests.start
    stop = characters.CharacterTests.stop
    peer = characters.CharacterTests.peer
    create = session.DungeonSession.create

    def replay(self, events, mode, *, profile=None, steps=None):
        """用独立配置启用 Z 连发，按住一次后由客户端在每帧采样。"""
        self.create()
        actions = session.gate_events()
        actions[3:3] = repeat.OPEN + [repeat.ENABLE, *repeat.choose(80)] + repeat.SAVE
        actions += [repeat.click('worldmap-start'), repeat.WAIT, repeat.tick(1000), repeat.WAIT,
                    repeat.tick(2400), dict(type='pointer_leave'), repeat.tick(16), repeat.WAIT,
                    repeat.key('KeyZ', True), *events]
        path = self.root / 'repeat.json'
        path.write_text(json.dumps(actions), encoding='utf8')
        command = [characters.CLIENT, '--characters', '--account', 'test', '--server',
                   '%s:%d' % self.address, '--events', path, mode]
        env = dict(os.environ, DNF_CONFIG_DIR=str(self.root), DNF_PASSWORD=characters.FIXTURE_PASSWORD)
        env.update(profile or {})
        result = subprocess.run(command, cwd=characters.ROOT, env=env, capture_output=True,
                                timeout=90, input=steps)
        self.assertEqual(result.returncode, 0, result.stderr.decode('utf8', 'replace'))
        return result.stdout

    def test_render_frames(self):
        """每个连发半周期绘制一帧，经过冷却拒绝、再次发动和松键收招。"""
        samples = 1200
        steps = [dict(ms=25) for _ in range(samples)]
        steps += [dict(ms=25, keys={'KeyZ': False})] + [dict(ms=25)] * 120
        data = ''.join(json.dumps(step) + '\n' for step in steps) + 'null\n'
        output = self.replay([dict(type='stream_inputs', render_frames=True)],
                             '--inspect', steps=data.encode())
        rows = output.splitlines()
        self.assertGreaterEqual(len(rows), len(steps))
        strings = (characters.ROOT / 'dnf-client/native/ui-numbered-zh.str').read_text('gbk')
        cooldown = next(s.split('>', 1)[1] for s in strings.splitlines() if s.startswith(f'{0x355}>'))
        pressed = attacks = 0
        last_down = attacking = rejected = False
        for index, raw in enumerate(rows[:len(steps)]):
            frame = json.loads(raw)
            self.assertEqual(frame['z_skill'], 46)
            ui = frame['render']
            if index == 0:
                initial_hits = ui['hits']
                self.assertGreater(initial_hits, 0)
            self.assertEqual(ui['hits'], initial_hits)
            self.assertEqual(ui['hit_draws'], int(frame['battle']['impacts'] > 0))
            down = 44 in frame['keyboard']['scan_codes']
            if index >= samples:
                self.assertFalse(down)
            pressed += down and not last_down
            last_down = down
            active = frame['state'] == 'NormalAttack' and frame['z_cooling']
            attacks += active and not attacking
            attacking = active
            rejected |= ui['chat_last'] == cooldown
        self.assertEqual(pressed, samples // 2)
        self.assertTrue(rejected)
        self.assertGreater(attacks, 1)
        self.assertEqual(frame['state'], 'Standing')
        self.assertFalse(frame['z_cooling'])

    def test_window_redraw(self):
        """先触发冷却提示再开隐藏窗口。平台失焦可解除按键，这里仅核对后续提交。"""
        profile = self.root / 'frames.json'
        frames = 2400
        self.replay([repeat.tick(25)] * 48, '--window-smoke', profile={
            'DNF_FRAME_PROFILE': str(profile), 'DNF_FRAME_PROFILE_FRAMES': str(frames),
        })
        data = json.loads(profile.read_bytes())
        self.assertTrue(data['completed'])
        self.assertEqual(data['presented_frames'], frames)
        self.assertGreater(data['frames'][-1]['scene_elapsed_ms'], data['frames'][0]['scene_elapsed_ms'])


if __name__ == '__main__':
    unittest.main()
