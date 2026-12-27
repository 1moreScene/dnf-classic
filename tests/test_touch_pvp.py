"""临时频道的满员决斗场，离屏回放移动端倒计时、八席血条和战斗信息。"""
from contextlib import closing
from functools import cache
from itertools import combinations
import json
import os
from pathlib import Path
import struct
import subprocess
import time
import unittest

import test_characters as chars
import test_pvp as pvp
import test_pvp_team_render as render
from test_mobile_touch import WAIT, save, tick
from test_options import click
from test_pvp_wide import bounds, channel, wait
from test_touch_hud import RIGHT, tap
from test_ui_runtime import png


@cache
def sprite(manifest, name, index):
    """读取发行包真实纹理矩形，计时器底图还包含相对 640×480 画布的裁剪偏移。"""
    data = render.PvpTeamRender().image_entry(f'{manifest}-resources.json', f'sprite/interface/{name}.img')
    _, frame = render.resolve(render.parse_img(data), index)
    return tuple(frame[key] for key in ('trim_x', 'trim_y', 'width', 'height'))


def rect(control, image=None):
    """按最终绘制位置还原左上、右下半开边界。"""
    x, y = control['position']
    dx, dy, w, h = image or (0, 0, *control['size'])
    return x + dx, y + dy, x + dx + w, y + dy + h


def overlap(a, b):
    """共用边线不算遮挡。"""
    return max(a[0], b[0]) < min(a[2], b[2]) and max(a[1], b[1]) < min(a[3], b[3])


class TouchPvp(unittest.TestCase):
    """七个独立协议端和一个真实触控客户端，配置、角色库和端口均按用例隔离。"""
    setUp = pvp.Pvp.setUp
    tearDown = pvp.Pvp.tearDown
    start = pvp.Pvp.start
    stop = pvp.Pvp.stop
    peer = pvp.Pvp.peer
    players = pvp.Pvp.players
    select = pvp.Pvp.select

    def room(self, mode):
        """沿用满员夹具的第二个账号，最后一席留给离屏客户端从选角界面进入。"""
        host, *guests = self.players(7)
        with closing(self.peer(False)) as account:
            account.send(0)
            login = bytes(2) + chars.wire_string('sparring') + chars.wire_string(chars.FIXTURE_PASSWORD)
            self.assertEqual(pvp.request(account, 1, login)[0], 1)
            account.roster()
            self.assertEqual(account.create('决斗辛')[0], b'\1')
        self.assertEqual(pvp.request(host, 53, bytes([1, 0, 0, 0, 0])), b'\1')
        for guest in guests:
            self.assertEqual(pvp.request(guest, 101, bytes(1)), b'\1')
        self.assertEqual(pvp.request(host, 57, bytes([mode])), b'\1')
        for guest in guests:
            self.assertEqual(pvp.request(guest, 56, b'\1'), b'\1')
        return host, guests[0]

    def replay(self, mode):
        """等实际准备通知后由房主开局，生存战再经频道同步队友死亡。"""
        host, teammate = self.room(mode)
        stream = dict(type='stream_inputs')
        actions = [WAIT, dict(type='key', key='ArrowRight'), dict(type='key', key='ArrowRight'),
                   dict(type='key', key='Enter'), WAIT, *tap((RIGHT - 132, 40)), *channel(),
                   wait('pvp:join:1'), click('pvp:join:1'), click('pvp:accept'), wait('pvp:ready'),
                   save('waiting', self.root), click('pvp:ready'), stream, save('opening', self.root),
                   stream, save('playing', self.root)]
        if mode in (3, 4):
            actions += [stream, save('fall', self.root)]
        if mode == 3:
            # 640 列战场，第二排下方露出右侧页签。点开后用原 End 收回。
            actions += [*tap((627, 166)), tick(200), save('panel', self.root),
                        dict(type='physical_key_state', key='End', down=True), tick(40),
                        dict(type='physical_key_state', key='End', down=False), tick(200),
                        save('closed', self.root)]
        events, log = self.root / 'touch-pvp.json', self.root / 'client.log'
        events.write_text(json.dumps(actions), encoding='utf8')
        args = [chars.CLIENT, '--touch-pad', '--characters', '--account', 'sparring',
                '--server', '%s:%d' % self.address, '--events', events, '--inspect']
        env = dict(os.environ, DNF_PASSWORD=chars.FIXTURE_PASSWORD, DNF_CONFIG_DIR=str(self.root))
        with log.open('w', encoding='utf8') as errors, subprocess.Popen(
                args, cwd=chars.ROOT, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                stderr=errors, text=True, encoding='utf8', env=env) as client:
            def advance(next_phase=False):
                """退出当前流时先保存检查点，再从下一个流读取一帧。"""
                if next_phase:
                    client.stdin.write('null\n')
                client.stdin.write('{"ms":100}\n')
                client.stdin.flush()
                line = client.stdout.readline()
                if not line:
                    self.fail(log.read_text('utf8')[-1400:])
                return json.loads(line)

            try:
                self.assertIsNone(advance())
                # 入房会向房主重发已有席位的准备状态，须等到第八席自己的通知。
                for _ in range(64):
                    if pvp.until(host, 0, 44) == bytes([7, 1]):
                        break
                else:
                    self.fail('房主未收到第八席准备通知')
                self.assertEqual(pvp.request(host, 209), b'\1')
                for _ in range(150):
                    state = advance()
                    if state and state['pvp']['opening_ms'] >= 300:
                        break
                    time.sleep(.015)
                self.assertIsNotNone(state)
                for step in range(85):
                    if advance(step == 0)['pvp']['opening_ms'] >= 5200:
                        break
                if mode in (3, 4):
                    advance(True)
                    self.assertEqual(pvp.request(teammate, 58, struct.pack('<H', host.actor)), b'\1')
                    for _ in range(50):
                        if advance()['pvp']['kills'][0] == 1:
                            break
                        time.sleep(.01)
                output, _ = client.communicate('null\n', timeout=60)
                self.assertEqual(client.returncode, 0, log.read_text('utf8')[-1400:])
                return json.loads(output)['checkpoints']
            finally:
                if client.poll() is None:
                    client.kill()

    def verify(self, frame, mode, phase):
        """核对两排席位与顶栏、快捷入口、触控圆及本模式的信息区相互避让。"""
        ui = dict(zip(frame['control_names'], frame['ui']['states']))
        battle = frame['dungeon']['pvp']
        self.assertEqual(battle['mode'], mode)
        self.assertFalse(battle['finished'])
        self.assertEqual(battle['playing'], phase != 'opening' and mode != 2)
        self.assertEqual('pvp-start-count' in ui, phase == 'opening')
        if phase in ('fall', 'panel', 'closed'):
            self.assertEqual(battle['kills'][0], 1)
            self.assertIn('party-bar-1-dead', ui)
        left, _, right, bottom = rect(ui['hud:experience-track'])
        hud = {name: rect(ui['hud:' + name]) for name in
               ('level-toggle', 'status-panel', 'touch-settings', 'inventory', 'menu', 'background')}
        pad = frame['touch_pad']
        circles = pad['circles'][:4] + [ring['geometry'] for ring in pad['rings']]
        areas = {}
        for seat in range(8):
            key = f'party-bar-{seat}'
            x, y = ui[key + '-background']['position']
            if mode in (1, 2, 4):
                # 擂台待战按红蓝排，参战视角按我方（第八席为蓝）在上排。
                col, row = seat // 2, seat % 2 if mode == 2 else 1 - seat % 2
                areas[key] = rect(ui[key + '-team'], sprite('pvp-bar', 'pvp_ongamenet', 22))
                self.assertEqual(areas[key][:2], (x - 3, y - 3))
            else:
                col, row = seat % 4, seat // 4
                areas[key] = (x, y, x + 153, y + 29)
            self.assertEqual([x, y], [4 + col * 160, 79 + row * 35], key)
            self.assertEqual(ui[key + '-hp']['position'], [x + 29, y + 15], key)
            self.assertEqual(ui[key + '-mp']['position'], [x + 29, y + 23], key)
        if mode <= 2:
            x, y, _, _ = areas['clock'] = rect(ui['pvp-clock'], sprite('ui', 'pvptimecount', 12))
            for n in range(1, 8):
                self.assertEqual(ui[f'pvp-time-{n}']['position'], [x + 11 + n * 16, y + 2])
        elif phase != 'opening' and mode == 4:
            x, y, _, _ = areas['teams'] = rect(ui['pvp-teams'], sprite('pvp-match', 'pvp_deathmatch', 0))
            for side, dx, step in [(0, 125, 9), (1, 91, -9)]:
                counts = [k for k in ui if k.startswith(f'pvp-team-count-{side}-')]
                # survival_lives(4, 8) 两边各十次，1 号席死亡只扣蓝队一次。
                self.assertEqual(len(counts), 9 if phase == 'fall' and side == 1 else 10)
                for n in range(len(counts)):
                    self.assertEqual(ui[f'pvp-team-count-{side}-{n}']['position'], [x + dx + step * n, y + 18])
        elif phase != 'opening' and mode == 3:
            x, y, end, base = rect(ui['pvp-info'], sprite('pvp-match', 'pvp_deathmatch', 3))
            self.assertEqual(bounds(frame, 'pvp:survival-info'), [x, y, 26, 34])
            if phase == 'panel':
                areas['panel'] = x, y, end, base
                self.assertEqual(ui['pvp-limit']['position'], [x + 37, y + 173])
                for n in range(8):
                    self.assertEqual(ui[f'pvp-info-name-{n}']['position'], [x + 59, y + 13 + 19 * n])
            else:
                # 第 3 帧收起后前 25 列仅前 34 行非透明，最后一列是右侧边线。
                self.assertNotIn('pvp-limit', ui)
                self.assertEqual(right - x, 26)
                areas['tab'] = x, y, right - 1, y + 34
                areas['edge'] = right - 1, y, right, base
        for a, b in combinations(areas, 2):
            self.assertFalse(overlap(areas[a], areas[b]), (a, areas[a], b, areas[b]))
        for name, area in areas.items():
            x, y, end, base = area
            self.assertTrue(left <= x < end <= right and 0 <= y < base <= bottom, (name, area))
            for control, box in hud.items():
                self.assertFalse(overlap(area, box), (name, area, control, box))
            for cx, cy, diameter in circles:
                distance = max(x - cx, cx - end, 0) ** 2 + max(y - cy, cy - base, 0) ** 2
                self.assertGreaterEqual(distance, (diameter / 2) ** 2, (name, area, cx, cy))

    def check(self, mode):
        """房内仅展示名册，开战检查布局并直接取样每一席合成后的红蓝槽。"""
        frames = self.replay(mode)
        if target := os.environ.get('DNF_PVP_SCREENSHOTS'):
            folder = Path(target) / f'touch-{mode}'
            folder.mkdir(parents=True, exist_ok=True)
            for phase in frames:
                name = f'{phase}.png'
                (folder / name).write_bytes((self.root / name).read_bytes())
        waiting = frames.pop('waiting')['control_names']
        self.assertIn('pvp:ready', waiting)
        self.assertFalse(any(k.startswith('party-bar-') for k in waiting))
        for phase, frame in frames.items():
            with self.subTest(phase=phase):
                self.verify(frame, mode, phase)
        if mode == 3:
            lines = {phase: [state['text'] for key, state in zip(frame['control_names'], frame['ui']['states'])
                             if key.startswith('chat:line:')] for phase, frame in frames.items()}
            self.assertGreater(len(lines['panel']), len(lines['fall']))
            self.assertEqual(lines['closed'], lines['fall'])
            self.assertEqual(''.join(lines['panel']), ''.join(lines['fall']))
        frame = frames['playing']
        ui = dict(zip(frame['control_names'], frame['ui']['states']))
        width, _, rows = png(self.root / 'playing.png')
        for seat in range(8):
            # 擂台下一位的绿色报名图按原版覆盖槽位。
            if f'pvp-next-{seat}' in ui:
                continue
            for slot in ('hp', 'mp'):
                x, y = ui[f'party-bar-{seat}-{slot}']['position']
                offset = (x + 10 + (width - 640) // 2) * 3
                red, _, blue = rows[y][offset:offset + 3]
                self.assertGreater(red if slot == 'hp' else blue, blue if slot == 'hp' else red, (seat, slot))

    def test_individual(self):
        """个人战八席。"""
        self.check(0)

    def test_team(self):
        """组队战四对四。"""
        self.check(1)

    def test_relay(self):
        """擂台待战视角。"""
        self.check(2)

    def test_survival(self):
        """个人生存战轻触展开信息窗，检查公告换行，再用 End 收起。"""
        self.check(3)

    def test_team_survival(self):
        """团队生存战双方余命。"""
        self.check(4)


if __name__ == '__main__':
    unittest.main()
