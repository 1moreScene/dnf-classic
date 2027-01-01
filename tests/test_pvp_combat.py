"""用两份正常客户端穿过临时频道和 UDP 回环代理，验证控制权和命中到达时序。"""
import json
import os
import struct
import threading
import time
import unittest

import test_pvp as pvp
from party_loss import PartyLoss, reliable_messages


def chat_command(command):
    """用正式的打开、输入法提交、确认三个事件发送命令。"""
    from test_chat_input import key, text
    return [key(), text(command), key()]


class DuelNetwork(PartyLoss):
    """按方向暂存真实 UDP 数据报，包括重传和后续包，另一方向继续发送。"""

    def __init__(self):
        """仅统计每个可靠序号的首次传输，聚合内的多条命中分别记录。"""
        super().__init__()
        self.lock = threading.Lock()
        self.seen = set()
        self.hits = []
        self.states = []
        self.falls = []
        self.hold = False
        self.hold_grabbed = None
        self.waiting = []
        self.since = None

    def forward(self, receiver):
        """收到非 STUCK 的受击方 13 后开始延迟，完全保留聚合、序号和报文内容。"""
        raw, source = receiver.recvfrom(65535)
        if source[0] != '127.0.0.1' or source[1] not in self.routes:
            return
        _, sender = self.routes[source[1]]
        dest = next(port for port, (_, sock) in self.routes.items() if sock is receiver)
        with self.lock:
            batch = set()
            for seat, seq, message in reliable_messages(raw):
                if (seat, seq) in self.seen:
                    continue
                batch.add((seat, seq))
                if struct.unpack_from('<BH', message) == (2, 5):
                    data = bytes((((b << 3) | (b >> 5)) & 255) ^ 4 for b in message[7:])
                    self.states.append((seat, *struct.unpack_from('<HHB', data)))
                    if data[4] == 4:
                        self.falls.append((seat, data))
                    if self.hold_grabbed == seat and data[4] == 9 and self.since is None:
                        self.since = time.monotonic()
                        self.blocked = source[1]
                if struct.unpack_from('<BH', message) != (2, 0x13):
                    continue
                body = bytes((((b << 3) | (b >> 5)) & 255) ^ 4 for b in message[7:])
                attack_net, actor, target_net, victim, _, *tail = struct.unpack('<4Hf5hBH', body)
                stuck = bool(tail[-2])
                self.hits.append((seat, attack_net, actor, target_net, victim, stuck))
                if self.hold and seat == 1 and not stuck and not self.waiting:
                    self.since = time.monotonic()
                    self.blocked = source[1]
            self.seen.update(batch)
            if self.since is not None and self.blocked == source[1]:
                self.waiting.append((sender, raw, ('127.0.0.1', dest)))
            else:
                sender.sendto(raw, ('127.0.0.1', dest))

    def release(self):
        """一次放行所有排队数据报并返回首包真实延迟秒数。"""
        with self.lock:
            elapsed = time.monotonic() - self.since
            self.hold = False
            self.since = None
            for sender, raw, dest in self.waiting:
                sender.sendto(raw, dest)
            self.waiting.clear()
            return elapsed


def approach(tick, first, second, distance):
    """只通过方向键靠近，停步之后再单独发动一次攻击。"""
    for _ in range(240):
        x, y, _ = first['position']
        tx, ty, _ = second['position']
        arrived = abs(tx-x) <= distance and abs(ty-y) <= 6
        keys = dict(ArrowUp=y-ty>6, ArrowDown=ty-y>6, ArrowRight=tx-x>distance, ArrowLeft=x-tx>distance)
        first = tick(0, keys=keys)
        second = tick(1)
        if arrived:
            for _ in range(6):
                time.sleep(.025)
                first, second = tick(0), tick(1)
            return first, second
    raise AssertionError('未能到达测试位置')


class Duel(unittest.TestCase):
    """独立账号与临时数据库，测试客户端只接收按键和经过时间。"""
    setUp = pvp.Pvp.setUp
    start = pvp.Pvp.start
    stop = pvp.Pvp.stop
    tearDown = pvp.Pvp.tearDown
    peer = pvp.Pvp.peer
    play_clients = pvp.Pvp.play_clients
    close_clients = pvp.Pvp.close_clients

    def test_standing_protection(self):
        """组队战只按一次普攻，双方按同一份实扣显示站立保护，硬直恢复后清零。"""
        net = DuelNetwork()

        def replay(tick, first, second):
            """分别采样受击端与攻击端看到的同一角色，允许网络通知错开一帧。"""
            victim = str(first['others'][0]['actor'])
            for view in (first, second):
                self.assertEqual(view['pvp']['mode'], 1)
                self.assertEqual(view['pvp']['standing_protection'][victim], 0)
            for _ in range(4):
                first, second = approach(tick, first, second, 80)
                before, maximum = second['hp'], second['max_hp']
                start = len(net.hits)
                observed = [set(), set()]
                for n in range(100):
                    first = tick(0, ms=20, keys={'KeyX': n == 0})
                    second = tick(1, ms=20)
                    time.sleep(.022)
                    remote = first['others'][0]
                    for samples, view, target in zip(observed, (first, second), (remote, second)):
                        self.assertEqual(target['position'][2], 0)
                        self.assertIn(target['state'], ('Standing', 'Knockback'))
                        self.assertEqual(view['pvp']['protection'][victim], [0, 0])
                        if target['state'] == 'Knockback' and target['hp'] < before:
                            samples.add(view['pvp']['standing_protection'][victim])
                    if all(observed) and remote['state'] == second['state'] == 'Standing':
                        break
                hits = net.hits[start:]
                self.assertEqual(len(hits), 1, hits)
                if hits[0][-1]:
                    # 只有真实闪避才重新起手，不重试缺失的进度或伤害回报。
                    self.assertEqual(second['hp'], before)
                    self.assertEqual(observed, [set(), set()])
                    continue
                self.assertEqual(hits[0][0], 1)
                applied = before - second['hp']
                self.assertGreater(applied, 0)
                self.assertLess(applied, maximum * .25)
                self.assertEqual(remote['damage_report']['applied'], applied)
                self.assertEqual((remote['hp'], remote['max_hp']), (second['hp'], maximum))
                expected = applied / (maximum * .25)
                self.assertEqual(observed, [{expected}, {expected}])
                for view, target in ((first, remote), (second, second)):
                    self.assertEqual(target['state'], 'Standing')
                    self.assertEqual(view['pvp']['standing_protection'][victim], 0)
                return
            self.fail(net.hits)

        self.play_clients(False, levels=(60, 60), exercise=replay, network=net)

    def test_standing_protection_fall(self):
        """组队战的首刀实扣达最大 HP 的四分之一，双方直接进入贴地倒地恢复。"""
        net = DuelNetwork()

        def replay(tick, first, second):
            """检查受击方唯一的倒地通知和两端动作，排除普攻第三刀自身的浮空。"""
            victim = str(first['others'][0]['actor'])
            self.assertEqual(first['pvp']['mode'], 1)
            for _ in range(4):
                first, second = approach(tick, first, second, 39)
                before, start = second['hp'], len(net.hits)
                histories = [[], []]
                for n in range(100):
                    first = tick(0, ms=25, keys={'KeyX': n == 0})
                    second = tick(1, ms=25)
                    time.sleep(.022)
                    remote = first['others'][0]
                    for history, view, target in zip(histories, (first, second), (remote, second)):
                        self.assertEqual(target['position'][2], 0)
                        if not history or history[-1] != target['state']:
                            history.append(target['state'])
                        if target['state'] == 'Damage':
                            self.assertEqual(view['pvp']['standing_protection'][victim], 0)
                    if all('Damage' in h and h[-1] == 'Standing' for h in histories):
                        break
                hits = net.hits[start:]
                self.assertEqual(len(hits), 1, hits)
                seat, _, _, domain, actor, stuck = hits[0]
                if stuck:
                    self.assertEqual(second['hp'], before)
                    self.assertFalse(net.falls)
                    continue
                applied = before - second['hp']
                self.assertEqual(seat, 1)
                self.assertGreaterEqual(4 * applied, second['max_hp'])
                self.assertGreater(second['hp'], 0)
                self.assertEqual(remote['damage_report']['applied'], applied)
                self.assertEqual(remote['hp'], second['hp'])
                # 05h 状态 4 的五个参数为直接恢复阶段，不含弹起速度。
                self.assertEqual(net.falls, [(seat, struct.pack('<HHBH5B', domain, actor, 4, 5, 4, 2, 0, 0, 0))])
                for history, view in zip(histories, (first, second)):
                    self.assertEqual(history, ['Standing', 'Damage', 'SittingMotion', 'Standing'])
                    self.assertEqual(view['pvp']['standing_protection'][victim], 0)
                    self.assertEqual(view['pvp']['protection'][victim], [0, 0])
                return
            self.fail(net.hits)

        # PVF n_lswd_dainslef.equ 允许一级穿戴，耐久 35；按实战天平结算对一级魔法师的首击。
        self.play_clients(False, defender=3, levels=(1, 1), items=[(3, 9, 27546, 35, 0)],
                          exercise=replay, network=net)

    def pull(self, delivery, skills=(31, 54), action='JobSpecific(26)', strikes=1, client_ms=None):
        """同一次普通攻击强制抓取，只改变首个成功命中回报的到达阶段。"""
        net = DuelNetwork()
        net.hold = client_ms is None and delivery != 'early'
        host_steps = [] if client_ms is None else [chat_command(f'//ping {client_ms}')]

        def replay(tick, first, second):
            """等受击端实际命中，在普攻尚未结束时强制取消，确保抓取自身够不到。"""
            if client_ms is not None:
                first, second = tick(0, next_stream=True, inspect_ping=True), tick(1, inspect_ping=True)
                for view, delay in ((first, client_ms), (second, 0)):
                    self.assertEqual((view['display_us'] or 0) - (view['channel_us'] or 0), delay * 1000)
            for _ in range(4):
                # 这组初始站位停在横距 127，第一刀还有 3 单位交叠。靠得更近时，
                # 裂波斩试探本身也能碰到击退中的角色，即使零延迟也会抓到。
                first, second = approach(tick, first, second, 135)
                before = second['hp']
                start = len(net.hits)
                for n in range(35):
                    first = tick(0, ms=25, keys={'KeyX': n == 0})
                    second = tick(1, ms=25)
                    time.sleep(.027)
                    if len(net.hits) > start and (net.waiting or client_ms or first['others'][0]['hp'] < before):
                        break
                if len(net.hits) > start and net.hits[start][-1]:
                    # STUCK 没有成功接触。只在真实闪避后重新起手。
                    continue
                self.assertEqual(len(net.hits), start + 1, net.hits)
                self.assertEqual(first['state'], 'NormalAttack')
                self.assertLess(second['hp'], before)
                self.assertEqual(second['others'][0]['state'], 'NormalAttack')
                break
            else:
                self.fail(net.hits)
            normal_hp = second['hp']
            self.assertEqual(first['others'][0]['hp'], before if net.hold or client_ms else normal_hp)
            first = tick(0, ms=25, keys={'KeyA': True})
            self.assertEqual(first['state'], action)
            states, remote, positions = [], [], []
            for n in range(150):
                if net.waiting and ((delivery == 'during' and n == 2)
                                    or (delivery == 'late' and first['state'] == 'Standing')):
                    # 模拟高延迟链路，期间不改动游戏时钟或命中通知。
                    self.assertEqual(first['state'], action if delivery == 'during' else 'Standing')
                    time.sleep(.13)
                    self.assertGreaterEqual(net.release(), .12)
                first = tick(0, ms=25, keys={'KeyA': False})
                second = tick(1, ms=25)
                states.append(second['state'])
                remote.append(first['others'][0]['state'])
                positions.append(second['position'])
                time.sleep(.026)
                if n >= 100 and first['state'] == second['state'] == remote[-1] == 'Standing':
                    break
            self.assertFalse(net.waiting)
            seat, domain, actor, _, _, stuck = net.hits[start]
            self.assertEqual((seat, stuck), (1, False))
            body = [s for s, d, a, *_ in net.hits[start:] if (d, a) == (domain, actor)]
            # 唯一的受击端本体命中是普攻。抓取直击由施放端发出，喷发物件有独立身份。
            self.assertEqual(body, [1] + [0] * strikes if delivery == 'during' else [1], net.hits)
            self.assertEqual(first['others'][0]['hp'], second['hp'])
            self.assertEqual(second['state'], 'Standing')
            self.assertEqual(remote[-1], 'Standing')
            for sequence in [states, remote]:
                self.assertEqual('Down' in sequence, delivery == 'during')
            if delivery == 'during':
                self.assertLess(second['hp'], normal_hp)
                self.assertIn('Damage', states)
                self.assertTrue(any(pos[2] > 0 and state == 'Down' for pos, state in zip(positions, states)))
            else:
                self.assertEqual(second['hp'], normal_hp)

        self.play_clients(False, skills=skills, exercise=replay, network=net, host_steps=host_steps)
        if client_ms is not None:
            log = (self.root/'client-0.log').read_text('utf8')
            self.assertIn(f'入站设置 {client_ms} ms', log)
            self.assertEqual('已申请抓取' in log, delivery == 'during', log)
            self.assertNotIn('[决斗测试]', (self.root/'client-1.log').read_text('utf8'))

    def light_combo(self, pull):
        """实际光剑里鬼第一刀，对照直接交付和裂波试探后交付同一个可靠包。"""
        net = DuelNetwork()
        net.hold = pull

        def swordman(db):
            """给临时角色安装剑魂成长，武器和技能都由登录明细同步。"""
            db.execute("UPDATE characters SET grow_type=1 WHERE slot_index=0")

        def replay(tick, first, second):
            """统计受击者的实际扣血与 13h 发起席，不使用伤害数字的显示次数。"""
            for _ in range(4):
                first, second = approach(tick, first, second, 113)
                before = second['hp']
                start = len(net.hits)
                cancel = None
                losses = []
                mirrored = []
                caught = False
                for frame in range(180):
                    if net.waiting and cancel is None:
                        cancel = frame
                    if cancel is not None and frame == cancel + 2:
                        self.assertEqual(first['state'], 'JobSpecific(32)')
                        time.sleep(.13)
                        net.release()
                    first = tick(0, ms=20, keys={'KeyA': frame == 0, 'KeyS': frame == cancel})
                    second = tick(1, ms=20)
                    time.sleep(.021)
                    for history, view in ((losses, second), (mirrored, first['others'][0])):
                        if view['hp'] < (history[-1] if history else before):
                            history.append(view['hp'])
                    caught |= second['state'] == 'Down'
                    if frame > 45 and first['state'] == second['state'] == 'Standing' and not net.waiting:
                        break
                hits = net.hits[start:]
                self.assertTrue(hits)
                seat, domain, owner, target_net, victim, stuck = hits[0]
                self.assertEqual(seat, 1)
                if stuck:
                    self.assertEqual((len(hits), losses), (1, []))
                    continue
                self.assertTrue(all(h[3:5] == (target_net, victim) for h in hits))
                body = [s for s, d, a, *_ in hits if (d, a) == (domain, owner)]
                self.assertEqual(body, [1, 0, 0] if pull else [1], hits)
                self.assertEqual(caught, pull)
                if pull:
                    self.assertIsNotNone(cancel)
                    self.assertGreaterEqual(len(losses), 3)
                else:
                    self.assertEqual([h[0] for h in hits], [1, 0])
                    self.assertNotEqual(hits[1][1:3], (domain, owner))
                    if hits[1][-1]:
                        self.assertEqual(len(losses), 1)
                        continue
                self.assertEqual(len(losses), sum(not h[-1] for h in hits), hits)
                self.assertEqual(mirrored, losses)
                self.assertEqual(first['others'][0]['hp'], second['hp'])
                return
            self.fail(net.hits)

        self.play_clients(False, skills=(67, 58, 59), items=[(3, 9, 28205, 10, 0)],
                          prepare=swordman, exercise=replay, network=net)

    def test_light_combo(self):
        """受击席判交第一刀，攻击席派发唯一一次物件追击。"""
        self.light_combo(False)

    def test_light_combo_vane(self):
        """第一刀的 13h 跨过强制取消，抓取仍成立且原先的伤害保留一次。"""
        self.light_combo(True)

    def test_hundred_sword(self):
        """真实双端完整施放，剑阵落地、斩击与本体终结分别核对来源、实扣和双方 HP。"""
        net = DuelNetwork()

        def prepare(db):
            """临时剑魂已觉醒，按 SKL 保留无色小晶块消耗。"""
            db.execute("UPDATE characters SET grow_type=17 WHERE slot_index=0")
            db.execute("INSERT INTO character_items(character_id,space,slot,item_id,additional,durability) "
                       "SELECT character_id,0,74,3037,30,0 FROM characters WHERE slot_index=0")

        def replay(tick, first, second):
            """经过开场冷却后用快捷键施放。受身保护期间不要求每次取剑都命中。"""
            for _ in range(first['pvp']['initial_cool_times']['86'][1] // 1000 + 1):
                first, second = tick(0, ms=1000), tick(1, ms=1000)
            first, second = approach(tick, first, second, 145)
            hp, losses = second['hp'], []
            local, remote = set(), set()
            landed = None
            finish = None
            for frame in range(620):
                first = tick(0, ms=20, keys={'KeyA': frame == 0})
                second = tick(1, ms=20)
                time.sleep(.021)
                other = second['others'][0]
                for view, identities in ((first, local), (other, remote)):
                    identities.update(tuple(o[1]) for o in view['passive_object_states'] if o[0] == 20051)
                if second['hp'] < hp:
                    losses.append(second['hp'])
                hp = second['hp']
                if landed is None and other['state'] == 'JobSpecific(48)':
                    with net.lock:
                        landed = sum(h[1:3] in remote for h in net.hits)
                if finish is None and first['state'] == 'JobSpecific(49)':
                    finish = frame
                if finish is not None and frame - finish > 30 and first['state'] == other['state'] == 'Standing':
                    break
            self.assertIsNotNone(finish)
            self.assertEqual(len(local), 1)
            self.assertEqual(remote, local)
            self.assertEqual(landed, 1)
            with net.lock:
                hits = list(net.hits)
                self.assertEqual(sum(s[0] == 0 and s[-1] == 48 for s in net.states), 24)
            self.assertGreater(sum(h[1:3] in local for h in hits), landed + 1)
            self.assertEqual(sum(h[1:3] not in local for h in hits), 1)
            self.assertEqual(len(losses), sum(not h[-1] for h in hits), hits)
            self.assertEqual(first['others'][0]['hp'], hp)

        self.play_clients(False, skills=(86,), items=[(3, 9, 28205, 10, 0)],
                          prepare=prepare, exercise=replay, network=net)

    def test_early(self):
        """普攻命中已经交付，后续抓空不能重新消费。"""
        self.pull('early')

    def test_pull(self):
        """回报跨过强制取消，当前抓取试探接到普攻触点。"""
        self.pull('during')

    def test_late(self):
        """回报错过整个抓取，不能补抓或重扣 HP。"""
        self.pull('late')

    def test_pull_vane(self):
        """强制裂波斩从前一击接触进入上挑与下劈，两次直击分别验证。"""
        self.pull('during', skills=(58, 59), action='JobSpecific(32)', strikes=2)

    def test_manual_delay(self):
        """通过聊天指令延迟原始 NUDP 收包，代理只计数，绝不暂存或改写。"""
        self.pull('during', client_ms=180)

    def test_chat_ping(self):
        """普通启动后在同一场对战内调整、纠错和关闭，另一端始终只显示自身频道读数。"""
        from test_chat_input import key
        steps = [chat_command('//ping 40')]
        invalid = ('//ping', '//ping -1', '//ping 601', '//ping 1 2', '//pingx 0')
        for draft in invalid:
            steps.append([*chat_command(draft), key('Escape')])
        steps.extend([chat_command('//ping   600 '), chat_command('//ping 0')])

        def replay(tick, first, second):
            """只读窗口使用的 Ping 和原始频道值，逐次核对差额。"""
            for index, expected in enumerate([0, 40, *([40] * len(invalid)), 600, 0]):
                host = tick(0, inspect_ping=True, next_stream=index > 0)
                guest = tick(1, inspect_ping=True)
                for view, ms in ((host, expected), (guest, 0)):
                    self.assertEqual((view['display_us'] or 0) - (view['channel_us'] or 0), ms * 1000)

        self.play_clients(False, exercise=replay, host_steps=steps)

    def test_manual_vane(self):
        """裂波斩也走客户端整条入站线路，核对上挑、下劈和两端复位。"""
        self.pull('during', skills=(58, 59), action='JobSpecific(32)', strikes=2, client_ms=180)

    def test_manual_zero(self):
        """零毫秒时保留终端日志，正常到达的普攻回报不能再次使用。"""
        self.pull('early', client_ms=0)

    def test_manual_vane_zero(self):
        """同站位零延迟的裂波斩不得产生额外接触，排除技能本身够得着。"""
        self.pull('early', skills=(58, 59), action='JobSpecific(32)', strikes=2, client_ms=0)

    @unittest.skipUnless(os.name == 'nt', '沿用 Windows 隐藏窗口提交检查')
    def test_ping_window(self):
        """双端开战后继续在隐藏窗口绘制同一角色，核对实际提交的右上角 Ping。"""
        profile = self.root / 'duel-ping.json'

        def replay(tick, first, second):
            """进入对战并验证窗口读取的样本中只增加一次单向延迟。"""
            frame = tick(0, next_stream=True, inspect_ping=True)
            self.assertTrue(frame['pvp']['playing'])
            self.assertEqual(frame['display_us'] - (frame['channel_us'] or 0), 180000)

        self.play_clients(False, exercise=replay, host_steps=[chat_command('//ping 180')], host_profile=profile)
        report = json.loads(profile.read_bytes())
        self.assertTrue(report['completed'])
        self.assertEqual(report['presented_frames'], 3)
        for frame in report['frames']:
            ping = frame['overlay'].splitlines()[1]
            self.assertRegex(ping, r'^ping : \d+ ms$')
            self.assertGreaterEqual(int(ping.split()[2]), 180)

    def skill(self, job, skill, distance, obj=None, grab=True):
        """不按普攻键，从技能输入、真实碰撞到受击和复位检查两端。"""
        net = DuelNetwork()

        def replay(tick, first, second):
            """只允许真实 STUCK 重新施放，冷却期不改技能表。"""
            for _ in range(4):
                first, second = approach(tick, first, second, distance)
                hp, mp, start = second['hp'], first['mp'], len(net.hits)
                states, remote, heights, objects = [], [], [], set()
                victim = str(first['others'][0]['actor'])
                observed = [set(), set()]
                for n in range(135):
                    first = tick(0, ms=25, keys={'KeyA': n == 0})
                    second = tick(1, ms=25)
                    if n == 0:
                        self.assertLess(first['mp'], mp)
                    states.append(second['state'])
                    remote.append(first['others'][0]['state'])
                    heights.append(second['position'][2])
                    # 14h 和 05h 有网络时差。两端分别采样同一目标的显示值，再对照共同出现的进度。
                    for samples, view in zip(observed, (first, second)):
                        samples.add(tuple(view['pvp']['protection'][victim]))
                    objects.update(second['others'][0]['passive_objects'])
                    time.sleep(.026)
                self.assertGreater(len(net.hits), start)
                if all(hit[-1] for hit in net.hits[start:]):
                    for _ in range(60):
                        first, second = tick(0, ms=200), tick(1, ms=200)
                    continue
                self.assertEqual(net.hits[start][0], 1)
                self.assertLess(second['hp'], hp, (net.hits, set(states), set(remote), objects))
                self.assertEqual(first['others'][0]['hp'], second['hp'])
                self.assertGreater(max(heights), 0)
                self.assertTrue(any(air > 0 for air, _ in observed[0] & observed[1]), observed)
                for view in (first, second):
                    self.assertEqual(view['pvp']['protection'][victim], [0, 0])
                if obj:
                    self.assertIn(obj, objects)
                if job == 4:
                    self.assertEqual([hit[0] for hit in net.hits[start:]], [1, 1])
                if skill == 58:
                    self.assertEqual(sum(hit[0] == 0 for hit in net.hits[start:]), 2)
                for sequence in [states, remote]:
                    if grab:
                        self.assertIn('Down', sequence)
                    self.assertIn('Damage', sequence)
                    self.assertEqual(sequence[-1], 'Standing')
                return
            self.fail(net.hits)

        self.play_clients(False, attacker=job, skills=(skill,), exercise=replay, network=net)

    def test_upper_slash(self):
        """上挑从快捷栏发动，经双方运动通知完成浮空、落地与恢复。"""
        self.skill(0, 46, 39, grab=False)

    def test_vane(self):
        """裂波斩带起目标、下劈并释放剑气。"""
        self.skill(0, 58, 39, 20022)

    def test_blood(self):
        """嗜魂之手的试探、抓取、直击和非出血喷发。"""
        self.skill(0, 31, 39, 20017)

    def test_smasher(self):
        """圣职者虎袭由被抛者发送释放动作和直击。"""
        self.skill(4, 8, 39)

    def test_wave(self):
        """距离超过本体攻击范围，地裂波动剑由远端剑气造成伤害。"""
        self.skill(0, 20, 165, 20001, False)

    def fatal_grab(self, skill, reverse=False, survival=False, delayed=False, job=0):
        """以试探成功为界将受击者降至一滴血，直击、死亡、计分和状态全走实际链路。"""
        from test_active_status_party import build_test_program
        program = build_test_program()
        net = DuelNetwork()
        source, victim = (1, 0) if reverse else (0, 1)
        if delayed:
            net.hold_grabbed = victim

        def replay(tick, first, second):
            """两端同时观察倒地、落地死亡和胜负，抓包核对只由死者发送死亡状态。"""
            clients = [first, second]
            for _ in range(4):
                clients[:] = approach(tick, *clients, 39)
                start = len(net.hits)
                for n in range(100):
                    clients[source] = tick(source, ms=25, keys={'KeyA': n == 0})
                    clients[victim] = tick(victim, ms=25)
                    time.sleep(.026)
                    if len(net.hits) > start:
                        break
                self.assertGreater(len(net.hits), start)
                if not net.hits[start][-1]:
                    break
                for _ in range(60):
                    clients[:] = tick(0, ms=200), tick(1, ms=200)
            else:
                self.fail(net.hits)
            self.assertEqual(net.hits[start][0], victim)
            clients[victim] = tick(victim, next_stream=True, ms=1)
            self.assertEqual(clients[victim]['hp'], 1)
            views = [[], []]
            dead_at = None
            held_motions = set()
            fall_motion = None
            # 549430 的终结慢动作持续 3920 毫秒。4ED25B 的一秒从死亡动作按战斗时钟累计。
            for _ in range(180 + (3920 + 24) // 25):
                clients[:] = tick(0, ms=25), tick(1, ms=25)
                for history, actor in zip(views, (clients[victim], clients[source]['others'][0])):
                    if actor['state'] == 'Down':
                        held_motions.add(actor['motion'])
                    if actor['state'] == 'Damage':
                        fall_motion = actor['motion']
                    row = (actor['state'], actor['hp'])
                    if not history or row != history[-1]:
                        history.append(row)
                battle_ms = clients[victim]['pvp']['battle_ms']
                if clients[victim]['state'] == 'Dead' and dead_at is None:
                    dead_at = battle_ms
                if any(c['pvp']['kills'][source] for c in clients):
                    self.assertIsNotNone(dead_at, views)
                    self.assertGreaterEqual(battle_ms - dead_at, 1000, views)
                if delayed and net.waiting and clients[source]['pvp']['finished']:
                    self.assertEqual(clients[source]['others'][0]['hp'], 0)
                    net.release()
                if (all(view[-1] == ('Dead', 0) for view in views)
                        and all(c['pvp']['kills'][source] for c in clients)
                        and (survival or all(c['pvp']['finished'] for c in clients))):
                    break
                time.sleep(.026)
            _, _, _, domain, actor, _ = net.hits[start]
            states = [s for seat, d, a, s in net.states if (seat,d,a) == (victim,domain,actor)]
            context = (views, states, [c['pvp']['kills'] for c in clients], net.hits)
            self.assertIn(9, states, context)
            self.assertIn(4, states[states.index(9)+1:], context)
            self.assertEqual(states.count(5), 1, context)
            self.assertEqual(states[-1], 5, context)
            self.assertFalse(net.waiting)
            for history in views:
                self.assertEqual(history[-1], ('Dead', 0), context)
            # 死亡保留倒地主体。额外核对高度和实际 ANI，防止只改状态号却仍悬在手上。
            self.assertIsNotNone(fall_motion, context)
            self.assertNotIn(fall_motion, held_motions, context)
            for actor in (clients[victim], clients[source]['others'][0]):
                self.assertEqual(actor['motion'], fall_motion, context)
                self.assertEqual(actor['position'][2], 0, context)
            for c in clients:
                self.assertEqual(c['pvp']['kills'][source], 1, context)
                self.assertEqual(c['pvp']['finished'], not survival, context)
            if survival:
                for _ in range(200):
                    clients[:] = tick(0, ms=25), tick(1, ms=25)
                    local, remote = clients[victim], clients[source]['others'][0]
                    if all(a['state'] == 'Standing' and a['hp'] > 0 for a in (local, remote)):
                        break
                    time.sleep(.025)
                self.assertEqual(local['hp'], local['max_hp'])
                self.assertEqual(remote['hp'], local['hp'])
                self.assertEqual([local['state'], remote['state']], ['Standing', 'Standing'])
                self.assertTrue(all(c['pvp']['playing'] and c['pvp']['kills'][source] == 1 for c in clients))

        jobs = (0, job) if reverse else (job, 0)
        self.play_clients(survival, *jobs, skills=(skill,), exercise=replay, network=net, reverse=reverse,
                          guest_fixture=(program, [dict(type='fixture_pvp_last_hp')]))

    def test_fatal_vane(self):
        """房主裂波斩直击致死，被抓方须从状态九进入倒地和死亡。"""
        self.fatal_grab(58)

    def test_fatal_blood_host(self):
        """客方嗜魂之手直击致死，房主自己上报死亡。"""
        self.fatal_grab(31, reverse=True)

    def test_fatal_smasher(self):
        """虎袭由被抛者发出释放和直击，击杀归属仍是攻击方。"""
        self.fatal_grab(8, job=4)

    def test_fatal_vane_delayed(self):
        """从状态九开始暂存受击端 UDP，故意让 46、47 在最后的血量与倒地动作之前到达。"""
        self.fatal_grab(58, delayed=True)

    def test_fatal_blood_survival(self):
        """生存战被抓致死后双方都要收到死亡、复活并恢复站立。"""
        self.fatal_grab(31, survival=True)

    def test_freeze_recovery(self):
        """剑气真实命中后由受击端请求冰冻与解除。两端都应保留 4 → 9 的累计，贴地恢复后归零。"""
        from test_active_status_party import build_test_program
        program = build_test_program()
        # play_clients 配技能时双方为 60 级，使用同级冰冻，避免默认 5 级被等级差缩到零。
        commands = [dict(type='fixture_status', id=1, level=60, remove=remove) for remove in (False, True)]
        net = DuelNetwork()

        def replay(tick, first, second):
            """只在两端都收到伤害和浮空动作后附加冰冻，不注入保护值或动作包。"""
            victim = str(first['others'][0]['actor'])
            for _ in range(4):
                first, second = approach(tick, first, second, 165)
                start = len(net.hits)
                for n in range(55):
                    first = tick(0, ms=20, keys={'KeyA': n == 0})
                    second = tick(1, ms=20)
                    time.sleep(.022)
                    value = second['pvp']['protection'][victim]
                    if (first['others'][0]['state'] == second['state'] == 'Damage'
                            and value[0] > 0 and value == first['pvp']['protection'][victim]):
                        break
                else:
                    self.assertGreater(len(net.hits), start)
                    self.assertTrue(all(hit[-1] for hit in net.hits[start:]), net.hits)
                    for _ in range(60):
                        first, second = tick(0, ms=200), tick(1, ms=200)
                    continue
                for state, expected in [('Down', value), ('Standing', [0, 0])]:
                    second = tick(1, next_stream=True)
                    for _ in range(60):
                        time.sleep(.022)
                        first, second = tick(0, ms=25), tick(1, ms=25)
                        other = first['others'][0]
                        if (other['state'] == second['state'] == state
                                and second['position'][2] == 0 and other['position'][2] == 0):
                            break
                    else:
                        self.fail((state, second['state'], other['state'], second['statuses']))
                    for actor in (other, second):
                        self.assertEqual('[freeze]' in actor['statuses'], state == 'Down')
                    for view in (first, second):
                        self.assertEqual(view['pvp']['protection'][victim], expected)
                return
            self.fail(net.hits)

        self.play_clients(False, skills=(20,), exercise=replay, network=net,
                          guest_fixture=(program, commands))

    def test_bleeding(self):
        """仅受击端用测试程序请求出血，另一端为正式客户端，按状态通知和实际时钟观察图层。"""
        from test_active_status_party import build_test_program
        program = build_test_program()
        commands = [dict(type='fixture_status', id=11, remove=remove) for remove in (False, False, True)]
        path = 'common/activestatus/animation/bleeding.ani'

        def replay(tick, first, second):
            """分别核对刚附加、重复跳血、自然终止与主动清除。"""
            initial = second['hp']
            for step in range(3):
                second = tick(1, next_stream=True)
                for _ in range(12):
                    time.sleep(.03)
                    first, second = tick(0), tick(1)
                    other = first['others'][0]
                    if ('[bleeding]' in other['statuses']) == (step != 2):
                        break
                for actor in [second, other]:
                    self.assertEqual('[bleeding]' in actor['statuses'], step != 2)
                    self.assertEqual(actor['status_layers'].count(path), int(step != 2))
                if step != 0:
                    continue
                duration = second['statuses']['[bleeding]'][0]['duration']
                for _ in range(duration // 100 + 15):
                    first, second = tick(0, ms=100), tick(1, ms=100)
                    for actor in [second, first['others'][0]]:
                        self.assertEqual(actor['status_layers'].count(path), int('[bleeding]' in actor['statuses']))
                    time.sleep(.012)
                self.assertGreater(second['hp'], 0)
                self.assertLess(second['hp'], initial)
                for actor in [second, first['others'][0]]:
                    self.assertNotIn('[bleeding]', actor['statuses'])
                    self.assertNotIn(path, actor['status_layers'])
                self.assertEqual(first['others'][0]['hp'], second['hp'])

        self.play_clients(False, skills=(31,), exercise=replay, guest_fixture=(program, commands))


if __name__ == '__main__':
    unittest.main()
