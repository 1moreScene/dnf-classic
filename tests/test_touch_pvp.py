"""临时频道的双人和满员决斗场，离屏回放移动端倒计时、血条和战斗信息。"""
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
from test_mobile_touch import ATTACK, WAIT, advance, checked_screenshots, save, tick, touch
from test_options import click
from test_pvp_wide import bounds, channel, wait
from test_touch_hud import LEFT, RIGHT, tap
from test_ui_runtime import png
from viewport import INSET, UI_WIDTH


TEAM = 'interface2/pvp/pvp_tournament02/pvp_tournament02'
# 三个触控图章均为 40 × 40，横向位置沿用城镇的右缘偏移。
BUTTONS = {'touch-settings': 224, 'inventory': 178, 'menu': 132}
BUTTON_SIZE = 40
# 个人战和两种生存战的八席分两排，保留原席位行距和信息页签最小纵坐标。
FIRST_Y = 4
CLASSIC_ROW = 35
CLASSIC_BOTTOM = FIRST_Y + 2 * CLASSIC_ROW
INFO_TOP = max(111, CLASSIC_BOTTOM)
INFO_TAB = (26, 34)


@cache
def image(manifest, name):
    """同一份发行包图集供布局断言与合成像素取样共用。"""
    path = name if '/' in name else f'interface/{name}'
    data = render.PvpTeamRender().image_entry(f'{manifest}-resources.json', f'sprite/{path}.img')
    return data, render.parse_img(data)


def sprite(manifest, name, index):
    """读取发行包真实纹理矩形，计时器底图还包含相对 IMG 原帧的裁剪偏移。"""
    _, frame = render.resolve(image(manifest, name)[1], index)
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
    """独立协议端和一个真实触控客户端，配置、角色库和端口均按用例隔离。"""
    setUp = pvp.Pvp.setUp
    tearDown = pvp.Pvp.tearDown
    start = pvp.Pvp.start
    stop = pvp.Pvp.stop
    peer = pvp.Pvp.peer
    players = pvp.Pvp.players
    select = pvp.Pvp.select

    def room(self, mode, duel):
        """双人房用同账号第二个角色，满员房用陪练账号第三个角色，均由离屏客户端入场。"""
        host, *guests = self.players(1 if duel else 7)
        with closing(self.peer(login=duel)) as account:
            if not duel:
                account.send(0)
                login = bytes(2) + chars.wire_string('sparring') + chars.wire_string(chars.FIXTURE_PASSWORD)
                self.assertEqual(pvp.request(account, 1, login)[0], 1)
            account.roster()
            self.assertEqual(account.create('决斗乙' if duel else '决斗辛')[0], b'\1')
        self.assertEqual(pvp.request(host, 53, bytes([1, 0, 0, 0, 0])), b'\1')
        for guest in guests:
            self.assertEqual(pvp.request(guest, 101, bytes(1)), b'\1')
        self.assertEqual(pvp.request(host, 57, bytes([mode])), b'\1')
        for guest in guests:
            self.assertEqual(pvp.request(guest, 56, b'\1'), b'\1')
        return host, guests[0] if guests else None

    def relay_inputs(self, control):
        """各入口使用独立房间，保留取消后五秒不能再次报名的频道限制。"""
        candidate, request = wait('pvp-candidate-7'), wait('pvp-request')
        if control == 'space':
            # 键盘使用平台按下、松开路径，避免逻辑键事件绕过角色的默认技能绑定。
            down = dict(type='physical_key_state', key='Space', down=True)
            up = dict(type='physical_key_state', key='Space', down=False)
            return [down, candidate, *advance(480), up, save('reserved', self.root),
                    down, up, request, save('cancelled', self.root)]

        # 申请出战原图在通知前后使用相同画布，直接触摸图内中心，不调用控件点击命令。
        point = ATTACK if control == 'attack' else (320, 339 + sprite('pvp-90cn', TEAM, 8)[3] // 2)
        return [touch(1, 'start', point), *advance(480), touch(1, 'cancel', point),
                *advance(96), save('interrupted', self.root),
                *tap(point), candidate, save('reserved', self.root),
                # 跨帧按住不能连续切换，直到抬起才取消报名。
                touch(1, 'start', point), *advance(640), save('held', self.root),
                touch(1, 'end', point), request, save('cancelled', self.root)]

    def replay(self, mode, duel, relay):
        """等实际准备通知后由房主开局，生存战再经频道同步队友死亡。"""
        host, teammate = self.room(mode, duel)
        stream = dict(type='stream_inputs')
        select = [dict(type='key', key='ArrowRight')] * (1 if duel else 2)
        actions = [WAIT, *select,
                   dict(type='key', key='Enter'), WAIT, *tap((RIGHT - 132, 40)), *channel(),
                   wait('pvp:join:1'), click('pvp:join:1'), click('pvp:accept'), wait('pvp:ready'),
                   save('waiting', self.root), click('pvp:ready'), stream, save('opening', self.root),
                   stream, save('playing', self.root)]
        if duel:
            # 先点原菜单中心，再从 VS 下沿按按钮的完整画布取新中心。走原始触点派发。
            center = sprite('pvp-90cn', TEAM, 1)[3] + BUTTON_SIZE // 2
            escape = dict(type='key', key='Escape')
            actions += [*tap((RIGHT - BUTTONS['menu'], 40)), save('old-menu', self.root),
                        *tap((RIGHT - BUTTONS['menu'], center)), save('menu', self.root), escape,
                        *tap((RIGHT - BUTTONS['inventory'], center)), save('bag', self.root), escape,
                        *tap((RIGHT - BUTTONS['touch-settings'], center)), save('gear', self.root)]
        if mode == 2:
            actions += self.relay_inputs(relay)
        if mode in (3, 4):
            actions += [stream, save('fall', self.root)]
        if mode == 3:
            # 页签贴住战场右缘。按原最小纵坐标和两排血条下沿取中心，展开后用 End 收回。
            w, h = INFO_TAB
            actions += [*tap((RIGHT - w // 2, INFO_TOP + h // 2)), tick(200), save('panel', self.root),
                        dict(type='physical_key_state', key='End', down=True), tick(40),
                        dict(type='physical_key_state', key='End', down=False), tick(200),
                        save('closed', self.root)]
        events, log = self.root / 'touch-pvp.json', self.root / 'client.log'
        events.write_text(json.dumps(actions), encoding='utf8')
        args = [chars.CLIENT, '--touch-pad', '--characters', '--account', 'test' if duel else 'sparring',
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
                # 入房会向房主重发已有席位的准备状态，须等到实际触控客户端自己的通知。
                seat = 1 if duel else 7
                for _ in range(64):
                    if pvp.until(host, 0, 44) == bytes([seat, 1]):
                        break
                else:
                    self.fail(f'房主未收到 {seat} 号席准备通知')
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
                checked_screenshots(actions)
                if mode == 2:
                    # 房主也必须收到两次来自触控客户端席位的通知，确保报名和取消都已到达频道。
                    for _ in range(2):
                        self.assertEqual(pvp.until(host, 0, 125), bytes([seat]))
                return json.loads(output)['checkpoints']
            finally:
                if client.poll() is None:
                    client.kill()

    def team_areas(self, ui, mode, phase, main_pair):
        """双人组队与擂台只展示出战两人，四对四显示八个小槽，均为友军在左。"""
        margin, dy, width, height = sprite('pvp-90cn', TEAM, 0)
        half = width // 2 + margin
        center = (LEFT + RIGHT) // 2
        origin, top = center - half, FIRST_Y
        areas = {}
        if main_pair:
            # VS 的闪电边缘叠在两半外框交界处，最顶端不得超出画面。
            vx, vy, end, base = rect(ui['pvp-vs'], sprite('pvp-90cn', TEAM, 1))
            self.assertEqual(vx + end, 2 * center)
            self.assertEqual(vy, max(0, top + (dy + height - (base - vy)) // 2))
        for side, seats in enumerate(((1, 3, 5, 7), (0, 2, 4, 6))):
            if not main_pair:
                # 四对四全部使用原图 44、51。每队按席号逐行从头像侧向中心排满两列。
                _, _, w, h = sprite('pvp-90cn', TEAM, 23 if side else 16)
                w = min(w, (half - margin) // 2)
                for index, seat in enumerate(seats):
                    key = f'party-bar-{seat}'
                    row, col = divmod(index, 2)
                    inset = margin + col * w
                    x = center + half - inset - w if side else origin + inset
                    y = top + row * h
                    self.assertEqual(ui[key + '-background']['position'], [x, y], key)
                    areas[key] = x, y, x + w, y + h
                    self.assertNotIn(key + '-team', ui)
                    self.assertIn(key + '-rank', ui)
                    hp = rect(ui[key + '-hp'], sprite('pvp-90cn', TEAM, 19 + 2 * side))
                    mp = rect(ui[key + '-mp'], sprite('pvp-90cn', TEAM, 20 + 2 * side))
                    self.assertEqual(hp[:2], (x + (3 if side else 42), y + 16), key)
                    self.assertEqual(mp[:3], (hp[0], hp[3], hp[2]), key)
                    self.assertTrue(hp[2] <= x + w and mp[3] <= y + h, key)
                continue
            # 双人房左侧为本机，擂台待战时则为通知 124 指定的蓝队第二席。
            main = seats[0]
            key = f'party-bar-{main}'
            self.assertEqual(ui[key + '-background']['position'], [origin, top])
            self.assertIn(key + '-team', ui)
            for field in ('rank', 'glow', 'seat', 'title'):
                self.assertNotIn(f'{key}-{field}', ui)
            left = origin + side * half
            areas[key] = left, top, left + half, top + dy + height
            x, y, end, base = rect(ui[key + '-hp'], sprite('pvp-90cn', TEAM, 9 + side))
            mx, my, mend, mbase = rect(ui[key + '-mp'], sprite('pvp-90cn', TEAM, 11))
            self.assertEqual((mx, my, mend), (x, base + 4, end), key)
            self.assertEqual((left + half - end if side else x - left, y - top), (57, 11), key)
            self.assertTrue(left <= x < end <= left + half and top <= y < mbase <= areas[key][3], key)
        for key in areas:
            self.assertTrue(any(k.startswith(key + '-face') for k in ui), key)
            self.assertTrue(any(k.startswith(key + '-name-') and v['text'] for k, v in ui.items()), key)
        if main_pair:
            hidden = tuple(f'party-bar-{seat}-' for seat in range(2, 8))
            self.assertFalse([key for key in ui if key.startswith(hidden)])
        reserved = phase in ('reserved', 'held')
        self.assertEqual('pvp-volunteer' in ui, mode == 2)
        self.assertEqual('pvp-request' in ui, mode == 2 and not reserved)
        self.assertEqual('pvp-cancel' in ui, reserved)
        self.assertFalse(any(key.startswith('pvp-next-') for key in ui))
        self.assertEqual([key for key in ui if key.startswith('pvp-candidate-')],
                         ['pvp-candidate-7'] if reserved else [])
        if mode == 2:
            label = 'pvp-candidate-7' if reserved else 'pvp-request'
            self.assertEqual(ui[label]['position'], [295, 339])
            areas[label] = rect(ui[label], sprite('pvp-90cn', TEAM, 8))
            prompt = ui['pvp-volunteer']['text']
            self.assertIn('普通攻击键', prompt)
            self.assertNotRegex(prompt, r'(?i)空格|space')
            if reserved:
                self.assertIn('5秒', ui['pvp-cancel']['text'])
        return areas

    def other_areas(self, ui, mode):
        """个人战和生存战保留原版八席条位及血蓝槽位。"""
        areas = {}
        for seat in range(8):
            key = f'party-bar-{seat}'
            x, y = ui[key + '-background']['position']
            if mode == 4:
                col, row = seat // 2, 1 - seat % 2
                areas[key] = rect(ui[key + '-team'], sprite('pvp-bar', 'pvp_ongamenet', 22))
                self.assertEqual(areas[key][:2], (x - 3, y - 3))
            else:
                col, row = seat % 4, seat // 4
                areas[key] = (x, y, x + 153, y + 29)
            self.assertEqual([x, y], [LEFT + 4 + col * 160, FIRST_Y + row * CLASSIC_ROW], key)
            self.assertEqual(ui[key + '-hp']['position'], [x + 29, y + 15], key)
            self.assertEqual(ui[key + '-mp']['position'], [x + 29, y + 23], key)
        return areas

    def verify(self, frame, mode, phase, main_pair):
        """核对两排席位与顶栏、快捷入口、触控圆及本模式的信息区相互避让。"""
        ui = dict(zip(frame['control_names'], frame['ui']['states']))
        battle = frame['dungeon']['pvp']
        self.assertEqual(battle['mode'], mode)
        self.assertFalse(battle['finished'])
        self.assertEqual(battle['playing'], phase != 'opening' and mode != 2)
        self.assertEqual('pvp-start-count' in ui, phase == 'opening')
        self.assertEqual('pvp-vs' in ui, main_pair)
        if phase in ('fall', 'panel', 'closed'):
            self.assertEqual(battle['kills'][0], 1)
            self.assertIn('party-bar-1-dead', ui)
        left, _, right, bottom = rect(ui['hud:experience-track'])
        self.assertEqual((left, right), (LEFT, RIGHT))
        # 战斗已显示独立席位，不再登记个人面板、血蓝文字、损失闪光及等级切换按钮。
        personal = ('hud:status-panel', 'hud:hp', 'hud:mp', 'hud:sp', 'hud:fatigue', 'hud:level', 'hud:rank')
        self.assertFalse([key for key in ui if key.startswith(personal)])
        hud = {name: rect(ui['hud:' + name]) for name in (*BUTTONS, 'background')}
        pad = frame['touch_pad']
        circles = pad['circles'][:4] + [ring['geometry'] for ring in pad['rings']]
        if mode == 2:
            self.assertIsNone(pad['buff'])
        else:
            self.assertEqual(pad['buff'], pad['circles'][-1][:2])
            circles.append(pad['circles'][-1])
        areas = self.team_areas(ui, mode, phase, main_pair) if mode in (1, 2) else self.other_areas(ui, mode)
        # 原版八席保留完整的两行高度，组队和擂台取实际血条与 VS 较低的下沿。
        lower = CLASSIC_BOTTOM
        if mode in (1, 2):
            lower = max(box[3] for key, box in areas.items() if key.startswith('party-bar-'))
            if main_pair:
                lower = max(lower, rect(ui['pvp-vs'], sprite('pvp-90cn', TEAM, 1))[3])
        self.assertEqual('pvp-clock' in ui, mode <= 2)
        self.assertEqual('pvp-teams' in ui, mode == 4 and phase != 'opening')
        counter = None
        if mode <= 2:
            counter = areas['clock'] = rect(ui['pvp-clock'], sprite('ui', 'pvptimecount', 12))
            x, y, _, _ = counter
            for n in range(1, 8):
                self.assertEqual(ui[f'pvp-time-{n}']['position'], [x + 11 + n * 16, y + 2])
        elif phase != 'opening' and mode == 4:
            counter = areas['teams'] = rect(ui['pvp-teams'], sprite('pvp-match', 'pvp_deathmatch', 0))
            x, y, _, _ = counter
            for side, dx, step in [(0, 125, 9), (1, 91, -9)]:
                counts = [k for k in ui if k.startswith(f'pvp-team-count-{side}-')]
                # survival_lives(4, 8) 两边各十次，1 号席死亡只扣蓝队一次。
                self.assertEqual(len(counts), 9 if phase == 'fall' and side == 1 else 10)
                for n in range(len(counts)):
                    self.assertEqual(ui[f'pvp-team-count-{side}-{n}']['position'], [x + dx + step * n, y + 18])
        elif phase != 'opening' and mode == 3:
            x, y, end, base = rect(ui['pvp-info'], sprite('pvp-match', 'pvp_deathmatch', 3))
            self.assertEqual(y, INFO_TOP)
            self.assertEqual(bounds(frame, 'pvp:survival-info'), [x, y, *INFO_TAB])
            if phase == 'panel':
                areas['panel'] = x, y, end, base
                self.assertEqual(ui['pvp-limit']['position'], [x + 37, y + 173])
                for n in range(8):
                    self.assertEqual(ui[f'pvp-info-name-{n}']['position'], [x + 59, y + 13 + 19 * n])
            else:
                # 第 3 帧收起后前 25 列仅前 34 行非透明，最后一列是右侧边线。
                self.assertNotIn('pvp-limit', ui)
                self.assertEqual(right - x, INFO_TAB[0])
                areas['tab'] = x, y, right - 1, y + INFO_TAB[1]
                areas['edge'] = right - 1, y, right, base
        # 组队和擂台的入口与倒计时同排。原版八席靠左，宽屏右上方能容纳三个按钮。
        height = counter[3] - counter[1] if counter else 0
        if mode in (1, 2):
            button_center = lower + max(BUTTON_SIZE, height) // 2
            counter_top = button_center - height // 2
            buttons = BUTTONS
        else:
            button_center = 40
            counter_top = lower
            buttons = {name: 4 + BUTTON_SIZE // 2 + distance - BUTTONS['menu']
                       for name, distance in BUTTONS.items()}
        if counter:
            x, y, end, _ = counter
            self.assertEqual((x, y), ((UI_WIDTH - (end - x)) // 2, counter_top))
        status_top = max(button_center + BUTTON_SIZE // 2, counter_top + height)
        for key, state in ui.items():
            if key.startswith(('hud:status-select:', 'hud:status-more', 'chat:line:')):
                self.assertGreaterEqual(state['position'][1], status_top, key)
        # 每帧同时核对绘制位置与最终命中框，避免按钮移走后原位仍可点击。
        for name, distance in buttons.items():
            x = right - distance - BUTTON_SIZE // 2
            y = button_center - BUTTON_SIZE // 2
            self.assertEqual(hud[name], (x, y, x + BUTTON_SIZE, y + BUTTON_SIZE), name)
            hits = [hit['rect'] for hit in frame['ui']['hits']
                    if frame['control_names'][hit['control']] == 'hud:' + name]
            self.assertEqual(hits, [[x, y, BUTTON_SIZE, BUTTON_SIZE]], name)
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

    def check_banners(self, ui, rows):
        """用原图 10、13 的外侧亮边核对蓝左红右，竖边必须在各自的头像侧。"""
        data, sheet = image('pvp-90cn', TEAM)
        for seat, index in ((1, 4), (0, 7)):
            key = f'party-bar-{seat}-team'
            x, y = ui[key]['position']
            _, frame = render.resolve(sheet, index)
            _, pixels = render.decode_pixels(data, sheet, index)
            self.assertEqual(frame['color'], 16)
            # 原图首行亮边位于主框的裁剪上沿之外，按每个像素的透明度容许场景底色差。
            for inset in (1, 2, 3):
                col = inset if seat == 1 else frame['width'] - 1 - inset
                blue, green, red, alpha = pixels[col * 4:col * 4 + 4]
                start = (x + col + INSET) * 3
                sample = rows[y][start:start + 3]
                for actual, source in zip(sample, (red, green, blue), strict=True):
                    self.assertLessEqual(abs(actual - source), 256 - alpha, (key, col, sample))

    def check_portraits(self, ui, rows):
        """以两名默认鬼剑士的同一待机帧为参照，逐行比较实际绘制的头像中央。"""
        lx, ly = ui['party-bar-1-portrait']['position']
        rx, ry = ui['party-bar-0-portrait']['position']
        _, _, w, h = sprite('pvp-90cn', TEAM, 2)
        self.assertEqual((lx + rx + w, ly), (UI_WIDTH, ry))
        # 默认鬼剑士预览锚点偏左，只有右侧头像的锚点应落在头像中心以右。
        for key, state in ui.items():
            if key.startswith('party-bar-1-face:'):
                self.assertLess(state['position'][0], lx + w // 2, key)
            if key.startswith('party-bar-0-face:'):
                self.assertGreater(state['position'][0], rx + w // 2, key)
        # 原框两角的亮边不对称，校验真实合成后的颜色，防止把外框也一并镜像。
        data, sheet = image('pvp-90cn', TEAM)
        _, pixels = render.decode_pixels(data, sheet, 0)
        x, y, end, _ = rect(ui['party-bar-0-background'], sprite('pvp-90cn', TEAM, 0))
        for col in (x + 2, end - 3):
            index = (2 * (end - x) + col - x) * 4
            blue, green, red, alpha = pixels[index:index + 4]
            self.assertEqual(alpha, 255)
            start = (INSET + col) * 3
            self.assertEqual(rows[y + 2][start:start + 3], bytes((red, green, blue)), col)
        # 中央不透明的脸部避开队色底框和擂台观察光圈，逐像素比较 RGB。
        inset = w // 2 - w // 10

        def face(left):
            """以头像孔的中线对称裁出相同范围，保留每个像素的色道顺序。"""
            start = (INSET + left + inset) * 3
            end = (INSET + left + w - inset) * 3
            return [list(struct.iter_unpack('3B', row[start:end]))
                    for row in rows[ly + h // 3:ly + h - h // 3]]

        left, right = face(lx), face(rx)
        self.assertNotEqual(left, right, '头像取样区必须包含能区分朝向的像素')
        for line, opposite in zip(left, right, strict=True):
            self.assertEqual(line, opposite[::-1])

    def check(self, mode, duel=False, relay='attack'):
        """房内仅展示名册，开战检查布局并直接取样每一席合成后的红蓝槽。"""
        frames = self.replay(mode, duel, relay)
        main_pair = duel or mode == 2
        if target := os.environ.get('DNF_PVP_SCREENSHOTS'):
            folder = Path(target) / ('touch-duel' if duel else f'touch-{mode}')
            if mode == 2 and relay != 'attack':
                folder = folder.with_name(f'{folder.name}-{relay}')
            folder.mkdir(parents=True, exist_ok=True)
            for phase in frames:
                name = f'{phase}.png'
                (folder / name).write_bytes((self.root / name).read_bytes())
        waiting = frames.pop('waiting')['control_names']
        self.assertIn('pvp:ready', waiting)
        self.assertTrue({'hud:status-panel', 'hud:level-toggle', 'hud:hp', 'hud:mp'}.issubset(waiting))
        self.assertFalse(any(k.startswith('party-bar-') for k in waiting))
        if duel:
            self.assertNotIn('hud:navigation:0', frames.pop('old-menu')['control_names'])
            menu, bag = frames.pop('menu'), frames.pop('bag')
            self.assertIn('hud:navigation:0', menu['control_names'])
            buttons = dict(zip(menu['control_names'], menu['ui']['states']))
            self.assertGreaterEqual(rect(buttons['myinfo:panel'])[1], rect(buttons['hud:menu'])[3])
            for snapshot, panel in [(menu, 'myinfo:panel'), (bag, 'game-window:inventory:close')]:
                names = snapshot['control_names']
                self.assertLess(names.index('pvp-clock'), names.index(panel))
            self.assertTrue(frames.pop('gear')['touch_pad']['editing'])
        for phase, frame in frames.items():
            with self.subTest(phase=phase):
                self.verify(frame, mode, phase, main_pair)
        if mode == 2:
            prompts = {phase: frame['ui']['states'][frame['control_names'].index('pvp-volunteer')]['text']
                       for phase, frame in frames.items()}
            self.assertNotEqual(prompts['playing'], prompts['reserved'])
            self.assertEqual(prompts['playing'], prompts['cancelled'])
            if relay != 'space':
                self.assertEqual(prompts['interrupted'], prompts['playing'])
                self.assertEqual(prompts['held'], prompts['reserved'])
            if relay == 'attack':
                self.assertEqual(frames['playing']['touch_pad']['attack'], list(ATTACK))
        if mode == 3:
            lines = {phase: [state['text'] for key, state in zip(frame['control_names'], frame['ui']['states'])
                             if key.startswith('chat:line:')] for phase, frame in frames.items()}
            # 宽屏下聊天左移，战绩居中后仍能容纳整行，展开和收起均不能截断正文。
            self.assertTrue(lines['fall'])
            self.assertEqual(lines['panel'], lines['fall'])
            self.assertEqual(lines['closed'], lines['fall'])
        frame = frames['playing']
        ui = dict(zip(frame['control_names'], frame['ui']['states']))
        _, _, rows = png(self.root / 'playing.png')
        if main_pair:
            self.check_banners(ui, rows)
            self.check_portraits(ui, rows)
        for seat in range(2 if main_pair else 8):
            key = f'party-bar-{seat}'
            for slot in ('hp', 'mp'):
                x, y = ui[key + '-' + slot]['position']
                if main_pair:
                    # 姓名与职业名靠外侧，主槽中部取样避开文字及两侧阶梯。
                    index = 11 if slot == 'mp' else 9 + int(x > 320)
                    _, _, w, h = sprite('pvp-90cn', TEAM, index)
                    x += w // 2
                    y += h // 2
                else:
                    x += 10
                    if mode == 1:
                        index = 19 + 2 * int(x > 320) + int(slot == 'mp')
                        y += sprite('pvp-90cn', TEAM, index)[3] // 2
                offset = (x + INSET) * 3
                red, _, blue = rows[y][offset:offset + 3]
                self.assertGreater(red if slot == 'hp' else blue, blue if slot == 'hp' else red, (seat, slot))

    def test_individual(self):
        """个人战八席。"""
        self.check(0)

    def test_team(self):
        """组队战四对四。"""
        self.check(1)

    def test_team_duel(self):
        """组队战一对一，核对主槽、镜像头像和下方倒计时。"""
        self.check(1, duel=True)

    def test_relay(self):
        """擂台待战时普攻键报名和取消，系统取消触点不发起申请。"""
        self.check(2)

    def test_relay_request(self):
        """直接点申请出战图报名，长按同一位置松开取消。"""
        self.check(2, relay='request')

    def test_relay_space(self):
        """实体空格在擂台待战时优先于角色增益指令，两次按下分别报名、取消。"""
        self.check(2, relay='space')

    def test_survival(self):
        """个人生存战轻触展开信息窗，检查公告换行，再用 End 收起。"""
        self.check(3)

    def test_team_survival(self):
        """团队生存战双方余命。"""
        self.check(4)


if __name__ == '__main__':
    unittest.main()
