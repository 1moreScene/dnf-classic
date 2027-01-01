"""使用独立频道协议和真实 Rust 客户端复核队伍的战斗及结算。"""
from contextlib import closing, contextmanager, nullcontext
import json
import math
import os
import mysql_database
import struct
import subprocess
import unittest
import time

import test_party as party
import test_entry_review as entry
import test_dungeon_battle as battle
import test_characters as characters
from viewport import INSET, SIZE


class GateFollower:
    """洛兰回放只在队长亮出方向气泡后，用另一台客户端的方向键走向同一扇门。"""

    def __init__(self):
        """路径只在当前地图当前方向内复用。"""
        self.rows = []
        self.target = None
        self.path = []

    def step(self, client_index, ms):
        """按本人脚底位置寻路，进门后松键，切图立即放开上一房的输入。"""
        event = dict(ms=ms, keys=dict.fromkeys(('ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown'), False))
        if not self.rows:
            return event
        row, host = self.rows[client_index], self.rows[0]
        if row['battle']['clear']:
            return event
        if row['phase'] == 'Ready' and row['battle']['open'] and row['battle']['locked']:
            # 三人还在返回门会保持 54F515，此时先往房间内部走。
            x, y = row['position'][:2]
            gate = min((g for g in row['gates'] if g['destination'] is not None),
                       key=lambda g: math.dist(g['position'], (x, y)), default=None)
            if gate:
                inward = {'Up': 'Down', 'Down': 'Up', 'Left': 'Right', 'Right': 'Left'}
                event['keys']['Arrow' + inward[gate['direction']]] = True
            return event
        direction = host['battle']['gate_directions'][host['local_seat']]
        if (not direction or row['phase'] != 'Ready' or host['phase'] != 'Ready'
                or row['start']['position'] != host['start']['position']):
            self.target = None
            return event
        if row['battle']['gate_directions'][row['local_seat']] == direction:
            return event
        gate = next(g for g in row['gates'] if g['direction'] == direction)
        x, y = gate['position']
        goal = x + {'Right': -50, 'Left': 50}.get(direction, 0), y
        pos = row['position'][:2]
        if self.target != goal:
            if not row.get('passable'):
                event['passable'] = True
                return event
            self.path = battle.route(row['passable'], pos, goal)
            self.target = goal
        while self.path and math.dist(self.path[-1], pos) <= 10:
            self.path.pop()
        tx, ty = self.path[-1] if self.path else goal
        for key in battle.walk(tx - pos[0], ty - pos[1]) or ['Arrow' + direction]:
            event['keys'][key] = True
        return event


class NativeRoomTransition(unittest.TestCase):
    """隔离执行同版本换房分支，外部时钟用回放值代替。"""

    def test_wait_for_loading(self):
        """旧房淡出后状态二保持黑场，通知 30 写入状态三才反向插值。"""
        m = party.DungeonMachine()
        m.write_i(0x108c6f0, m.vector)
        for age, alpha in [(0, 0), (125, 127), (250, 255)]:
            m.fixed_clock(age)
            m.run(0xb18cab, 0xb18cde)
            self.assertEqual(m.read_i(m.vector + 0x195c), alpha)
        m.write_i(m.owner + 0x18, 2)
        m.fixed_clock(2000)
        m.run(0xb18bda, 0xb18ec7)
        self.assertEqual(m.read_i(m.vector + 0x195c), 255)
        m.run(0xb18f2b, 0xb18f32)
        self.assertEqual(m.read_i(m.owner + 0x18), 3)
        for age, alpha in [(0, 255), (125, 127), (250, 0)]:
            m.fixed_clock(age)
            m.run(0xb18bda, 0xb18d22)
            self.assertEqual(m.read_i(m.vector + 0x195c), alpha)


class PartyCombat(unittest.TestCase):
    """所有账户使用随机端口与隔离数据库，各自拥有一条频道连接。"""
    setUp = party.PartyTests.setUp
    start = party.PartyTests.start
    stop = party.PartyTests.stop
    tearDown = party.PartyTests.tearDown
    peer = party.PartyTests.peer
    select = party.PartyTests.select
    player = party.PartyTests.player
    command = party.PartyTests.command
    read = party.PartyTests.read
    invite = party.PartyTests.invite
    update = party.PartyTests.update
    gate = party.PartyTests.gate
    loading = party.PartyTests.loading
    clients_at_gate = entry.EntryReview.clients_at_gate

    def ready(self, users, masks):
        """同一房间必须全员加载完成。"""
        for p, mask in zip(users, masks, strict=True):
            p.send(40, mask)
        for p in users:
            self.assertEqual(p.receive(), (0, 30, b''))

    def progress(self):
        """只从本次测试的持久化表读取，不将游戏内显示作为入账证据。"""
        with closing(mysql_database.Session(self.root / 'characters.json')) as db:
            return db.execute('SELECT experience,gold FROM character_progress ORDER BY character_id').fetchall()

    def test_transition_during_intro(self):
        """队员完成首次加载后停在插图时间零，队长清房过门，队员仍需确认第二张地图。"""
        host = self.player('过门甲')
        account = self.player('过门乙', False)
        self.gate(host)
        script = party.gate_events()[:-6] + [
            dict(type='wait_status', invitation=True), dict(type='click', control='party-yes'),
            dict(type='wait_server'), dict(type='wait_status', room=True),
            dict(type='tick', milliseconds=1000), dict(type='wait_server'),
            dict(type='stream_inputs')]
        path = self.root / 'delayed-intro.json'
        path.write_text(json.dumps(script), encoding='utf8')
        host.sock.settimeout(25)
        with subprocess.Popen([str(characters.CLIENT), '--characters', '--account', account,
                '--server', '%s:%d' % self.address, '--events', str(path), '--inspect'],
                cwd=characters.ROOT, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                env=dict(os.environ, DNF_PASSWORD=characters.FIXTURE_PASSWORD),
                text=True, encoding='utf8') as guest:
            try:
                while True:
                    actor, town, area = struct.unpack_from('<HBB', self.read(host, 23))
                    if actor != host.actor and (town, area) == (1, 2):
                        break
                self.command(host, 10, struct.pack('<HBI', actor, 0, 7))
                self.read(host, 8)
                self.read(host, 11)
                self.read(host, 9)
                self.command(host, 15)
                self.read(host, 26)
                self.read(host, 27)
                self.command(host, 16, struct.pack('<HBB', 1, 0, 0))
                self.read(host, 28)
                room = self.read(host, 29)
                mask = party.DungeonMachine().loading(*party.loading_data(self.root, '过门甲'), mask=0x5566)
                host.send(40, mask)
                self.read(host, 30)
                for row in struct.iter_unpack('<HBHHBBBB', room[11:11+11*room[10]]):
                    host.send(42, struct.pack('<HH25x', row[2], host.actor))
                    self.read(host, 38)
                    self.read(host, 37)
                dest, x, y = (0, 48, 233) if room[0] else (1, 1070, 216)
                host.send(48, struct.pack('<BBII28x', dest, 0, x, y))
                next_room = self.read(host, 29)
                # 主动轮询网络但不推进插图，避免等待真实机器的渲染速度。
                def tick(ms=0, **options):
                    """只推进队员的真实客户端，队长暂不发送 40。"""
                    guest.stdin.write(json.dumps(dict(ms=ms, **options)) + '\n')
                    guest.stdin.flush()
                    line = guest.stdout.readline()
                    if not line:
                        self.fail(guest.stderr.read()[-1000:])
                    return json.loads(line)

                for _ in range(100):
                    state = tick()
                    if state['phase'] == 'AwaitingFinish':
                        break
                    time.sleep(.01)
                else:
                    self.fail('队员未提交第二次加载')
                self.assertEqual(state['start']['position'], list(next_room[:2]))
                image = self.root / 'room-wait.png'
                held = tick(2000, keys={'ArrowRight': True, 'KeyX': True}, screenshot=str(image))
                self.assertEqual(held['phase'], 'AwaitingFinish')
                self.assertEqual(held['position'], state['position'])
                self.assertEqual(held['screen_fade'], 255)
                # 公共绘制器在 MonoLayer 之后画手形光标，位置来自点击 party-yes。
                width, height, pixels = characters.png(image)
                self.assertEqual((width, height), SIZE)
                for y, row in enumerate(pixels):
                    if 280 <= y < 312:
                        row = row[:(INSET + 289) * 3] + row[(INSET + 321) * 3:]
                    self.assertFalse(any(row), y)
                host.send(40, mask)
                self.read(host, 30)
                for _ in range(100):
                    state = tick()
                    if state['phase'] == 'Ready':
                        break
                    time.sleep(.01)
                self.assertEqual(state['phase'], 'Ready')
                self.assertEqual(state['screen_fade'], 255)
                self.assertEqual(tick(125)['screen_fade'], 127)
                self.assertEqual(tick(125)['screen_fade'], 0)
                output, error = guest.communicate('null\n', timeout=10)
                self.assertEqual(guest.returncode, 0, error)
                self.assertEqual(json.loads(output)['flow']['page'], 'dungeon')
            finally:
                if guest.poll() is None:
                    guest.kill()

    def test_dead_and_transfer(self):
        """队长离开留下首席空位，死亡角色不分享此后击杀经验，分母仍是在线人数。"""
        users, masks = self.loading(4)
        self.ready(users, masks)
        first, second, third, fourth = users
        rows = list(struct.iter_unpack('<HBHHBBBB', self.first_map[1][11:11+11*self.first_map[1][10]]))
        first.close()
        self.update(users[1:], 2, party.seats(1, None, second, third, fourth))
        for p in users[1:]:
            self.assertEqual(self.read(p, 26), bytes([1]))
        fourth.send(43, bytes(4))
        for p in users[1:]:
            self.assertEqual(self.read(p, 32), struct.pack('<HB', fourth.actor, 0))
        uid = rows[0][2]
        third.send(42, struct.pack('<HH25x', uid, third.actor))
        second.send(42, struct.pack('<HH25x', uid, third.actor))
        for p in users[1:]:
            self.assertEqual(self.read(p, 38)[:2], struct.pack('<H', uid))
        for p in [second, third]:
            self.assertEqual(struct.unpack_from('<BII', self.read(p, 37)), (1, 10, 5))
        fourth.send(46, bytes(16))
        self.assertEqual(fourth.receive(), (1, 46, b'\0\x15'))
        self.assertEqual([row[0] for row in self.progress()], [0, 10, 10, 0])
        # 离线前的最后一击可由新控制者补报。已经死亡、离开的成员均不获得这份经验。
        uid = rows[1][2]
        second.send(42, struct.pack('<HH25x', uid, first.actor))
        for p in users[1:]:
            self.assertEqual(self.read(p, 38)[:2], struct.pack('<H', uid))
        for p in [second, third]:
            self.assertEqual(struct.unpack_from('<BII', self.read(p, 37)), (1, 20, 5))
        self.assertEqual([row[0] for row in self.progress()], [0, 20, 20, 0])

    def assign(self, host, uid, actor, domain=0x211, accepted=True):
        """用原指令生成带 CRC 的 06，跨 TLS 写入边界分片，拒绝时用下一条命令确认处理次序。"""
        from reference_nudp_exe import OriginalNudp
        if not hasattr(self, 'original'):
            self.original = OriginalNudp()
        packet = self.original.message(2, 6, struct.pack('<HHH', domain, uid, actor))
        host.sock.sendall(packet[:3])
        host.sock.sendall(packet[3:])
        if accepted:
            self.assertEqual(host.exact(len(packet)), packet)
        else:
            self.barrier(host)

    def barrier(self, p):
        """空地面物品查询作为同连接顺序屏障，之前的错误报告不得产生通知。"""
        p.send(46, bytes(16))
        self.assertEqual(p.receive(), (1, 46, b'\0\x15'))

    def test_equipment_apc_credit(self):
        """佩戴 26116 的队员召唤，地图目标由队长结算。无声明、错误来源和重复报告均不发经验。"""
        from reference_nudp_exe import OriginalNudp
        users, masks = self.loading(2, summon_title=26116)
        self.ready(users, masks)
        host, guest = users
        uid = struct.unpack_from('<H', self.first_map[1], 14)[0]
        apc = 0x4321
        cmd = struct.pack('<HH25x', uid, apc)
        original = OriginalNudp()

        def register(peer, source, index):
            """按 4F8420 的直接角色分支写入原包，并把包头拆成两次写入。"""
            data = struct.pack('<HHBHhhhBBHH3xhBBBBi', index, 0, 55, apc, 280, 180, 0, 1, 0,
                               0x111, source.actor, 120, 1, 1, 2, 0, 30000)
            packet = original.message(2, 0x2e, data)
            peer.sock.sendall(packet[:3])
            peer.sock.sendall(packet[3:])
            self.barrier(peer)

        for p, owner, index in ((host, host, 20405), (guest, host, 20405), (guest, guest, 20406)):
            register(p, owner, index)
            host.send(42, cmd)
            self.barrier(host)
        register(guest, guest, 20405)
        guest.send(42, cmd)
        self.barrier(guest)
        self.assertEqual([xp for xp, _ in self.progress()], [0, 0])
        host.send(42, cmd)
        for p in users:
            self.assertEqual(self.read(p, 38)[:2], struct.pack('<H', uid))
            # 55 级队员击杀洛兰低级怪物的经验被等级差修正至零，频道只向有收益者发送 37。
            if p is host:
                self.read(p, 37)
            else:
                self.barrier(p)
        before = self.progress()
        self.assertGreater(before[0][0], 0)
        self.assertEqual(before[1][0], 0)
        host.send(42, cmd)
        self.barrier(host)
        self.assertEqual(self.progress(), before)

    def test_monster_confuse_credit(self):
        """混乱互击保留 42 的 FFFF。无贡献、来源不符、非控制席或重复命令均不能结算。"""
        users, masks = self.loading(2)
        self.ready(users, masks)
        host, guest = users
        rows = list(struct.iter_unpack('<HBHHBBBB', self.first_map[1][11:11+11*self.first_map[1][10]]))
        uid, source = rows[0][2], rows[1][2]

        def report(net, other, damage, count):
            """50BC70 写两项标识、有符号累计伤害和次数低字。"""
            return struct.pack('<HH16xBHHIH8x', uid, 65535, 1, net, other, damage, count)

        cmd = report(0x211, source, 1000, 2)
        self.assign(host, uid, guest.actor)
        host.send(42, cmd)
        self.barrier(host)
        guest.send(42, struct.pack('<HH25x', uid, 65535))
        for bad in ((0x211, uid, 1, 1), (0x211, 65535, 1, 1), (0xf000, source, 1, 1),
                    (0x211, source, 0, 1), (0x211, source, 1, 0), (0x211, source, 0xffffffff, 1)):
            guest.send(42, report(*bad))
        self.barrier(guest)
        self.assertEqual([xp for xp, _ in self.progress()], [0, 0])
        guest.send(42, cmd)
        for user in users:
            self.assertEqual(self.read(user, 38)[:2], struct.pack('<H', uid))
            self.assertGreater(struct.unpack_from('<I', self.read(user, 37), 1)[0], 0)
        after = self.progress()
        guest.send(42, cmd)
        self.barrier(guest)
        self.assertEqual(self.progress(), after)

    def test_unowned_monster_death(self):
        """洛兰用 06 换主，空贡献的 42 只接受当前控制席，只结算一次。此处单独验证频道协议。"""
        users, masks = self.loading(2)
        self.ready(users, masks)
        host, guest = users
        room = self.first_map[1]
        index = struct.unpack_from('<H', room, 8)[0]
        _, row, uid = struct.unpack_from('<HBH', room, 11)
        self.assertEqual(row, 0)
        # 同版 3、4 号 MAP 的第一行怪物原始位置。客户端判交另用消化液与吊灯验证。
        x, y = {3: (436, 168), 4: (372, 184)}[index]
        cmd = struct.pack('<HH16xBHH4x', uid, 65535, 0, x, y)
        self.assign(host, uid, guest.actor)
        host.send(42, cmd)
        self.barrier(host)
        guest.send(42, struct.pack('<HH16xBHH4x', uid, 65535, 0, x, 65535))
        self.barrier(guest)
        self.assertEqual([xp for xp, _ in self.progress()], [0, 0])
        guest.send(42, cmd)
        for user in users:
            self.assertEqual(self.read(user, 38)[:2], struct.pack('<H', uid))
            self.assertGreater(struct.unpack_from('<I', self.read(user, 37), 1)[0], 0)
        after = self.progress()
        guest.send(42, cmd)
        self.barrier(guest)
        self.assertEqual(self.progress(), after)

    def test_master_authorization(self):
        """同 UID 的召唤域、旧控制者、未入席角色和非房主都不能取得地图结算权。"""
        users, masks = self.loading(3)
        self.ready(users, masks)
        host, other, owner = users
        uid = struct.unpack_from('<H', self.first_map[1], 14)[0]
        cmd = struct.pack('<HH25x', uid, host.actor)
        self.assign(other, uid, other.actor, accepted=False)
        self.assign(host, uid, 65535, accepted=False)
        self.assign(host, 65535, other.actor, accepted=False)
        self.assign(host, uid, other.actor, domain=0xf001)
        other.send(42, cmd)
        self.barrier(other)
        self.assign(host, uid, owner.actor)
        host.send(42, cmd)
        self.barrier(host)
        self.assertEqual([e for e,_ in self.progress()], [0,0,0])
        owner.send(42, cmd)
        for p in users:
            self.assertEqual(self.read(p, 38)[:2], struct.pack('<H', uid))
            self.assertGreater(struct.unpack_from('<I', self.read(p, 37), 1)[0], 0)
        self.assign(host, uid, host.actor, accepted=False)
        owner.send(42, cmd)
        self.barrier(owner)

    def test_four_rewards(self):
        """第四席独立报告领主，队长决定评分。四人共享评级，各自领取免费牌一次。"""
        self.four_rewards()

    def test_party_avatar_and_pickup(self):
        """仅第二席穿戴装扮。遇到金币由第四席拾取，再以实际余额计算下一房加载值。"""
        self.four_rewards(avatar_seat=1)

    def test_result_disconnect(self):
        """评分和发牌各有一人掉线，剩下两人均应收到放行并按原席位自动领牌。"""
        self.four_rewards(disconnect=True)

    def party_gold(self, users, masks, uid, amount):
        """核对四份公开分配、各自的私有余额和重复拾取拒绝。"""
        picker = users[-1]
        before = self.progress()
        request = struct.pack('<H14x', uid)
        self.command(picker, 46, request)
        share, remainder = divmod(amount, len(users))
        values = [share] * len(users)
        values[-1] += remainder
        distribution = struct.pack('<HH', uid, picker.actor)
        distribution += b''.join(struct.pack('<BIB', 1, n, 0) for n in values) + bytes(4)
        machine = party.DungeonMachine()
        for seat, p in enumerate(users):
            self.assertEqual(self.read(p, 39), distribution)
            balance = before[seat][1] + values[seat]
            self.assertEqual(struct.unpack_from('<BHHII', self.read(p, 14)), (0, 1, 0, 0, balance))
            currency, skills = party.loading_data(self.root, '同图' + '甲乙丙丁'[seat])
            self.assertEqual(currency[0], balance)
            masks[seat] = machine.loading(currency, skills, mask=0x5566)
        self.command(picker, 46, request, b'\0\x15')

    def four_rewards(self, avatar_seat=None, disconnect=False):
        """用同一套原版通知顺序核对普通组队结算和带装扮的分项。"""
        users, masks = self.loading(4, avatar_seat=avatar_seat)
        self.ready(users, masks)
        leader = users[0]
        info, room = self.first_map
        original = self.progress()
        boss = tuple(info[4:6])
        steps = ([(0, 0)] if room[0] else []) + [(0, 1), (0, 2)] + ([boss] if boss[0] else [])
        count = expected = 0
        while True:
            rows = list(struct.iter_unpack('<HBHHBBBB', room[11:11+11*room[10]]))
            for _, _, uid, _, level, kind, *_ in rows:
                self.assertEqual(level, 1)
                cmd = struct.pack('<HH25x', uid, users[count % len(users)].actor)
                # 必须先收到第四席上报的确认，再允许队长补交重复包，避免跨连接竞速掩盖权限错误。
                self.assign(leader, uid, users[3].actor)
                users[3].send(42, cmd)
                count += 1
                gain = int(30 / 2 * 2.5 * [1, 2, 2, 4][kind]) // 4
                expected += gain
                for p in users:
                    died = self.read(p, 38)
                    self.assertEqual(died[:2], struct.pack('<H', uid))
                    self.assertEqual(struct.unpack_from('<BII', self.read(p, 37)),
                                     (1, expected, gain - int(gain / 2.5)))
                if avatar_seat is not None:
                    for i in range(died[2]):
                        drop, item, amount = struct.unpack_from('<HII', died, 3 + 17 * i)
                        if item == 0:
                            self.party_gold(users, masks, drop, amount)
                            original = self.progress()
                leader.send(42, cmd)
            if tuple(room[:2]) == boss:
                break
            dest = steps.pop(0)
            # 队长可留在门外，非队长不能代替他发起换房。
            request = struct.pack('<BBII28x', *dest, 400, 200)
            users[1].send(48, request)
            self.assertEqual(users[1].receive(), (1, 48, b'\0\x13'))
            leader.send(48, request)
            maps = [self.read(p, 29) for p in users]
            self.assertEqual(len(set(maps)), 1)
            room = maps[0]
            self.ready(users, masks)
        boss_uid = next(row[2] for row in rows if row[5] == 3)
        reporter = users[3]
        leader.send(127, struct.pack('<HH', leader.actor, boss_uid) + masks[0][4:])
        self.barrier(leader)
        reporter.send(127, struct.pack('<HH', leader.actor, boss_uid) + masks[3][4:])
        reporter.send(46, bytes(16))
        self.assertEqual(reporter.receive(), (1, 46, b'\0\x15'))
        reporter.send(127, struct.pack('<HH', reporter.actor, boss_uid) + masks[3][4:])
        for p in users:
            self.assertEqual(self.read(p, 127), struct.pack('<BBH', 1, 1, boss_uid))
            self.assertEqual(self.read(p, 31), b'')
            # 普通组队首次通关后紧跟 221，确认所有席位看到同一深渊进度。
            value, = struct.unpack('<I',self.read(p,221))
            if p is leader:
                hell_progress=value
            self.assertEqual(value,hell_progress)
        users[2].send(49, bytes(28))
        users[2].send(46, bytes(16))
        self.assertEqual(users[2].receive(), (1, 46, b'\0\x15'))
        leader.send(49, struct.pack('<16xHH8x', 70, 70))
        base = int(count * 15 * 2.5) // 4
        extra, channel = int(base * .3), int(base * .1)
        avatar = max(1, base * 5 // 100) if avatar_seat is not None else 0
        total = expected + base + extra + channel + avatar
        rewards = []
        for p in users:
            result = self.read(p, 34)
            self.assertEqual((result[0], result[6]), (99, 100))
            self.assertEqual(struct.unpack_from('<I', self.read(p, 37), 1)[0], total)
            self.assertEqual(self.read(p, 5), struct.pack('<HHB', 1, 1, 1))
            reward = self.read(p, 35)
            self.assertEqual(struct.unpack_from('<III', reward, 1), (base, extra, base-int(base/2.5)))
            self.assertEqual(struct.unpack_from('<I', reward, 13)[0], avatar)
            self.assertEqual(struct.unpack_from('<III', reward, 34), (channel, 0, 0))
            offset = 47
            cards = []
            for _ in range(4):
                quantity, item, coins = struct.unpack_from('<BII', reward, offset)
                self.assertIn(quantity, (1, 2))
                self.assertEqual(item, 0)
                cards.append((quantity, coins))
                offset += 1 + 8 * quantity
            self.assertEqual(len(reward), offset + 16)
            rewards.append(reward)
            p.send(49, bytes(28))
        self.assertEqual(len(set(rewards)), 1)
        for opcode, body in [(72, b'\1'), (73, struct.pack('<B4H', 1, 1, 1, 1, 1))]:
            for p in users[:-1]:
                p.send(opcode)
                p.send(opcode)
                p.send(73 if opcode == 72 else 74, b'' if opcode == 72 else bytes(2))
                self.barrier(p)
            if disconnect:
                users[-1].close()
                users = users[:-1]
                self.update(users, 2, party.seats(0, *users))
                if opcode == 73:
                    body = struct.pack('<B4H', 1, 1, 1, 65535, 65535)
            else:
                users[-1].send(opcode)
            for p in users:
                self.assertEqual(self.read(p, opcode, 1), body)
                if disconnect:
                    # 离线角色的频道注销通知排在本局队伍更新和解除等待之后。
                    self.read(p, 6)
        if disconnect:
            for seat, p in enumerate(users):
                p.sock.settimeout(8)
                frames = [p.receive() for _ in range(2 + cards[seat][0])]
                tables = [body for kind, op, body in frames if (kind, op) == (1, 74)]
                self.assertEqual(len(tables), 2)
                self.assertEqual(tables[-1][1::3], bytes([0, 1, 255, 255]))
            return
        for seat, p in enumerate(users):
            cmd = bytes([0, seat])
            p.send(74, cmd)
            table = b'\1'+b''.join(bytes([s if s<=seat else 255,255,0]) for s in range(4))
            for other in users:
                self.assertEqual(other.receive(), (1, 74, table))
            for _ in range(cards[seat][0]):
                self.assertEqual(p.receive()[:2], (0,14))
            p.send(74, cmd)
            self.assertEqual(p.receive(), (1,74,table))
        for i, (exp, gold) in enumerate(self.progress()):
            self.assertEqual(exp, total)
            self.assertEqual(gold-original[i][1], cards[i][1])
        # 队员不能替队长确认，悬停只同步候选项。队长确认后每个人回到原门点。
        time.sleep(4.1)
        users[2].send(75, bytes([1, 2]))
        leader.send(75, bytes([2, 1]))
        for p in users:
            self.assertEqual(p.receive(), (1, 75, bytes([1, 2, 1])))
        leader.send(75, bytes([1, 2]))
        for p in users:
            self.assertEqual(p.receive(), (1, 75, bytes([1, 1, 2])))
            self.read(p, 23)
            self.read(p, 24)

    def test_rollback(self):
        """第二个成员入账出错时第一份经验也回滚，继任队长仍可确认原 UID。"""
        users, masks = self.loading(2)
        self.ready(users, masks)
        leader, guest = users
        uid = struct.unpack_from('<H', self.first_map[1], 14)[0]
        with closing(mysql_database.Session(self.root / 'characters.json')) as db:
            mysql_database.ddl(self.root/'characters.json',
                               "CREATE TRIGGER reject_second BEFORE UPDATE ON character_progress FOR EACH ROW "
                               "BEGIN IF OLD.character_id=(SELECT MAX(character_id) FROM characters) "
                               "AND NEW.experience<>OLD.experience THEN SIGNAL SQLSTATE '45000' "
                               "SET MESSAGE_TEXT='test rollback'; END IF; END")
            db.commit()
            leader.send(42, struct.pack('<HH25x', uid, leader.actor))
            self.update([guest], 2, party.seats(1, None, guest))
            self.assertEqual(self.read(guest, 26), bytes([1]))
            self.assertEqual([p[0] for p in self.progress()], [0, 0])
            mysql_database.ddl(self.root/'characters.json', 'DROP TRIGGER reject_second')
            db.commit()
        guest.send(42, struct.pack('<HH25x', uid, guest.actor))
        self.assertEqual(self.read(guest, 38)[:2], struct.pack('<H', uid))
        self.assertEqual(struct.unpack_from('<BII', self.read(guest, 37)), (1, 15, 0))
        self.assertEqual([p[0] for p in self.progress()], [0, 15])

    def test_clients(self):
        """队员单独清第一房，队长单独清其余房间，全程只操作键盘，两个客户端都要收到奖励。"""
        self.duo(False)

    def test_projectile(self):
        """神枪手下射命中后让队长接手，射击对象必须在队长端命中、回收并且通关。"""
        self.duo(True)

    def test_host_leave(self):
        """在同房已有两名控制者时断开房主，第二席接管余下对象并独立过图结算。"""
        self.duo(False, leave=True)

    @contextmanager
    def streams(self, accounts, host, guest, *, isolate_config=False, touch_pad=False):
        """为每个独立进程安装同样的进图、加载、键盘输入和进程清理步骤。"""
        sync = dict(type='wait_server')
        host += [dict(type='click', control='worldmap-start'), sync]
        clients, logs = [], []
        paths = [self.root / f'party-{i}.log' for i in range(len(accounts))]
        try:
            for i in range(len(accounts)):
                actions = list(host if i == 0 else guest)
                actions += [dict(type='wait_status', room=True), dict(type='tick', milliseconds=1000),
                            sync, dict(type='tick', milliseconds=2400), dict(type='stream_inputs')]
                path = self.root / f'party-{i}.json'
                path.write_text(json.dumps(actions), encoding='utf8')
                logs.append(paths[i].open('w', encoding='utf8'))
                env = dict(os.environ, DNF_PASSWORD=characters.FIXTURE_PASSWORD)
                if isolate_config:
                    folder = self.root / f'party-config-{i}'
                    folder.mkdir()
                    env['DNF_CONFIG_DIR'] = str(folder)
                # 与 test_touch_party 共用正式移动端输入和 HUD，默认回放沿用键盘。
                controls = ['--touch-pad'] if touch_pad else []
                clients.append(subprocess.Popen([str(characters.CLIENT), '--characters', *controls, '--account', accounts[i],
                        '--server', '%s:%d' % self.address, '--events', str(path), '--inspect'],
                        cwd=characters.ROOT, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=logs[i],
                        env=env, text=True, encoding='utf8'))
            yield clients
        finally:
            for client in clients:
                if client.poll() is None:
                    client.kill()
                client.wait(timeout=10)
                client.stdin.close()
                client.stdout.close()
            for path, log in zip(paths,logs):
                log.close()
                if path.stat().st_size:
                    print(path.read_text('utf8')[-750:])

    def test_monster_gauge(self):
        """四端实际加载洛兰。首席出手，各端同步血量，只有本地攻击者切换目标。"""
        accounts, host, guest = self.clients_at_gate(size=4)
        with self.streams(accounts, host, guest) as clients:
            seen = set()
            reactions = []

            def observe(event):
                """通过同一组键盘输入控制首席，同时读取四个独立客户端的真实对象。"""
                for seat, client in enumerate(clients):
                    request = event if seat == 0 else dict(ms=event['ms'], keys={})
                    client.stdin.write(json.dumps(request)+'\n')
                    client.stdin.flush()
                states = [json.loads(p.stdout.readline()) for p in clients]
                for seat, state in enumerate(states):
                    if state['phase'] != 'Ready':
                        continue
                    group = state['battle']
                    if seat:
                        self.assertIsNone(group['gauge'])
                    for m in group['monsters']:
                        if m['index'] == 1 and m['kind'] == 0:
                            self.assertEqual((m['level'], m['max_hp']), (1, 44))
                            if 0 < m['hp'] < m['max_hp']:
                                seen.add((seat, m['uid'], m['hp']))
                time.sleep(.005)
                self.last_gauge = states[0]['battle']['gauge']
                if self.last_gauge:
                    identity = self.last_gauge['identity']
                    reactions.append([next((m for m in state['battle']['monsters']
                                            if m['identity'] == identity), None) for state in states])
                return states[0]

            try:
                battle.DungeonBattle.fight(self, clients[0], 'hp-party', observe, recovery_only=True)
            finally:
                path = characters.ROOT / 'artifacts/dungeon/monster-recovery-four.json'
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(json.dumps(reactions), 'utf8')
            hit_states = set()
            for seat in range(4):
                actions = [row[seat]['state'] for row in reactions if row[seat]]
                first = next((i for i, s in enumerate(actions) if s.startswith('Knockback(')), None)
                self.assertIsNotNone(first, (seat, actions))
                hit_states.add(actions[first])
                self.assertTrue(any(s.startswith('Attack(') or s == 'Moving' for s in actions[first + 1:]),
                                (seat, actions))
            self.assertEqual(len(hit_states), 1)
            self.assertIsNotNone(self.last_gauge)
            self.assertGreater(self.last_gauge['hp'], 0)
            self.assertTrue(all((seat, self.last_gauge['identity'][1], self.last_gauge['hp']) in seen
                                for seat in range(4)), (self.last_gauge, seen))

    def test_mixed_level_result(self):
        """满级队长穿戴装扮，全队显示各自加成，只有队员获得经验。两人从发牌到 EPLP 同步。"""
        self.mixed_result(False)

    def test_all_cards_selected(self):
        """两端先后选完两排，最后一份归属应答起第 500 毫秒同时开放操作。"""
        self.mixed_result(True)

    def mixed_result(self, select):
        """同一组宽屏客户端分别验证全选和等待超时两条路径。"""
        accounts, host, guest = self.clients_at_gate()
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute("UPDATE characters SET level=60 WHERE name='折返甲'")
            db.execute("INSERT INTO character_items(character_id,space,slot,item_id) "
                       "SELECT character_id,3,0,39000 FROM characters WHERE name='折返甲'")
            db.execute("INSERT INTO character_progress(character_id,gold) SELECT character_id,100000 FROM characters "
                       "ON DUPLICATE KEY UPDATE gold=100000")
            db.execute("UPDATE character_progress SET experience=211790101,skill_points=3481,sp_awarded_level=60 "
                       "WHERE character_id=(SELECT character_id FROM characters WHERE name='折返甲')")
        with self.streams(accounts, host, guest) as clients:
            transitions = [[], []]
            follower = GateFollower()

            class Reward(Exception):
                """两人均已进入结算。"""

            def step(event, guest_ms=None, guest_input=None):
                """相同帧长驱动两端，也可单独让队员延迟完成当前阶段。"""
                events = [event, guest_input or follower.step(1, event['ms'] if guest_ms is None else guest_ms)]
                for client, action in zip(clients, events):
                    client.stdin.write(json.dumps(action) + '\n')
                    client.stdin.flush()
                rows = [json.loads(client.stdout.readline()) for client in clients]
                follower.rows = rows
                time.sleep(.005)
                return rows

            def drive(event):
                """队长独立战斗，清场后队员从自己的位置走到同一门。"""
                rows = step(event)
                for trace, row in zip(transitions, rows):
                    trace.append((tuple(row['start']['position']), row['screen_fade'], row['phase']))
                if all(r['battle']['reward'] for r in rows):
                    for row in rows:
                        b = row['battle']
                        self.assertGreater(b['reward'][0], 0)
                        self.assertEqual(b['avatar_exp'], max(1, b['reward'][0] * 5 // 100))
                        self.assertGreater(b['channel_exp'], 0)
                    with closing(mysql_database.Session(self.root / 'characters.json')) as db:
                        progress = db.execute("SELECT experience,skill_points FROM character_progress "
                                              "JOIN characters USING(character_id) ORDER BY character_id").fetchall()
                    self.assertEqual(progress[0], (211790101, 3481))
                    self.assertGreater(progress[1][0], rows[1]['battle']['reward'][0])
                    raise Reward()
                return rows[0]

            def stages(ms, guest_ms=None):
                """读取两个正式客户端当前实际绘制的阶段。"""
                return [r['battle']['result_stage'] for r in step(dict(ms=ms), guest_ms)]

            with self.assertRaises(Reward):
                battle.DungeonBattle.fight(self, clients[0], 'mixed', drive)
            for trace in transitions:
                changes = [i for i in range(1, len(trace)) if trace[i][0] != trace[i-1][0]]
                self.assertTrue(changes)
                self.assertTrue(all(fade == 255 for _, fade, phase in trace if phase == 'AwaitingFinish'))
                for i in changes:
                    self.assertTrue(0 < trace[i-1][1] < 255)
                    self.assertEqual(trace[i][1:], (255, 'AwaitingFinish'))
            # 队长即使一次走完整个结算时长，也不能跳过队员的经验滚动或发牌动画。
            self.assertEqual(stages(31000, 11000), ['experience'] * 2)
            self.assertEqual(stages(0, 20000), ['experience'] * 2)
            for expected in ('deal', 'cards', 'revealed'):
                for _ in range(100):
                    current = stages(0)
                    if current == [expected] * 2:
                        break
                self.assertEqual(current, [expected] * 2)
                if expected == 'deal':
                    self.assertEqual(stages(10000, 0), ['deal'] * 2)
                    self.assertEqual(stages(0, 10000), ['deal'] * 2)
                elif expected == 'cards' and select:
                    for seat, x in enumerate((80, 240)):
                        for y in (150, 390):
                            clicks = [dict(ms=16), dict(ms=16)]
                            clicks[seat]['click'] = [x, y]
                            step(clicks[0], guest_input=clicks[1])
                        for _ in range(100):
                            states = [r['battle'] for r in step(dict(ms=0))]
                            if all(b['owners'] and b['owners'][seat] == b['paid_owners'][seat] == seat
                                   for b in states):
                                break
                        else:
                            self.fail([(b['owners'], b['paid_owners']) for b in states])
                        if not seat:
                            self.assertEqual(stages(600), ['revealed', 'cards'])
                            self.assertTrue(all(b['chest']['complete'] is None for b in states))
                    for b in states:
                        self.assertEqual(b['result_ms'], b['chest']['complete'])
                        self.assertLess(b['result_ms'] - b['chest']['ready'], 4000)
                    self.assertEqual(stages(499), ['revealed'] * 2)
                    self.assertEqual(stages(1), ['finished'] * 2)
                    return
                elif expected == 'cards':
                    self.assertEqual(stages(3999), ['cards'] * 2)
                    stages(1)
            self.assertEqual(stages(5199), ['revealed'] * 2)
            self.assertEqual(stages(1), ['finished'] * 2)

    def test_four_clients_clear(self):
        """四个正式客户端持续连接，观察同房分控、领主确认、全员评分和独立免费牌。"""
        accounts, host, guest = self.clients_at_gate(size=4)
        with self.streams(accounts, host, guest) as clients:
            assignments = []
            last = []
            waiting = 0
            followers = [GateFollower(), GateFollower()]
            countdown = set()

            def step_all(event):
                """前三席入门，第四席留在出生点，验证多数倒计时和四端结算。"""
                nonlocal last, waiting
                for i, client in enumerate(clients):
                    step = event if i == 0 else dict(ms=event['ms'], keys={})
                    if i in (1, 2):
                        step = followers[i - 1].step(i, event['ms'])
                    client.stdin.write(json.dumps(step)+'\n')
                    client.stdin.flush()
                last = [json.loads(p.stdout.readline()) for p in clients]
                for follower in followers:
                    follower.rows = last
                countdown.add(last[0].get('gate_countdown'))
                group = [r['battle'] for r in last]
                active = [{(m['uid'],m['master']) for m in b['monsters'] if m['hostile'] and m['hp']} for b in group]
                agreed = dict(set.intersection(*active))
                if agreed and (not assignments or assignments[-1]!=agreed):
                    assignments.append(agreed)
                if group[0]['clear']:
                    waiting += 1
                    if waiting > 200:
                        self.fail(str([(g['clear'],g['claimed'],g['owners']) for g in group]))
                if not all(g['claimed'] and g['owners']==[0,1,2,3] for g in group):
                    group[0]['claimed'] = False
                time.sleep(.005)
                return last[0]

            # 多人走位及每个房间的五秒等待都计入回放时长。
            battle.DungeonBattle.fight(self, clients[0], 'four', step_all, frame_limit=7000)
            self.assertTrue({5, 4, 3, 2, 1} <= countdown, countdown)
            (characters.ROOT/'artifacts/dungeon/control-four.json').write_text(json.dumps(assignments, indent=2), 'utf8')
            ids = {m['actor'] for row in last for m in row['others']}
            self.assertEqual(len(ids),4)
            self.assertTrue(any(set(entry.values()) == ids for entry in assignments),assignments)
            for i,client in enumerate(clients):
                self.assertEqual(last[i]['battle']['result'],last[0]['battle']['result'])
                self.assertGreater(last[i]['battle']['party_exp'],0)
                client.stdin.write('null\n')
                client.stdin.flush()
            for client in clients:
                output,_ = client.communicate(timeout=20)
                self.assertEqual(client.returncode,0)
                self.assertTrue(json.loads(output)['dungeon']['battle']['claimed'])
            amounts = self.progress()
            self.assertEqual(len(amounts),4)
            self.assertEqual(len({e for e,_ in amounts}),1)
            self.assertGreater(amounts[0][0],last[0]['battle']['reward'][0])
            with closing(mysql_database.Session(self.root / 'characters.json')) as db:
                self.assertEqual(db.execute('SELECT count(*) FROM dungeon_permissions WHERE dungeon_id=1').fetchone()[0],4)

    def test_master_loss(self):
        """两个正式客户端定向丢失 06 和 13，实际重传、重复接收和乱序期间继续过图结算。"""
        from party_loss import PartyLoss
        from reference_nudp_exe import OriginalNudp
        from test_monster_control import OriginalMaster
        loss = PartyLoss()
        self.duo(False, loss=loss)
        self.assertEqual(set(loss.retries), {6, 0x13}, (loss.count, loss.dropped, loss.retries))
        self.assertTrue(loss.later)
        native = OriginalNudp()
        rows = []
        for actor, master, uid, message in loss.transfers:
            body = struct.pack('<HHH', 0x211, uid, master)
            self.assertEqual(native.message(2, 6, body), message)
            rows.append(dict(sender=actor, actor=master, uid=uid, message=message.hex()))
        self.assertTrue(rows)
        # 在原映像准备本次实际的角色号和怪物 UID，用游戏线上截获的 06 正文执行接收。
        sender, actor, uid, msg = loss.transfers[0]
        receiver = OriginalMaster()
        receiver.write(receiver.obj+0x14,uid)
        receiver.run_master([[sender,650,100,0],[actor,500,100,0]])
        payload = bytes((((b << 3) | (b >> 5)) & 255) ^ 4 for b in msg[7:])
        self.assertEqual(receiver.receive_assignment(payload), actor)
        path = characters.ROOT / 'artifacts/dungeon/udp-loss.json'
        path.write_text(json.dumps(dict(datagrams=loss.count, retry_wall_time_ms=loss.retries,
            reordered=sorted(loss.later), transfers=rows), indent=2), 'utf8')

    def duo(self, ranged, leave=False, loss=None):
        """复用同一条组队入场、战斗和通关路径，区分本体与被动对象命中。"""
        accounts, host, guest = self.clients_at_gate(2 if ranged else 0)
        # 等初始技能按正常选角路径装入。第二席在第一次获得经验后升级。
        with closing(mysql_database.Session(self.root / 'characters.json')) as db:
            db.execute('UPDATE character_progress SET experience=999 WHERE character_id=(SELECT MAX(character_id) FROM characters)')
            db.commit()
        with (loss.connect(self) if loss else nullcontext()), self.streams(accounts, host, guest) as clients:
            original = None
            leader, member = clients
            guest_turn = True
            last = []
            accepted = 0
            moved = False
            shared_hp = False
            finish_frames = 0
            original_hp = {}
            seen_objects = set()
            ownership = []
            pieces_seen, rest_seen = set(), set()
            deaths = [{}, {}]
            room_start = [[], []]
            scored = set()
            shared_by_member = False
            frames = 0
            follower = GateFollower()

            def both(step):
                """先输入再逐端读帧，队员退出战斗后保持松键直至两人完成结算。"""
                nonlocal guest_turn, last, accepted, moved, shared_hp, finish_frames, original
                nonlocal frames, shared_by_member
                frames += 1
                if ranged and guest_turn and last and last[1]['phase']=='Ready':
                    # 靠近哥布林后按下方向键斜射，避免贴身时枪口越过目标。
                    x, y, _ = last[1]['position']
                    alive = [m for m in last[1]['battle']['monsters'] if m['hostile'] and m['hp']]
                    if alive:
                        tx, ty, _ = min((m['position'] for m in alive), key=lambda p: (p[0]-x)**2+(p[1]-y)**2)
                        face = 'Left' if tx < x else 'Right'
                        if abs(tx-x) <= 185:
                            keys = dict.fromkeys(['ArrowUp','ArrowDown','ArrowLeft','ArrowRight','KeyX','KeyZ'], False)
                            if abs(ty-y) > 12:
                                keys['ArrowDown' if ty>y else 'ArrowUp'] = True
                            elif abs(tx-x) < 80:
                                keys['ArrowLeft' if tx>x else 'ArrowRight'] = True
                            elif last[1]['facing'] != face:
                                keys['Arrow'+face] = True
                            else:
                                keys['ArrowDown'] = keys['KeyX'] = frames%4 < 2
                            step['keys'] = keys
                for i, client in enumerate(clients):
                    event = step if guest_turn == bool(i) else dict(ms=step['ms'], keys=dict.fromkeys(step['keys'], False))
                    if i == 1 and not guest_turn:
                        movement = follower.step(1, step['ms'])
                        movement['keys'] = {**event['keys'], **movement['keys']}
                        event = movement
                    client.stdin.write(json.dumps(event)+'\n')
                    client.stdin.flush()
                last = [json.loads(p.stdout.readline()) for p in clients]
                follower.rows = last
                if original is None:
                    original = self.progress()
                a,b = last
                self.assertTrue(a['controller'] and not b['controller'])
                group = [r['battle'] for r in last]
                # 同一段键盘回放由两台客户端分别安装粒子、本人及远端的清房站姿。
                for seat, row in enumerate(last):
                    _, score, starting = row['battle']['particle_frame']
                    if score > 0 and not starting:
                        scored.add(seat)
                    if len(room_start[seat]) < 32:
                        room_start[seat].append(starting)
                    # 逐个对照地图怪物的死亡动作。相机位置和本机抽取的子图可以不同。
                    for identity, action, position, image, at in row['battle']['death_effects']:
                        if identity[0] != 0x211:
                            continue
                        key = row['map_index'], identity[1]
                        event = action, image, position, at
                        self.assertEqual(deaths[seat].setdefault(key, event), event)
                    if row['battle']['pieces']:
                        pieces_seen.add(seat)
                    if row['battle']['open'] and row['battle']['monsters']:
                        for remote, actor in enumerate([row, *row['others']]):
                            if (actor['motion'] or '').lower().endswith('/rest.ani'):
                                rest_seen.add((seat, remote))
                # 只记录双方在同一地图、同一 UID 上看到的一致归属。独立检测委派和委派后的 HP 复制。
                host_id, guest_id = b['others'][0]['actor'], a['others'][0]['actor']
                pair = {m['uid']: m for m in group[1]['monsters']}
                agreed = {}
                for m in group[0]['monsters']:
                    n = pair.get(m['uid'])
                    if n and m['hostile'] and m['hp'] and n['hp'] and m['master'] == n['master']:
                        self.assertIn(m['master'], (host_id, guest_id))
                        agreed[m['uid']] = m['master']
                if agreed and (not ownership or ownership[-1]['by_uid'] != agreed):
                    ownership.append(dict(frame=frames, host=host_id, member=guest_id, by_uid=agreed))
                if guest_turn:
                    seen_objects.update(a['others'][0]['passive_objects'])
                    accepted = max(accepted,group[0]['object_hits' if ranged else 'peer_hits'])
                    if ranged and frames>550:
                        self.fail(str((seen_objects,accepted,a['others'],b['position'],group[1]['monsters'])))
                    for m,n in zip(*(v['monsters'] for v in group), strict=True):
                        hp,pos = original_hp.setdefault(m['uid'], (m['hp'],m['position']))
                        moved |= n['position'] != pos
                        partial = 0 < m['hp'] == n['hp'] < hp
                        shared_hp |= partial
                        shared_by_member |= partial and agreed.get(m['uid']) == guest_id
                    if all(v['open'] for v in group) or ranged and accepted and shared_hp and a['others'][0]['received_removals'] and not a['others'][0]['passive_objects']:
                        self.assertGreater(accepted,0)
                        if ranged:
                            self.assertGreater(a['others'][0]['received_removals'], 0)
                        self.assertTrue(moved)
                        guest_turn = False
                if group[0]['clear']:
                    finish_frames += 1
                    # 35 后按 1.25 倍速播放评分和经验，四秒选牌保持实际时间。
                    for v in group:
                        if v.get('result_stage') in ('waiting', 'score', 'rank', 'experience'):
                            self.assertFalse(v['claimed'])
                    if finish_frames > 200:
                        self.fail(str(([{k:v[k] for k in ('clear','claimed','reward','result','owners')} for v in group],self.progress())))
                if group[0]['claimed'] and not all(v['claimed'] and v['owners']==[0,1,255,255] for v in group):
                    group[0]['claimed'] = False
                # NUDP 用系统时钟按 60 毫秒聚合。淡出时按实际帧时长推进，避免将一整段
                # 100 至 250 毫秒的死亡动画压缩到一次网络聚合以内。丢包用例仍跑加速回放。
                fading = any(m['hp'] == 0 and m['alpha'] > 0 for v in group for m in v['monsters'])
                time.sleep(step['ms'] / 1000 if fading and not loss else .004)
                return last[int(guest_turn)]

            if leave:
                for _ in range(100):
                    both(dict(ms=32, keys={}))
                    if ownership and len(set(ownership[-1]['by_uid'].values())) == 2:
                        break
                else:
                    self.fail(str(ownership))
                assigned = ownership[-1]
                leader.stdin.write('null\n')
                leader.stdin.flush()
                leader.communicate(timeout=20)
                self.assertEqual(leader.returncode, 0)
                for _ in range(100):
                    member.stdin.write(json.dumps(dict(ms=32, keys={}))+'\n')
                    member.stdin.flush()
                    current = json.loads(member.stdout.readline())
                    if current['controller'] and not current['others']:
                        alive = {m['uid']:m['master'] for m in current['battle']['monsters'] if m['hostile'] and m['hp']}
                        if set(alive.values()) == {assigned['member']}:
                            self.assertTrue(set(assigned['by_uid']).issubset(alive))
                            break
                    time.sleep(.01)
                else:
                    self.fail(str((assigned,current['battle']['monsters'])))
                battle.DungeonBattle.fight(self, member, 'transfer')
                member.stdin.write('null\n')
                member.stdin.flush()
                output,_ = member.communicate(timeout=20)
                self.assertEqual(member.returncode, 0)
                final = json.loads(output)['dungeon']['battle']
                self.assertTrue(final['clear'] and final['claimed'])
                self.assertEqual(final['owners'], [255,1,255,255])
                after = self.progress()
                self.assertEqual(after[0],original[0])
                self.assertGreater(after[1][0],original[1][0])
                return

            label = 'loss' if loss else 'ranged' if ranged else 'party'
            battle.DungeonBattle.fight(self, leader, label, both)
            # 首房每帧 32 毫秒，第 32 帧已经越过 42B2FD 的一秒计时。
            self.assertEqual(room_start, [[True] * 31 + [False]] * 2)
            self.assertEqual(scored, {0, 1})
            self.assertTrue(deaths[0])
            self.assertEqual(deaths[0].keys(), deaths[1].keys())
            if not loss:
                for key, event in deaths[0].items():
                    self.assertEqual(event[:2], deaths[1][key][:2], (key, event, deaths[1][key]))
            self.assertEqual(pieces_seen, {0, 1})
            self.assertTrue({(0, 1), (1, 0)} <= rest_seen, rest_seen)
            trace = characters.ROOT / 'artifacts/dungeon' / f'control-{label}.json'
            trace.write_text(json.dumps(ownership, indent=2), 'utf8')
            self.assertTrue(any(len(set(row['by_uid'].values())) == 2 for row in ownership), ownership)
            # 同一 UID 在双方一致的观察中先后由不同成员控制，不能只验证分房后重新生成。
            changed = {uid for row in ownership for uid, owner in row['by_uid'].items()
                       if any(other['by_uid'].get(uid,owner) != owner for other in ownership)}
            self.assertTrue(changed, ownership)
            if not ranged:
                self.assertTrue(shared_by_member, ownership)
            if ranged:
                self.assertTrue(seen_objects)
                self.assertGreater(accepted, 0)
            self.assertTrue(shared_hp, '未观察到两个客户端相同的非零扣血结果')
            self.assertEqual(last[0]['battle']['result'], last[1]['battle']['result'])
            self.assertGreater(last[0]['play_result']['technic'], 0)
            self.assertEqual([state['level'] for state in last], [1, 2])
            for i, state in enumerate(last):
                remote = state['others'][0]
                self.assertEqual((remote['level'], remote['max_hp']), (last[1-i]['level'], last[1-i]['max_hp']))
            self.assertEqual(last[0]['battle']['reward'][:2], last[1]['battle']['reward'][:2])
            for state in last:
                self.assertGreater(state['battle']['party_exp'], 0)
                self.assertGreater(state['battle']['channel_exp'], 0)
                self.assertTrue(state['battle']['clear'])
            if loss:
                loss.results_received.set()
            for client in clients:
                client.stdin.write('null\n')
                client.stdin.flush()
            for client in clients:
                output,_ = client.communicate(timeout=20)
                self.assertEqual(client.returncode,0)
                self.assertTrue(json.loads(output)['dungeon']['battle']['claimed'])
            with closing(mysql_database.Session(self.root / 'characters.json')) as db:
                self.assertEqual(db.execute('SELECT count(*) FROM dungeon_permissions WHERE dungeon_id=1').fetchone()[0],2)
            amounts=self.progress()
            self.assertEqual([row[0] for row in original], [0, 999])
            self.assertEqual(amounts[0][0],amounts[1][0]-999)
            for i,(exp,gold) in enumerate(amounts):
                self.assertGreater(exp,last[i]['battle']['reward'][0])
                self.assertGreaterEqual(gold-original[i][1],last[i]['battle']['reward'][2])
