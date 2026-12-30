"""按 Citris-60 的真实虚表和动作号验证脚本与特殊选招。"""
import json
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from reference_passive_action import PassiveActionMachine


class SpecialAttack(unittest.TestCase):
    """将外部场景和发包接口隔离，状态申请和开关保留原程序分支。"""

    def test_marve_destination(self):
        """从 501050 登记坐标，推进 5086C0 至 +5FC，再由 +2A0 核对唯一参数。"""
        for local in (False, True):
            m = PassiveActionMachine()
            vt = 0xE61AD4
            m.write(m.obj, vt)
            self.assertEqual([m.read(vt+i) for i in (0x648,0x5FC,0x618,0x60C,0x6B8)],
                             [0x501050,0x7EAA10,0x5009D0,0x7EAAB0,0x501C80])
            for offset, value in [(0xE8,0),(0xEC,0),(0x98,400),(0x9C,220)]:
                m.stub(m.read(vt+offset), 0, result=value)
            m.stub(0x4A8E70, 0, result=int(local))
            m.stub(0x5009D0, 1, 1)
            m.stub(0x4FC5B0, 5, 5)
            # 7EAA83 至 7EAA89 在提交后清除暂存向量。保留其内容供断言读取。
            m.skip(0x7EAA7A,0x7EAA8C)
            for dx, dy in [(0,0), (10,10), (-10,-10), (11,0), (0,-11), (-11,11)]:
                with self.subTest(local=local, dx=dx, dy=dy):
                    m.log.clear()
                    m.call(0x501050,m.obj,400+dx,220+dy)
                    self.assertEqual([m.read(m.obj+i) for i in (0x265C,0x2658,0x2664,0x2660)],
                                     [400+dx,220+dy,400,220])
                    m.write(m.obj+0x22DC,25)
                    m.call(0x5086C0,m.obj,m.slots,m.slots+4,0)
                    stopped = max(abs(dx),abs(dy)) <= 10
                    self.assertEqual([args[0] for pc,_,args in m.log if pc==0x5009D0],
                                     [25,13] if stopped else [25])
                    asks = [args for pc,_,args in m.log if pc==0x4FC5B0]
                    self.assertEqual(len(asks),int(stopped and local))
                    for state,vec,*flags in asks:
                        self.assertEqual((state,flags),(8,[0,0,0]))
                        ptr=m.read(vec+4)
                        self.assertEqual((m.read(vec+8)-ptr,m.read(ptr)),(4,3))

    def test_request_order(self):
        """原 4FC5B0 保存一份请求。普通选槽和目标回调同优先级，以后写入的参数为准。"""
        m = PassiveActionMachine()
        vt = 0xE61AD4
        m.write(m.obj, vt)
        m.write(m.obj + 0xB4, 0x211)
        m.stub(0x4A8E70, 0, result=1)
        self.assertEqual(m.read(vt + 0x2A0), 0x4FC5B0)
        for state, args in [(17, [400, 220]), (8, [3]), (8, [1])]:
            ptr = m.slots + 32
            m.write(m.slots, 0, ptr, ptr + 4 * len(args), ptr + 8)
            m.write(ptr, *args)
            m.call(0x4FC5B0, m.obj, state, m.slots, 0, 0, 0)
            self.assertEqual(m.read(m.obj + 0x484), state)
            self.assertEqual(m.read(m.obj + 0x498), 0)
            begin, end = [m.read(m.obj + off) for off in (0x48C, 0x490)]
            self.assertEqual([m.read(i) for i in range(begin, end, 4)], args)
            self.assertEqual(m.read(m.obj + 0x22DC), 0)

    def test_piper_damage(self):
        """把同一伤害送到三个最终虚表 +314。只隔离公共伤害计算，观察实际累计与锁存。"""
        for vt, real in [(0xE5744C, False), (0xE57B3C, False), (0xE5822C, True)]:
            m = PassiveActionMachine()
            m.write(m.obj, vt)
            m.stub(0x5074E0, 6, result=15001)
            self.assertEqual(m.read(vt + 0x678), 0x8787A0 if real else 0x509FB0)
            self.assertEqual(m.read(vt + 0x168), 0x877320 if real else 0x876670)
            for armed in (0, 1):
                m.write(m.obj + 0x300C, armed, 0)
                result = m.call(m.read(vt + 0x314), m.obj, *([0]*6))
                self.assertEqual(result, 0 if armed and real else 15001)
                self.assertEqual(m.read(m.obj + 0x3010), 15001 if real else 0)

    def test_goblin_notifications(self):
        """直接运行节日三种派生类的 +4。用通知 4 对照模式写入，检查 0Dh 和 0Fh 被父类跳过。"""
        for vt in (0xDFF15C, 0xDFF85C, 0xDFFF5C):
            m = PassiveActionMachine()
            m.write(m.obj, vt)
            m.stub(m.read(vt + 0x618), 1, 1)
            for message, expected in [(0x0D, []), (0x0F, []), (4, [[13]])]:
                m.log.clear()
                m.write(m.slots, message, 0, 0, 0)
                m.call(m.read(vt + 4), m.obj, m.slots)
                self.assertEqual([args for _, _, args in m.log], expected)

    def test_lugaru_target(self):
        """85FF70 保留两次取余、目标类型、高度和横距门。隔离公共移动、场景取值与请求提交。"""
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_EAX
        for allies, roll, dx, height, state, expect in [
            (0, 29, 99, 61, 6, True), (0, 30, 99, 61, 6, False),
            (1, 14, -99, 61, 7, True), (1, 15, -99, 61, 7, False),
            (0, 0, 100, 61, 6, False), (0, 0, 99, 60, 6, False),
            (0, 0, 99, 61, 5, False),
        ]:
            m = PassiveActionMachine()
            vt = 0xDFA4C4
            m.write(m.obj, vt)
            m.write(m.obj + 0x22DC, 4)
            m.write(m.obj + 0x2620, allies)
            m.write(m.obj + 0x2430, m.slots)
            m.write(m.slots, m.slots + 0x100)
            for k, argc, result in [(0x2C, 1, 1), (0xA0, 0, height), (0x98, 0, 400+dx), (0x23C, 0, state)]:
                dest = m.stop + 0x800 + k
                m.write(m.slots + 0x100 + k, dest)
                m.stub(dest, argc, result=result)
            m.stub(0x50B180, 0)
            m.stub(0x4A8E70, 0, result=1)
            m.stub(m.read(vt + 0x23C), 0, result=0)
            m.stub(m.read(vt + 0x98), 0, result=400)
            m.stub(0x92B830, 0, result=roll)

            def select_attack(cpu, pc, size, user):
                """第一次取余给 50，刚好跨过治疗分支。第二次仍使用本组随机数。"""
                cpu.reg_write(UC_X86_REG_EAX, 50)

            m.cpu.hook_add(UC_HOOK_CODE, select_attack, begin=0x86001E, end=0x86001E)
            m.stub(0x4FC5B0, 5, 5)
            m.stub(0x557BF0, 0)
            m.call(m.read(vt + 0x60C), m.obj)
            commands = [(a[0], m.read(m.read(a[1]+4))) for pc, _, a in m.log if pc == 0x4FC5B0]
            self.assertEqual(commands, [(8, 4)] if expect else [])

    def test_scope(self):
        """不从报告推断输入。逐槽确认两个方向均播放，原脚本及发令可能集合均不能写入该槽。"""
        from audit_monster_ai_112 import population, table, REPORT, SITES
        keys = population()
        records = table(REPORT)
        self.assertEqual(len(records), len(keys))
        self.assertEqual({(int(r[0]), int(r[2])) for r in records}, keys.keys())
        seen = {}
        for r in records:
            n, slot = int(r[0]), int(r[2])
            line, old = keys[n, slot]
            self.assertEqual(int(r[3]), line)
            self.assertEqual((r[7], r[12]), (old[7], old[11]))
            self.assertEqual(len(json.loads(r[26])[1]), 2)
            if r[4] == "脚本":
                self.assertEqual((r[5], r[9]), ("本版脚本未使用", "DF48A4"))
                ranks = set()
                for levels, role, path, values, files in json.loads(r[17]):
                    self.assertIn(path, files)
                    self.assertNotIn(slot, values)
                    ranks.update((rank, role) for rank in levels)
                self.assertEqual(ranks, {(k, j) for k in range(4) for j in (0, 2)})
                self.assertNotIn(slot, json.loads(r[19]))
                self.assertNotIn(str(slot), json.loads(r[21]))
                self.assertEqual(r[24], "null")
                seen[n] = int(r[20])
        self.assertEqual((len(seen), sum(seen.values())), (71, 650))
        sites = table(SITES)
        self.assertTrue({r[9] for r in records}.issuperset({r[1] for r in sites}))
        for pc in ("7AC4C5", "7AC5BB", "7EAA66", "867A6B", "7DADD9", "877B21"):
            self.assertTrue(any(r[4] == pc and "0x2a0]" in r[5] for r in sites), pc)


if __name__ == "__main__":
    unittest.main()
