"""核对女弹药在独立频道实发的平射、下射和 EMP 附加雷击。"""
import json
import struct
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


class EmpShots(unittest.TestCase):
    """从创建协议和两席血量验证触发来源，不把其它 EMP 子弹的命中当作普通攻击。"""

    def read_capture(self, name):
        """按实际 15h 复原两席物件身份、父对象和所属角色。"""
        path = ROOT / 'docs/pvf-script/evidence' / name
        trace = json.loads(path.read_text())
        self.assertEqual(len(set(trace['pids'])), 3)
        actors = trace['actors']
        born = {}
        for actor, seat, _, raw in trace['births']:
            body = bytes.fromhex(raw)
            parent = struct.unpack_from('<HH', body, 1)
            index, = struct.unpack_from('<H', body, 11)
            uid = struct.unpack_from('<HH', body, 17)
            self.assertEqual(actor, actors[seat])
            self.assertEqual(uid[0], 0xf000 + seat)
            self.assertNotIn(uid, born)
            born[uid] = index, parent, seat
        return trace, born

    def test_following_shots(self):
        """两次有效的 22005 下射后紧跟 22279，母弹命中、触发子弹、雷击属于同一目标。"""
        trace, born = self.read_capture('at_spitfire_emp_shots.json')
        actors = trace['actors']
        [subject] = trace['subjects']
        hp = subject['hp']
        self.assertEqual(hp[0][-1][1], hp[1][-1][1])
        primers, pairs, previous = set(), [], None
        for actor, seat, seq, raw in subject['hits']:
            x, y, t, u, _, *tail = struct.unpack('<4Hf5hBH', bytes.fromhex(raw))
            self.assertEqual([t, u], subject['target'])
            self.assertFalse(tail[-2])
            self.assertEqual(actor, actors[seat])
            index, parent, owner = born[x, y]
            if index == 22278:
                primers.add((x, y))
            if index == 22279:
                self.assertIn(parent, primers)
                self.assertEqual(born[parent], (22278, (0x111, actors[owner]), owner))
                self.assertEqual(previous, (22005, actor, seat, seq))
                self.assertIn(actor, [row[2] for row in hp[seat]])
                pairs.append((seat, seq))
            if index == 22005:
                self.assertEqual(parent, (0x111, actor))
                self.assertTrue(any(i == seat and 'KeyX' in keys and 'ArrowDown' in keys
                                    for _, i, keys in trace['keys']))
            previous = (index, actor, seat, seq)
        self.assertEqual(len(set(pairs)), 2)
        self.assertEqual(len(pairs), 2)
        seat, _ = pairs[0]
        history = hp[seat][-5:]
        for old, new in zip(history, history[1:]):
            self.assertGreater(old[1], new[1])
            self.assertEqual(new[2], actors[seat])
        self.assertEqual([row[1] for row in hp[seat ^ 1][-3:]], [row[1] for row in history[::2]])

    def test_straight_shots(self):
        """合并版平射分别与雷击分包、同包。另查另一席下射后由受体控制方发出雷击。"""
        trace, born = self.read_capture('at_spitfire_emp_straight.json')
        [subject] = trace['subjects']
        actors, hp = trace['actors'], subject['hp']
        self.assertTrue(any(seat == 0 and keys == ['KeyX'] for _, seat, keys in trace['keys']))
        self.assertTrue(any(seat == 1 and 'ArrowDown' in keys for _, seat, keys in trace['keys']))
        hits, primers = [], set()
        for actor, seat, seq, raw in subject['hits']:
            x, y, t, u, _, *tail = struct.unpack('<4Hf5hBH', bytes.fromhex(raw))
            self.assertEqual([t, u], subject['target'])
            self.assertFalse(tail[-2])
            self.assertEqual(actor, actors[seat])
            index, parent, owner = born[x, y]
            if index in (22004, 22005, 22278):
                self.assertEqual((parent, owner), ((0x111, actor), seat))
            if index == 22278:
                primers.add((x, y))
            if index == 22279:
                self.assertIn(parent, primers)
                self.assertEqual((owner, seat), (0, 0))
                self.assertEqual(born[parent], (22278, (0x111, actor), owner))
            hits.append((index, seat, seq))
        self.assertEqual([k for k, _, _ in hits], [
            22280, 22278, 22004, 22279, 22004, 22279, 22005, 22005, 22279, 22005, 22005,
        ])
        self.assertLess(hits[2][2], hits[3][2])
        self.assertEqual(hits[4][1:], hits[5][1:])
        self.assertEqual([seat for _, seat, _ in hits[6:9]], [1, 1, 0])
        self.assertEqual(hp[0][-1][1], hp[1][-1][1])
        self.assertEqual(hp[0][-1][1], 0)
        self.assertTrue(all(controller == actors[0] for view in hp for _, _, controller in view[1:]))




class MixedDelivery(unittest.TestCase):
    """用独立临时频道抓包复核普通弹、雷击及其各自的伤害通知。"""

    def test_touch_silver_delivery(self):
        """两席用技能环装银弹、施放 EMP。保留一次下射到第三份 14h 的全部原始消息。"""
        path = ROOT / 'docs/pvf-script/evidence/at_gunner_dispatch_touch_silver.json'
        data = json.loads(path.read_text())
        self.assertEqual(len(set(data['pids'])), 3)
        for seat, actor in enumerate(data['actors']):
            uses = [bytes.fromhex(b) for a, s, _, op, b in data['uses']
                    if (a, s, op) == (actor, seat, 0x19)]
            self.assertEqual([p[4] for p in uses], [30, 98])
            self.assertTrue(all(struct.unpack_from('<HH', p) == (0x111, actor) for p in uses))
            events = [(t, p['phase']) for t, s, changes in data['touches'] if s == seat
                      for p in changes if p['id'] == 2]
            self.assertEqual([v for _, v in events], ['start', 'move', 'end'] * 2)
            self.assertEqual(events[3][0], data['cast'][seat])
        self.assertTrue(any({p['id'] for p in touches} == {1, 3}
                            for _, _, touches in data['touches']))
        messages = data['messages']
        actor, seat = messages[0][:2]
        self.assertEqual(actor, data['actors'][seat])
        self.assertTrue(all(r[:2] == [actor, seat] for r in messages))
        self.assertEqual([r[3] for r in messages], [0x15, 0x13, 0x15, 0x17, 0x14, 0x13,
                                                   0x13, 5, 5, 0x14, 0x17, 0x14])
        born = {}
        for _, _, _, op, body in data['object_creation'] + messages:
            if op == 0x15:
                raw = bytes.fromhex(body)
                born[struct.unpack_from('<H', raw, 11)[0]] = (raw[17:21], raw[1:5])
        owner = struct.pack('<HH', 0x111, actor)
        self.assertEqual(born[22279][1], born[22278][0])
        for obj in (22278, 22005, 42006):
            self.assertEqual(born[obj][1], owner)
        raw = [bytes.fromhex(m[-1]) for m in messages]
        self.assertEqual(raw[3], born[22005][0])
        self.assertEqual(raw[10], born[42006][0])
        # 定点包 33 字节头部后的附加区以原受体双标识开头。
        target = raw[2][33:37]
        reports = []
        for obj, hit, damage in ((22005, 1, 4), (22279, 5, 9), (42006, 6, 11)):
            self.assertEqual(raw[hit][:8], born[obj][0] + target)
            self.assertEqual(raw[hit][22], 0)
            self.assertEqual(raw[damage][:8], raw[hit][:8])
            reports.append(struct.unpack_from('<ii', raw[damage], 26))
        for (_, before), (applied, after) in zip(reports, reports[1:]):
            self.assertGreater(applied, 0)
            self.assertEqual(before - after, applied)
        for series in data['hp']:
            self.assertIn([reports[-1][1], actor], [row[1:] for row in series])
        self.assertEqual(data['hp'][0][-1][1], data['hp'][1][-1][1])

    def test_mixed_authority(self):
        """跨席的可靠序号彼此独立，分别核对弹控发出的 17h 和目标控制席发出的两份 14h。"""
        path = ROOT / 'docs/pvf-script/evidence/at_gunner_dispatch_party.json'
        data = json.loads(path.read_text())
        self.assertEqual(len(set(data['pids'])), 3)
        self.assertTrue(any('KeyX' in keys and 'ArrowDown' in keys for _, _, keys in data['keys']))
        split = set()
        orders = set()
        for case in data['pairs']:
            parents = []
            for actor, seat, _, op, raw in case['creation']:
                msg = bytes.fromhex(raw)
                self.assertEqual((op, actor), (0x15, data['actors'][seat]))
                identity = struct.unpack_from('<HH', msg, 17)
                self.assertEqual(identity[0], 0xf000 + seat)
                parents.append((struct.unpack_from('<H', msg, 11)[0], identity,
                                struct.unpack_from('<HH', msg, 1)))
            bomb, bolt, bullet = parents
            self.assertEqual((bomb[0], bolt[0], bullet[0]), (22278, 22279, 22005))
            self.assertEqual(bolt[2], bomb[1])
            group = case['ordered']
            self.assertEqual([v[3] for v in group if v[3] != 0x17], [0x13, 0x14, 0x13, 0x14])
            orders.add(tuple(v[3] for v in group))
            shot, primary, strike, secondary = (v for v in group if v[3] != 0x17)
            self.assertEqual(bullet[2], (0x111, shot[0]))
            self.assertEqual([primary[0], secondary[0]], [strike[0]] * 2)
            split.add(shot[1] != strike[1])
            self.assertIn(strike[0], [m[2] for m in case['hp'][strike[1]]])
            for actor, seat, _, op, raw in group:
                self.assertEqual(actor, data['actors'][seat])
                if op == 0x17:
                    self.assertEqual((actor, struct.unpack('<HH', bytes.fromhex(raw))), (shot[0], bullet[1]))
            for hit, damage, src in [(shot, primary, bullet), (strike, secondary, bolt)]:
                h, d = bytes.fromhex(hit[-1]), bytes.fromhex(damage[-1])
                self.assertEqual((len(h), len(d)), (25, 40))
                self.assertEqual(struct.unpack_from('<4H', h), src[1] + tuple(case['target']))
                self.assertEqual(h[22], 0)
                self.assertEqual(d[:8], h[:8])
            hp = struct.unpack_from('<i', bytes.fromhex(primary[-1]), 30)[0]
            applied, after = struct.unpack_from('<ii', bytes.fromhex(secondary[-1]), 26)
            self.assertEqual(hp - after, applied)
            self.assertGreater(applied, 0)
            self.assertEqual(case['hp'][0][-1][1], case['hp'][1][-1][1])
        self.assertEqual(split, {False, True})
        self.assertIn((0x13, 0x17, 0x14, 0x13, 0x14), orders)
        self.assertIn((0x13, 0x14, 0x13, 0x14, 0x17), orders)


if __name__ == '__main__':
    unittest.main()
