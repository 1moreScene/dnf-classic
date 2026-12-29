"""男神枪手本机组队回放。用单独的临时频道、两个客户端和实际移动 HUD，另存网络记录与宽屏帧。"""
from collections import Counter
from contextlib import closing
from functools import cache
import json
import select
import mysql_database
import struct
import sys
import time
import unittest
from pathlib import Path
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
from at_launcher_touch_replay import TouchReplay
from gunner_spitfire_evidence import values
from item_script_research import decode
from passive_lifecycle_evidence import original_pvf
from test_at_spitfire_party import EmpNetwork, RegistrationPeer
from test_gunner_joint import original_rows
import test_characters as characters
import test_party_combat as combat
from viewport import check_frame


@cache
def original():
    """取四个转职的原档。疯狂屠戮的两轮地面、一轮空中都不连按，取一级 L2 和 L6。"""
    rows = original_rows()
    text = ' '.join(decode(original_pvf().read(rows[64]['path']))[1].split())
    width, *levels = values(text, 'level info')
    assert width > 6
    return rows, 2 * levels[2] + levels[6]


def configure(room, roles):
    """在临时频道新建两个男枪角色。技能、前置和材料只写本次临时 MySQL 库。"""
    register = room.player

    def gunner(name, enter, job):
        """替换通用夹具默认的鬼剑士队长。"""
        return register(name, enter, 2)

    with patch.object(room, 'player', gunner):
        scripts = room.clients_at_gate(2)
    skills, _ = original()
    path = (room.root / 'characters.json').resolve()
    assert path.is_relative_to((ROOT / 'artifacts/characters').resolve())
    with closing(mysql_database.Session(path)) as db, db:
        users = db.execute('SELECT character_id FROM characters WHERE job=2 ORDER BY character_id')
        for (uid,), (branch, skill) in zip(users.fetchall(), roles, strict=True):
            db.execute('UPDATE characters SET level=60,grow_type=? WHERE character_id=?', (0x10 + branch, uid))
            db.execute('DELETE FROM character_skill_slots WHERE character_id=?', (uid,))
            learned = {}

            def add(sid, level):
                """递归安装每个前置所需的最高等级。"""
                if learned.get(sid, 0) >= level:
                    return
                learned[sid] = level
                deps = skills[sid]['pre']
                for child, rank in zip(deps[::2], deps[1::2], strict=True):
                    add(child, rank)

            add(skill, 1)
            db.executemany('REPLACE INTO character_skills VALUES(?,?,?)',
                           [(uid, sid, level) for sid, level in learned.items()])
            db.execute('INSERT INTO character_skill_slots VALUES(?,?,?)', (uid, skill, 216))
            db.execute('INSERT INTO character_items(character_id,space,slot,item_id,additional,durability) '
                       'VALUES(?,0,74,3037,30,0)', (uid,))
    return scripts


def snapshot(actor):
    """按网络身份比较，忽略两个进程各自的容器下标。"""
    return [actor['state'], actor['passive_object_states'], actor['mp']]


def process_frame(clients, pads, roles, elapsed, folder, captures):
    """手机只注入触点。取 HUD 上一帧公布的环位。两端输入写完后分别读取回放。"""
    for seat, client in enumerate(clients):
        focus = roles[seat][1] == 70 and elapsed == 5800
        keys = {'KeyQ': elapsed == (800, 1600)[seat] or focus}
        if pads:
            event = dict(ms=40, touches=pads[seat].sample(keys), inspect_touch_pad=True)
        else:
            event = dict(ms=40, keys=keys)
        if elapsed in captures:
            event['screenshot'] = str(folder / f'{seat}-{elapsed}.png')
        client.stdin.write(json.dumps(event) + '\n')
        client.stdin.flush()
    rows = []
    for seat, client in enumerate(clients):
        if not select.select([client.stdout], [], [], 180)[0]:
            raise TimeoutError((client.pid, elapsed))
        line = client.stdout.readline()
        if not line:
            raise RuntimeError((client.pid, client.poll(), elapsed))
        row = json.loads(line)
        rows.append(row)
        if pads and row.get('touch_pad'):
            pads[seat].pad = row['touch_pad']
    return rows


class GunnerParty(unittest.TestCase):
    """核对 19h、05h、15h、17h，重传后两边都必须看见对应物件并退出。"""

    def test_hawk_flame(self):
        """触控双鹰与聚焦喷火器，丢弃队员第一份 22204 创建，重传后投递两次。"""
        self.session(((1, 51), (2, 36)), 22204, True)

    def test_mechanic_spitfire(self):
        """触控盖波加与黑玫瑰，重传管理者，再按原技能发出集中指令。"""
        self.session(((3, 67), (4, 70)), 22229, True)

    def test_ranger_launcher(self):
        """快捷键同时施放疯狂屠戮与卫星射线，重传射线。"""
        self.session(((1, 64), (2, 54)), 22211, False)

    def session(self, roles, drop, touch):
        """对齐两边进入房间的时刻，录制至两席技能和物件都已收回。"""
        room = combat.PartyCombat('test_clients')
        with patch.object(characters, 'Peer', RegistrationPeer):
            room.setUp()
            self.addCleanup(room.tearDown)
            scripts = configure(room, roles)
        dest = ROOT / 'artifacts/gunner-review' / f'party-{room.root.name}'
        dest.mkdir(parents=True)
        print(dest, flush=True)
        captures = (1200, 2000, 2800, 4000, 6400)
        net = EmpNetwork(drop)
        pads = [TouchReplay([s]) for _, s in roles] if touch else []
        samples, removals = [], []
        ready = actors = None
        duration = 22000 if roles[0][1] == 64 else 16000
        try:
            with net.connect(room), room.streams(*scripts, isolate_config=True, touch_pad=touch) as clients:
                try:
                    for ms in range(0, duration + 24000, 40):
                        elapsed = ms - ready if ready is not None else -1
                        rows = process_frame(clients, pads, roles, elapsed, dest, captures)
                        if ready is None:
                            if not all(row['phase'] == 'Ready' for row in rows):
                                continue
                            ready, elapsed = ms, 0
                            self.assertEqual([r['local_seat'] for r in rows], [0, 1])
                            actors = [r['others'][0]['actor'] for r in reversed(rows)]
                            self.assertNotEqual(*actors)
                        removed = [r['others'][0]['received_removals'] for r in reversed(rows)]
                        if not removals or removals[-1][1] != removed:
                            removals.append([elapsed, removed])
                        pair = [[snapshot(rows[i]), snapshot(rows[1-i]['others'][0])] for i in (0, 1)]
                        if not samples or samples[-1][1] != pair:
                            samples.append([elapsed, pair])
                        if elapsed >= duration:
                            break
                        # 实际可靠传输的重传计时使用主机时钟，不随脚本的加速倍率变化。
                        time.sleep(.040)
                finally:
                    net.closing_clients.set()
        finally:
            trace = dict(actors=actors, removals=removals, samples=samples,
                         hud=[x.pad for x in pads], touches=[x.log for x in pads], repeated=net.repeated,
                         missing=net.missing[0] if net.missing else None,
                         events=[[*e, b.hex()] for *e, b in net.events])
            (dest / 'trace.json').write_text(json.dumps(trace, ensure_ascii=False))
        self.assertIsNotNone(actors)
        self.assertGreaterEqual(elapsed, duration)
        self.assertTrue(net.repeated)
        for i, (_, skill) in enumerate(roles):
            for ms in captures:
                check_frame(dest / f'{i}-{ms}.png')
            if pads:
                self.assertEqual(pads[i].presses, {skill: 2 if skill == 70 else 1})
                self.assertTrue(all(not ring['pressed'] for ring in pads[i].pad['rings']))
            events = [(op, b) for a, seat, _, op, b in net.events if seat == i and a == actors[i]]
            self.check_skill(skill, i, actors[i], events, samples)

    def check_skill(self, skill, seat, actor, events, samples):
        """逐个网络号核对创建、两端可见性和注销。本地 ANI 已先结束时，17h 不再重复计入有效移除。"""
        uses = [struct.unpack_from('<HHBB', b) for op, b in events if op == 0x19]
        self.assertEqual(uses, [(0x111, actor, skill, 1)])
        created = [(struct.unpack_from('<H', b, 11)[0], struct.unpack_from('<HH', b, 17))
                   for op, b in events if op == 0x15]
        destroyed = [struct.unpack_from('<HH', b) for op, b in events if op == 0x17]
        counts = Counter(n for n, _ in created)
        print(skill, counts, '注销', len(destroyed), flush=True)
        self.assertTrue(all(k[0] == 0xf000 + seat for n, k in created))
        self.assertEqual(len({k for n, k in created}), len(created))
        self.assertCountEqual(destroyed, [k for n, k in created])
        if skill == 70:
            self.assertEqual(set(counts), set(range(22229, 22237)))
            self.assertTrue(all(counts[k] == 1 for k in range(22229, 22234)))
        else:
            expected = {51: {22254: 2}, 54: {22211: 1}, 67: {22228: 1}, 36: {22204: 1},
                        64: {22004: original()[1]}}
            self.assertEqual(counts, expected[skill])
        for side in (0, 1):
            frames = [frame[seat][side] for _, frame in samples]
            states = {state for state, _, _ in frames}
            seen = {(n, tuple(k)) for _, objs, _ in frames for n, k, *_ in objs if k}
            print(skill, side, sorted(states), '可见', len(seen), flush=True)
            self.assertGreater(len(states), 1)
            self.assertLess(min(f[2] for f in frames), frames[0][2])
            self.assertEqual(frames[-1][:2], ['Standing', []])
            self.assertEqual(seen, set(created))
            if skill == 70:
                self.assertIn('JobSpecific(35)', states)


if __name__ == '__main__':
    unittest.main()
