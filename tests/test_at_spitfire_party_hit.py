"""真实组队回放，按敌人的位置用方向键和 Q 施放 EMP，检查双方 HP 与可靠 13h。"""

from contextlib import closing
import hashlib
import json
import os
from pathlib import Path
import select
import sqlite3
import struct
import subprocess
import time
import unittest
from unittest.mock import patch

import test_at_spitfire_party as base

ROOT = Path(base.characters.ROOT)
OUT = ROOT / 'artifacts/at_spitfire_emp/hit'
RUN = os.environ.get('EMP_RUN', 'trace')
FIRST = int(os.environ.get('EMP_FIRST_SEAT', '1'))
SILVER = os.environ.get('EMP_SILVER') == '1'
MAZE = SILVER or os.environ.get('EMP_MAZE') == '1'
TOUCH = SILVER or os.environ.get('EMP_TOUCH') == '1'


def touch_frame(pad, row, held):
    """两席各自读取上一帧摇杆、技能环和普攻位置。战斗中只送触点，不注入键盘。"""
    from test_mobile_touch import touch
    if row:
        pad.pad = row.get('touch_pad')
    directions = dict.fromkeys(held, True)
    # 轻点普攻在松指时确认，下射需让摇杆指保持到这一帧结束。
    if pad.attack is not None and pad.down_shot and 'KeyX' not in held:
        directions['ArrowDown'] = True
    event = dict(ms=40, touches=pad.sample(directions), inspect_touch_pad=True)
    if 'KeyX' in held and pad.attack is None:
        pad.attack = pad.pad['attack']
        pad.down_shot = 'ArrowDown' in held
        event['touches'].append(touch(3, 'start', pad.attack))
    elif 'KeyX' not in held and pad.attack is not None:
        event['touches'].append(touch(3, 'end', pad.attack))
        pad.attack = None
    return event


def prepare(room):
    """洛兰默认入场，另可复用暗影迷宫的双人走图与权限，寻找能承受连续攻击的怪物。"""
    scripts = base.prepare(room)
    if not MAZE:
        return scripts
    import test_shadow_maze_party as maze
    with closing(sqlite3.connect(room.root / 'characters.sqlite')) as db, db:
        db.execute('INSERT INTO dungeon_permissions SELECT character_id,26,1 FROM characters')
        if SILVER:
            for uid, in db.execute('SELECT character_id FROM characters WHERE job=5').fetchall():
                db.execute('INSERT OR REPLACE INTO character_skills VALUES(?,?,?)', (uid, 30, 1))
                db.execute('INSERT OR REPLACE INTO character_skill_slots VALUES(?,?,?)', (uid, 30, 217))
    host, guest = maze.entry(True), maze.entry(False)
    return (scripts[0], host[:host.index(dict(type='click', control='worldmap-start'))],
            guest[:guest.index(dict(type='wait_status', room=True))])


def forward():
    """按原始女枪 SKL 的施放偏移选取键盘移动目标。"""
    text = subprocess.check_output([ROOT/'target/debug/pvf-tool', 'read', ROOT/'dnf-client/Script.pvf',
                                    'skill/atgunner/empstorm.skl'], text=True)
    values = text.split('[static data]')[1].split('[/static data]')[0].split()
    return int(values[5])


def targets(row):
    """只跟随已入场的活敌人，保留首次入场顺序。"""
    return [m for m in row['battle']['monsters'] if m['hostile'] and m['hp'] > 0 and m['visible']]


def aim_silver(row, offset, rel, seat, cast, marked):
    """先装填，母弹命中后用摇杆追踪场内仍存活的受体。仅在回放测试中运行。"""
    if rel < 1400:
        return ['KeyW'] if rel == 200 else []
    if cast[seat] is None:
        return aim(row, offset, rel, seat, cast)
    choices = [m for m in targets(row) if tuple(m['identity']) in marked]
    if rel - cast[seat] < 2600 or not choices:
        return []
    x, y, _ = row['position']
    enemy = min(choices, key=lambda m: abs(m['position'][0] - x) + 3 * abs(m['position'][1] - y))
    tx, ty, _ = enemy['position']
    face = 'Right' if tx > x else 'Left'
    dx, dy = abs(tx - x), ty - y
    if row['state'] in ('Standing', 'Running'):
        move = []
        if dx > 230 or row['facing'] != face:
            move.append('Arrow' + face)
        if abs(dy) > 6:
            move.append('ArrowDown' if dy > 0 else 'ArrowUp')
        if move:
            return move
    if rel % 160 == 0 and abs(dy) <= 14 and dx < 300:
        return ['KeyX', 'ArrowDown'] if dx < 150 and seat == 1 else ['KeyX']
    return []


def aim(row, offset, rel, seat, cast):
    """选择预期落点附近的敌人并用方向键靠近，调整朝向后再输入 Q。"""
    if rel < 200 or not targets(row):
        return []
    x, y, _ = row['position']
    # 施放前尽量分开落点。后手瞄上方，先手选水平最近处。
    if seat != FIRST:
        mob = min(targets(row), key=lambda m: m['position'][1])
    else:
        mob = min(targets(row), key=lambda m: abs(m['position'][0]-x))
    tx, ty, _ = mob['position']
    face = 'Right' if tx >= x else 'Left'
    dx = tx - x - (offset if face == 'Right' else -offset)
    dy = ty - y
    keys = []
    if cast[seat] is None:
        if abs(dx) > 25 and rel < 3400:
            keys.append('ArrowRight' if dx > 0 else 'ArrowLeft')
        elif row['facing'] != face:
            keys.append('Arrow' + face)
        if abs(dy) > 10 and rel < 3400:
            keys.append('ArrowDown' if dy > 0 else 'ArrowUp')
        if not keys and rel >= (400 if seat == FIRST else 1800) and row['state'] == 'Standing':
            cast[seat] = rel
            keys.append('KeyQ')
    elif 2200 <= rel-cast[seat] < 4400 and rel % 160 == 0:
        keys.append('KeyX')
    return keys


def snapshot(row):
    """同时保留本端状态、对端对象和房内所有怪物的血量与网络身份。"""
    return [row['position'], row['facing'], base.snapshot(row), base.snapshot(row['others'][0]),
            [[m['identity'], m['index'], m['position'], m['hp'], m['state'], m['master']]
             for m in row['battle']['monsters']]]


class EmpParty(unittest.TestCase):
    """独立客户端和临时测试账号，不改动角色位置、怪物、伤害或协议内容。"""

    def test_real_hit(self):
        """以真实命中包中的双方网络身份关联创建和怪物扣血。"""
        OUT.mkdir(parents=True, exist_ok=True)
        offset = forward()
        room = base.combat.PartyCombat('test_clients')
        with patch.object(base.characters, 'Peer', base.RegistrationPeer):
            room.setUp()
            self.addCleanup(room.tearDown)
            scripts = prepare(room)
        net = base.EmpNetwork()
        net.missing = ()  # 本回放不主动丢包，丢失与重传另见原用例。
        cast = [None, None]
        samples, rows = [], []
        # 暗影迷宫允许在最后一个输入帧继续开枪。停手后保留独立收件时间，不在命中当帧断线。
        input_end = 17000
        finish = input_end + (2000 if MAZE else 0)
        ready = None
        trace = dict(offset=offset, first=FIRST, samples=samples, cast=cast, binaries={})
        if TOUCH:
            from at_launcher_touch_replay import TouchReplay
            from viewport import check_frame
            pads = [TouchReplay((98, 30) if SILVER else (98,)) for _ in cast]
            for pad in pads:
                pad.attack = None
            trace['touches'] = []
            frames = []
        marked, bombs, cursor = set(), set(), 0
        for program in (base.characters.SERVER, base.characters.CLIENT):
            with program.open('rb') as src:
                trace['binaries'][program.name] = hashlib.file_digest(src, 'sha256').hexdigest()
        try:
            with net.connect(room), room.streams(*scripts, isolate_config=True, touch_pad=TOUCH) as clients:
                trace['pids'] = [room.process.pid, *(p.pid for p in clients)]
                self.assertEqual(len(set(trace['pids'])), 3)
                try:
                    for ms in range(0, 36000, 40):
                        rel = ms - ready if ready is not None else -1
                        if SILVER:
                            # 只读本轮新到的可靠消息，按原 15h 和成功 13h 认出母弹目标。
                            for _, _, _, op, body in net.events[cursor:]:
                                cursor += 1
                                if op == 0x15 and struct.unpack_from('<H', body, 11)[0] == 22278:
                                    bombs.add(body[17:21])
                                if op == 0x13 and body[:4] in bombs and not body[22]:
                                    marked.add(struct.unpack_from('<HH', body, 4))
                        buttons = []
                        for i, client in enumerate(clients):
                            held = []
                            if 0 <= rel < input_end:
                                held = (aim_silver(rows[i], offset, rel, i, cast, marked) if SILVER
                                        else aim(rows[i], offset, rel, i, cast))
                            buttons.append(held)
                            if TOUCH:
                                event = touch_frame(pads[i], rows[i] if rows else None, held)
                                if event['touches']:
                                    trace['touches'].append([rel, i, event['touches']])
                                if cast[i] is not None and rel - cast[i] in (80, 1680, 3200, 4800):
                                    frames.append(OUT / f'{RUN}-seat{i}-{rel}.png')
                                    event['screenshot'] = str(frames[-1])
                            else:
                                event = dict(ms=40, keys={k: k in held for k in
                                             ('KeyQ', 'KeyX', 'ArrowDown', 'ArrowUp', 'ArrowLeft', 'ArrowRight')})
                            client.stdin.write(json.dumps(event)+'\n')
                            client.stdin.flush()
                        rows = []
                        for client in clients:
                            self.assertTrue(select.select([client.stdout], [], [], 180)[0], (ms, client.pid))
                            line = client.stdout.readline()
                            self.assertTrue(line, (ms, client.pid, client.poll()))
                            rows.append(json.loads(line))
                        if ready is None:
                            if not all(r['phase'] == 'Ready' for r in rows):
                                continue
                            ready, rel = ms, 0
                            (OUT / (RUN+'-ready.json')).write_text(json.dumps(rows), encoding='utf8')
                            self.assertEqual([r['local_seat'] for r in rows], [0, 1])
                            trace['actors'] = [r['others'][0]['actor'] for r in reversed(rows)]
                        samples.append([rel, buttons, [snapshot(r) for r in rows]])
                        if rel >= finish:
                            break
                        time.sleep(.005)
                finally:
                    net.closing_clients.set()
        finally:
            trace['events'] = [[*e, body.hex()] for *e, body in net.events]
            (OUT / (RUN+'.json')).write_text(json.dumps(trace), encoding='utf8')
        self.assertEqual(samples[-1][0], finish)
        self.assertNotIn(None, cast)
        self.check_hits(trace)
        if TOUCH:
            self.assertEqual(len(frames), 8)
            for frame in frames:
                check_frame(frame)
            for i, pad in enumerate(pads):
                self.assertEqual(pad.presses, {98: 1, 30: 1} if SILVER else {98: 1})
                self.assertTrue(all(not r['pressed'] for r in rows[i]['touch_pad']['rings']))
                self.assertTrue(any(s and s['id'] == 98 and s['remaining_ms'] > 0
                                    for r in rows[i]['touch_pad']['rings'] for s in r['slots']))
            if SILVER:
                created = {struct.unpack_from('<HH', b, 17) for *_, op, b in net.events
                           if op == 0x15 and struct.unpack_from('<H', b, 11)[0] == 42006}
                self.assertTrue(any(op == 0x14 and struct.unpack_from('<HH', b) in created
                                    for *_, op, b in net.events), '本轮未打出银弹附加伤害')

    def check_hits(self, trace):
        """由 15h 反查 13h 的来源，只对 EMP 的命中检查双方血量变化，排除 X 的子弹。"""
        actors = trace['actors']
        samples = trace['samples']
        born, hit, used = {}, [], []
        for sender, seat, sequence, op, hex_body in trace['events']:
            body = bytes.fromhex(hex_body)
            if op == 0x19 and body[4] == 98:
                self.assertEqual(sender, actors[seat])
                used.append((seat, body[5]))
            elif op == 0x15:
                index = struct.unpack_from('<H', body, 11)[0]
                if index not in base.EMP:
                    continue
                identity = struct.unpack_from('<HH', body, 17)
                self.assertNotIn(identity, born)
                self.assertEqual(identity[0], 0xf000 + seat)
                self.assertEqual(sender, actors[seat])
                owner = struct.unpack_from('<HH', body, 1)
                if index == 22278:
                    self.assertEqual(owner, (0x111, actors[seat]))
                else:
                    self.assertEqual(born[owner], (seat, 22278))
                born[identity] = (seat, index)
            elif op == 0x13:
                source, uid, target, victim, _, *tail = struct.unpack('<4Hf5hBH', body)
                # 0021h 场景物件也可能真实受击，其血量不在 monsters 里。
                if target != 0x211 or (source, uid) not in born or tail[-2]:
                    continue
                self.assertEqual(sender, actors[seat])
                hit.append((born[source, uid], seat, sequence, [target, victim]))
        self.assertCountEqual(used, list(enumerate(base.RANKS)))
        self.assertCountEqual(born.values(), [(s, obj) for s in (0, 1) for obj in base.EMP])
        self.assertTrue(hit, '未收到 EMP 对象发起的非 STUCK 13h')
        for pos, ((owner, index), sender, sequence, target) in enumerate(hit):
            # 洛兰首房的怪物能在第一次命中后直接死亡，检查 13h 中的目标两端是否均已同步。
            hp = []
            for view in (0, 1):
                health = [m[3] for _, _, pair in samples for m in pair[view][4] if m[0] == target]
                self.assertTrue(health, (index, target, view))
                self.assertLess(health[-1], health[0], (index, target, view))
                hp.append((health[0], health[-1]))
            self.assertEqual(*hp)
            if index == 22279:
                # 雷击由怪物管理席发出，允许与物件创建席不同。两次读帧之间允许管理席更换。
                masters = {m[5] for _, _, pair in samples for m in pair[sender][4]
                           if m[0] == target}
                self.assertIn(actors[sender], masters)
                self.assertTrue(any(identity == target and principal == (owner, 22278)
                                    for principal, _, _, identity in hit[:pos]))
            print('13h', index, owner, sender, sequence, target, hp)

class EmpCapture(unittest.TestCase):
    """核验已捕获的两次 22279，场景随机变化时仍保留跨席与同席证据。"""

    def test_lightning(self):
        """只从真实的 15h、13h 正文解码物件与目标，核对命中顺序、受体管理者及两端 HP。"""
        path = ROOT / 'docs/pvf-script/evidence/at_spitfire_emp_hit.json'
        runs = json.loads(path.read_text(encoding='utf8'))['runs']
        for name, cross in (('maze1', True), ('maze2', False)):
            run = runs[name]
            objects, hits = {}, []
            for seat, _, _, _, _, _, raw in run['births']:
                body = bytes.fromhex(raw)
                parent = struct.unpack_from('<HH', body, 1)
                index = struct.unpack_from('<H', body, 11)[0]
                identity = struct.unpack_from('<HH', body, 17)
                self.assertNotIn(identity, objects)
                objects[identity] = (seat, index, parent)
            for actor, seat, seq, *_, raw in run['hits']:
                source, uid, target, victim, _, *tail = struct.unpack('<4Hf5hBH', bytes.fromhex(raw))
                owner, index, parent = objects[source, uid]
                self.assertEqual(actor, run['actors'][seat])
                if target != 0x211 or tail[-2]:
                    continue
                if index == 22279:
                    self.assertEqual(owner != seat, cross)
                    self.assertEqual(objects[parent][:2], (owner, 22278))
                    self.assertIn((parent, victim), [(s, v) for s, v, *_ in hits])
                    if cross:
                        # 该次 22281 和后续 22279 属于同一可靠序号，两条正文均指向同一受体。
                        self.assertEqual(hits[-1][1:], (victim, 22281, seat, seq))
                    hp = run['hp'][f'{target}:{victim}']
                    self.assertEqual(hp[0][-1][1], hp[1][-1][1])
                    changes = hp[seat]
                    self.assertEqual(changes[-1][2], actor)
                    self.assertLess(changes[-1][1], changes[-2][1])
                    if cross:
                        self.assertEqual(changes[-3][2], actor)
                        self.assertLess(changes[-2][1], changes[-3][1])
                        self.assertEqual(hp[owner][-2][1], changes[-3][1])
                hits.append(((source, uid), victim, index, seat, seq))
            self.assertEqual(sum(index == 22279 for _, _, index, _, _ in hits), 1)


if __name__ == '__main__':
    unittest.main()
