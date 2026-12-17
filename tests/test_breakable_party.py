"""两个独立客户端、真实频道和 NUDP 回环，客端只通过网络接收物件状态。"""
import os
import unittest

import test_active_status_party as party
from test_active_status_party import build_test_program, return_to_selection


class BreakableParty(unittest.TestCase):
    """沿用状态测试的临时证书、端口、数据库和入场事件。"""

    setUp = party.ActiveStatusParty.setUp
    start = party.ActiveStatusParty.start
    stop = party.ActiveStatusParty.stop
    tearDown = party.ActiveStatusParty.tearDown
    player = party.ActiveStatusParty.player
    room = party.ActiveStatusParty.room
    run_room = party.ActiveStatusParty.run_room
    run_actor = party.ActiveStatusParty.run_actor

    def peer(self, login=True):
        """在并行编译时为测试账号注册和登录留足时间，游戏内的同步期限保持原值。"""
        connection = party.ActiveStatusParty.peer(self, login)
        connection.sock.settimeout(35)
        return connection

    @classmethod
    def setUpClass(cls):
        """预建客户端，允许复用本轮 Cargo 输出的测试程序。"""
        cls.program = os.environ.get("DNF_BREAKABLE_TEST_PROGRAM") or build_test_program()

    def test_breakable_devices(self):
        """固定普通副本的 17 个机关模板，比较连续三轮控制端命中后的双方现场。"""
        accounts = [self.player(name, False) for name in ("城镇队长", "城镇队员")]
        _, host, guest, wait, shot, status, sync = self.room()
        def devices(phase):
            """偶数轮只预置相同攻击资料，奇数轮只有房主输入命中。"""
            return dict(type="fixture_devices", phase=phase)
        tick = dict(type="tick", milliseconds=16)
        advance = dict(type="tick", milliseconds=10000)
        for i, (effect, tag) in enumerate([(12, "[haste]"), (13, "[bless]"), (15, "[confuse]")]):
            host += [devices(2*i), wait(member_status=tag), devices(2*i+1), shot("created"+str(i)),
                     status(effect), sync, *([wait(member_status="[poison]")] if i==0 else []),
                     tick, tick, shot("hit"+str(i)), advance, tick, tick, shot("end"+str(i))]
            guest += [devices(2*i), status(effect), sync, wait(member_status=tag),
                      *([wait(member_object=30095)] if i==0 else []), shot("created"+str(i)),
                      *([status(2), sync] if i==0 else []), tick, shot("hit"+str(i)), advance, tick, tick, shot("end"+str(i))]
        host += [wait(party_size=1)]
        guest += return_to_selection()
        a, b = self.run_room(self.program, accounts, host, guest)
        for name in ("hit0", "end0", "hit1", "end1", "hit2", "end2"):
            left, right = (log[name]["dungeon"]["device_states"] for log in (a, b))
            self.assertEqual(left, right, name)
            rows = {row[1]: row for row in left}
            self.assertEqual(set(rows), {240, 818, 1026, 1015, 8496, *range(1036, 1048)}
                             if name.endswith("0") else {240, 818, 1026})
            if name == "hit0":
                self.assertTrue(all(row[2] > 0 for row in left if row[1] not in (240,818,1026)))
                self.assertIn(30095, a["created0"]["dungeon"]["passive_objects"])
                self.assertIn(30095, b["created0"]["dungeon"]["others"][0]["passive_objects"])
            if name == "end2":
                self.assertFalse(rows[1026][4])
                self.assertEqual(rows[240][5], 1)

    def test_breakable_device_attacks(self):
        """各个有攻击能力的龙头和碉堡各发一次，检查队员实收的火焰动作、气体、能量球和投掷物。"""
        accounts = [self.player(name, False) for name in ("城镇队长", "城镇队员")]
        _, host, guest, wait, shot, status, sync = self.room()
        mount = dict(type="fixture_devices", phase=6)
        host += [mount, wait(member_status="[haste]"), dict(type="fixture_devices", phase=7),
                 status(12), sync, wait(member_status="[bless]"), dict(type="fixture_devices", phase=8),
                 sync, shot("side"), dict(type="fixture_devices", phase=9),
                 sync, shot("attacks"), wait(party_size=1)]
        guest += [mount, status(12), sync, wait(member_status="[haste]"),
                  status(13), sync, wait(device_rows=11), sync, shot("attacks"), *return_to_selection()]
        left, right = (log["attacks"]["dungeon"] for log in self.run_room(self.program, accounts, host, guest))
        for side in (left, right):
            rows = {row[1]: row[0][1] for row in side["device_states"]}
            events = side["device_events"]
            for index, children in {
                1015: {1048, 42001, 40001, 30021}, 8496: {1048, 42001, 40001, 30021},
                1037: {0}, 1041: {0}, 1045: {0},
                1038: {30082}, 1042: {30082}, 1046: {30083},
                1039: {48023, 48025}, 1043: {48023, 48025}, 1047: {48023, 48025},
            }.items():
                with self.subTest(controller=side["controller"], index=index):
                    self.assertTrue(any(row == rows[index] and child in children
                                        for row, child in events), events)
        self.assertEqual(left["device_events"], right["device_events"])

    def test_breakable_gate_keepers(self):
        """两种看门机关只给队长提供完成的击杀计数，校验 05 开门与通行状态。"""
        accounts = [self.player(name, False) for name in ("城镇队长", "城镇队员")]
        _, host, guest, wait, shot, status, sync = self.room()
        mount = dict(type="fixture_devices", phase=11)
        host += [mount, shot("before"), wait(member_status="[haste]"), dict(type="fixture_devices", phase=12),
                 status(13), sync, shot("after"), wait(party_size=1)]
        guest += [mount, shot("before"), status(12), sync, wait(member_status="[bless]"),
                  shot("after"), *return_to_selection()]
        for log in self.run_room(self.program, accounts, host, guest):
            for key, opened in [("before", False), ("after", True)]:
                states = log[key]["dungeon"]["gate_keepers"]
                self.assertEqual({i: flag for _, i, flag in states}, {30397: opened, 30398: opened})

    def test_breakable_vehicle_repair(self):
        """只给房主的载具预置损伤，CNCraxy 自行决策，两端核实 05、0C 和恢复量。"""
        accounts = [self.player(name, False) for name in ("城镇队长", "城镇队员")]
        _, host, guest, wait, shot, status, sync = self.room()
        mount = dict(type="fixture_devices", phase=10)
        tick = dict(type="tick", milliseconds=16)
        advance = dict(type="tick", milliseconds=5000)
        start = dict(type="tick", milliseconds=7100)
        sample = dict(type="tick", milliseconds=1000)
        host += [start, wait(member_status="[haste]"), mount, tick, status(12), sync, shot("repair"),
                 wait(member_status="[bless]"), sample, shot("conditions"), status(13), sync,
                 wait(member_status="[confuse]"), advance, tick, status(2), sync,
                 wait(member_status="[poison]"), shot("healed"), status(15), sync, wait(party_size=1)]
        guest += [start, mount, status(12), sync, wait(member_status="[haste]"), tick, shot("repair"),
                  status(13), sync, wait(member_status="[bless]"), sample, shot("conditions"),
                  status(15), sync, wait(member_status="[poison]", controlled_monster=270), advance, tick,
                  shot("healed"), status(2), sync, wait(member_status="[confuse]"), *return_to_selection()]
        a, b = self.run_room(self.program, accounts, host, guest)
        def devices(log, name):
            """只读实际战斗场景中的怪物。"""
            return {m["index"]: m for m in log[name]["dungeon"]["battle"]["monsters"]}
        self.assertNotEqual(devices(a, "repair")[270]["master"], devices(a, "healed")[270]["master"])
        self.assertEqual(devices(a, "healed")[270]["master"], devices(b, "healed")[270]["master"])
        # 五秒跨越控制权检查，两端都必须走完恢复时钟。确认双方均提交后再取样。
        for log in (a, b):
            first = devices(log, "repair")
            final = devices(log, "healed")
            self.assertIn("Repair", first[263]["state"])
            self.assertEqual(devices(log, "conditions")[270]["ai_condition"], [0, 0])
            hp = first[270]["max_hp"]
            # 角色等候队友期间也会过帧，首份 0C 可能已发放一帧恢复。
            self.assertLess(first[270]["hp"], hp * 0.3)
            self.assertGreaterEqual(first[270]["hp"], hp // 10)
            self.assertEqual(final[270]["hp"], hp // 10 + int(hp * 0.3), (first[270], final[270]))

    def test_breakable_tombstone(self):
        """只给控制端设置半血，传教士自行进入施法。两端比对雨区及首块墓碑。"""
        accounts = [self.player(name, False) for name in ("城镇队长", "城镇队员")]
        _, host, guest, wait, shot, status, sync = self.room()
        mount = dict(type="fixture_devices", phase=13)
        host += [mount, wait(member_status="[haste]"), dict(type="advance_to_monster_object", index=20015),
                 shot("rain"), status(13), sync, wait(party_size=1)]
        guest += [mount, status(12), sync, wait(member_status="[bless]"), shot("rain"), *return_to_selection()]
        a, b = self.run_room(self.program, accounts, host, guest)

        def rain(log):
            """只取真实实例及网络身份，忽略同一怪物之前投出的飞刀。"""
            caster, = log["rain"]["dungeon"]["battle"]["monsters"]
            self.assertEqual(caster["index"], 50012)
            self.assertEqual(caster["ai_condition"], [0, 0])
            return [row for row in caster["object_rows"] if row[1] in (20014, 20015)]
        left, right = rain(a), rain(b)
        self.assertEqual([(r[1], r[3]) for r in left], [(20014, 10), (20015, 10)])
        self.assertEqual(left, right)

    def test_breakable_fairy(self):
        """固定一次精灵分配，队长击碎，队员通过实际对等通知取得祝福。"""
        accounts = [self.player(name, False) for name in ("城镇队长", "城镇队员")]
        _, host, guest, wait, shot, status, sync = self.room()
        mount = dict(type="fixture_breakable")
        tick = dict(type="tick", milliseconds=16)
        settle = [tick] * 55 + [shot("landed")]
        host += [mount, wait(member_status="[haste]"), dict(mount, **{"break": True}),
                 tick, tick, tick, sync, wait(member_status="[bless]"), shot("active"), *settle,
                 status(15), sync, wait(party_size=1)]
        guest += [mount, shot("before"), status(12), wait(member_status="[bless]"),
                  tick, shot("active"), *settle, wait(member_status="[confuse]"), sync, *return_to_selection()]
        a, b = self.run_room(self.program, accounts, host, guest)
        self.assertNotIn("[bless]", b["before"]["dungeon"]["statuses"])
        before = b["before"]["dungeon"]["map_passives"]
        barrel = max(row[0][1] for row in before if row[1] == 221)
        values = []
        self.assertFalse(b["before"]["dungeon"]["battle"]["ground"])
        for log in (a, b):
            room = log["active"]["dungeon"]
            air, = room["battle"]["ground"]
            ground, = log["landed"]["dungeon"]["battle"]["ground"]
            self.assertEqual(air[0], ground[0])
            self.assertGreater(air[1][2], 0)
            self.assertEqual(ground[1][2], 0)
            self.assertNotEqual(air[1][:2], ground[1][:2])
            self.assertNotIn(barrel, [row[0][1] for row in room["map_passives"]])
            self.assertNotIn(2510, room["passive_objects"])
            self.assertTrue(any(path.lower().endswith("/blessfairydestroy.ani")
                                for path in room["detached_animations"]), room["detached_animations"])
            for actor in (room, room["others"][0]):
                buffs = actor["statuses"]["[bless]"]
                self.assertEqual(len(buffs), 1)
                self.assertEqual(buffs[0]["level"], 15)
                values.append(buffs[0])
        self.assertEqual(a["landed"]["dungeon"]["battle"]["ground"],
                         b["landed"]["dungeon"]["battle"]["ground"])
        for value in values[1:]:
            for key in ("level", "duration", "parameters", "source"):
                self.assertEqual(value[key], values[0][key], key)


if __name__ == "__main__":
    unittest.main()
