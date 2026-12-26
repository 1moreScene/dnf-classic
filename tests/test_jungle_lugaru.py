"""树精丛林的猫妖及信徒。直接执行本地 EXE 的目标检查、状态请求和定时回调。"""
from collections import Counter
import hashlib
import subprocess
import unittest
from reference_pvf import scene_revisions

from test_monster_slot_evidence import ROOT, Archive, Constructors, dispatch, registry
from test_sky_dragon import scene
from audit_skycastle_expellers import monster_rows


class JungleLugaru(unittest.TestCase):
    """原客户端的工厂和执行结果独立于 Rust 战斗实现。"""

    def test_sources(self):
        """只接受已核对的 PE 和正式 PVF，统计 MAP 行并保留普通摆放类型。"""
        for relative, digest in [
            ('raw-exe/DNF.exe', '93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a'),
            ('dnf-client/Script.pvf', '5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230'),
        ]:
            self.assertIn(hashlib.sha256((ROOT / relative).read_bytes()).hexdigest(), scene_revisions(digest))
        p = Archive.open(ROOT / 'dnf-client/Script.pvf')
        maps = registry(p, 'map')
        counts = Counter()
        for room in [*range(3201, 3253), 3255, 60009]:
            rows = monster_rows(p.read(maps[room]).decode('cp949', 'replace'))
            for index, *_, kind in rows:
                if index in (5001, 5002, 5003, 50000, 263, 50011):
                    self.assertEqual(kind, '[normal]')
                    counts[index] += 1
        self.assertEqual(counts, {5001:16, 5002:33, 5003:15, 50000:75, 263:6, 50011:1})
        exe = Constructors()
        for index, name, table, update, switch, ai, contact in [
            (5001,'CNLugaru','df8fdc','85bde0','85c9b0','85b530',0x85c600),
            (5002,'CNBlackLugaru','df9dd4','853ac0','854d30','854540',0x8545e0),
            (5003,'CNWhiteLugaru','dfa4c4','85f400','85fe30','85ff70',0x85f830),
            (50000,'CNGardener_Ral','df96cc','85bde0','85c9b0','85b530',0x85c600),
            (263,'CNCraxy','e2213c','8336a0','8343b0','8356d0',0x507fa0),
            (50011,'CNEvangelistOfTwilight','e2448c','8336a0','834b70','7b9d50',0x835730),
            (56415,'CNEvangelistOfTwilight','e2448c','8336a0','834b70','7b9d50',0x835730),
        ]:
            label, _, *addresses = dispatch(exe, index)
            self.assertEqual([label, *addresses], [name, table, update, switch, ai])
            self.assertEqual(exe.read(int(table, 16)+0x268), contact)
        for key, routines in {
            'FOX_ATK': [0x85c9b0,0x854d30,0x85fe30],
            'HOLD': [0x85c090,0x853e50,0x85eca0],
            'FOX_BITE_LOOP': [0x85bbe0,0x8538c0,0x85eaa0],
            'FOX_CURE': [0x85ef20],
        }.items():
            for f in routines:
                self.assertIn(key, [bytes(exe.cpu.mem_read(int(arg,16),64)).decode('utf-16le','ignore').split('\0')[0]
                                    for _, op, arg in exe.code(f) if op=='push' and arg.startswith(('0xd','0xe')) and len(arg)==8])

    def test_claws(self):
        """隔离执行三个 +194 的第 3 帧判断，重复经过同一帧时不应再次清命中记录。"""
        from unicorn.x86_const import UC_X86_REG_ESI, UC_X86_REG_EAX, UC_X86_REG_ESP
        m, obj, _, calls, stub = scene()
        ani = 0x2020000
        stub(0x43e6f0)
        for table, site in [(0xdf8fdc,0x85be4f),(0xdf9dd4,0x853b2f),
                            (0xdfa4c4,0x85f5a2),(0xdf96cc,0x85be4f)]:
            self.assertEqual(m.read(table+0x1ac),0x43e6f0)
            m.write(obj,table)
            m.write(obj+0x3008,0)
            calls.clear()
            for frame, count in [(2,0),(3,1),(3,1),(5,1)]:
                m.write(ani+0xf8,frame)
                m.cpu.reg_write(UC_X86_REG_ESI,obj)
                m.cpu.reg_write(UC_X86_REG_EAX,ani)
                m.cpu.reg_write(UC_X86_REG_ESP,m.stack)
                m.cpu.emu_start(site-0x17,site+13,count=30)
                self.assertEqual(calls,[(0x43e6f0,)]*count)

    def test_white_target(self):
        """执行 85F960，隔离 HP、场景索引、随机源和状态出口。"""
        m, obj, _, calls, stub = scene()
        vt, world, data, ally = 0xdfa4c4, 0x2020000, 0x2030000, 0x2040000
        m.write(obj, vt)
        m.write(obj+0xd4, world)
        m.write(world+0x10, data, data+4)
        m.write(ally, vt)
        stub(0x51cc50, 2)
        stub(0xc5ba03)
        stub(m.read(vt+0x2c), 1, 1)
        stub(m.read(vt+0x1d0), 0, 1)
        stub(m.read(vt+0x244), 0, 101)
        stub(m.read(vt+0x40), 0, 100)
        stub(m.read(vt+0x44), 0, 10000)
        stub(0x4a8e70, 0, 1)
        stub(0x407070, 1)
        send = m.read(vt+0x2a0)
        stub(send, 5)
        m.cpu.mem_write(m.read(vt+0x240), bytes.fromhex('8b4104 c3'))
        m.cpu.mem_write(m.read(vt+8), bytes.fromhex('8b4108 c20800'))
        m.cpu.mem_write(0x92b830, b'\xa1'+(obj+12).to_bytes(4,'little')+b'\xc3')
        for target, hp, dist, draw, condition, count, cast in [
            (ally,49,300,70,2,3,True), (ally,50,300,70,2,3,False),
            (ally,49,301,70,2,3,False), (ally,49,300,69,2,3,False),
            (ally,0,300,70,2,3,False), (ally,49,300,70,2,0,False),
            (obj,49,0,70,2,3,False), (obj,49,0,70,1,3,True),
        ]:
            calls.clear()
            m.write(data, target)
            m.write(target+4, hp)
            m.write(obj+8, dist, draw)
            m.write(obj+0x261c, condition)
            m.write(obj+0x3020, count)
            m.call(0x85f960, obj)
            self.assertEqual([a[1] for a in calls if a[0]==send], [8] if cast else [])
            self.assertEqual(m.read(obj+0x3020), count-int(cast))

    def test_twilight(self):
        """835730 先选目标再走 507FA0，后者始终收到原始 STUCK 参数。"""
        m, obj, _, calls, stub = scene()
        vt, target = 0xe2448c, 0x2020000
        m.write(obj, vt)
        m.write(target, vt)
        m.cpu.mem_write(m.read(vt+0x23c), bytes.fromhex('8b4104 c3'))
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
        m.cpu.mem_write(0x4a8e70, bytes.fromhex('8b4108 c3'))
        m.cpu.mem_write(0x92b830, b'\xa1'+(obj+12).to_bytes(4,'little')+b'\xc3')
        stub(m.read(vt+0x2c), 1, 1)
        stub(m.read(vt+0x40), 0, 0x111)
        stub(m.read(vt+0x44), 0, 22)
        stub(0x407070, 1)
        stub(0x557bf0)
        stub(0x507fa0, 3)
        send = m.read(vt+0x2a0)
        stub(send, 5)
        for state, slot, control, roll, stuck, fire in [
            (8,0,1,29,1,True),(8,0,1,30,0,False),(8,0,1,100,0,True),
            (8,0,0,29,0,False),(8,1,1,29,0,False),(0,0,1,29,0,False),
        ]:
            calls.clear()
            m.write(obj+4, state, control, roll)
            m.write(obj+0x20dc, slot)
            m.call(m.read(vt+0x268), obj, target, 0, stuck)
            self.assertEqual([a[1] for a in calls if a[0]==send], [19] if fire else [])
            self.assertEqual(calls[-1], (0x507fa0,target,0,stuck))

    def test_timer(self):
        """执行 578EA0 的到期和脉冲顺序，最后一次脉冲可在到期更新发生。"""
        m, obj, _, calls, stub = scene()
        vt = 0xe795ac
        m.write(obj, vt)
        m.write(obj+0x40, 10000)
        m.write(obj+0x60, 1, 999, 0)
        for f in [0xbc3b90, 0x402180]:
            m.cpu.mem_write(f, bytes.fromhex('8b01 c3'))
        self.assertEqual(m.read(vt+4), 0x835a90)
        self.assertEqual(m.read(vt+0x88), 0x833bf0)
        stop = m.read(vt+0x64)
        stub(stop,1)
        stub(0x833bf0)
        for when, last in [(999,0),(1000,1000),(1999,1000),(2000,2000),(7500,7500),(10000,10000)]:
            m.write(obj+8,when)
            calls.clear()
            m.call(0x578ea0,obj)
            self.assertEqual(m.read(obj+0x68),last)
            self.assertEqual(calls, ([(stop,0)] if when==10000 else []) + ([(0x833bf0,)] if when==last else []))

    def test_twilight_attachment(self):
        """834B70 消费两个目标标识，直接核对原调用传入的寿命、间隔、攻击力及双方指针。"""
        m, obj, _, calls, stub = scene()
        vt, target, args, data, fire = 0xe2448c, 0x2020000, 0x2030000, 0x2040000, 0x2050000
        m.write(obj, vt)
        m.write(target, vt)
        m.write(args+4, data)
        m.write(data, 0x111, 22)
        m.write(fire, 0xe795ac)
        stub(m.read(vt+0x60))
        stub(0x51cc50, 2, target)
        stub(m.read(vt+0x68))
        stub(0x401e80, 1, fire)
        m.cpu.mem_write(0x401e85,b'\xc3')
        stub(0x835b90, 3, fire)
        attach = m.read(0xe795ac+0x50)
        stub(attach,7)
        m.call(0x834b70, obj, 19, args, 0, 0)
        self.assertIn((0x51cc50,0x111,22),calls)
        self.assertEqual(calls[-2:],[(0x835b90,10000,999,20),(attach,target,obj,0,0,0,0xffffffff,0)])

    def test_twilight_object(self):
        """833BF0 的 +CC 取受体朝向。隔离碰撞框存储和 15 出口，检查对象创建的原参数。"""
        m, obj, _, calls, stub = scene()
        vt, target, fields, data, fire = 0xe2448c, 0x2020000, 0x2030000, 0x2040000, 0x2050000
        m.write(obj, vt)
        m.write(target, vt)
        m.write(fire, 0xe795ac, target)
        m.write(fire+0x38, obj)
        m.write(fire+0x70, 20, 0, 999)
        m.write(0x1298bc8, fields)
        m.write(fields+0x44, data, data+0x100)
        m.cpu.mem_write(0x4a8e70,bytes.fromhex('8b4104 c3'))
        m.cpu.mem_write(m.read(vt+0xcc),bytes.fromhex('8b4108 c3'))
        for idx,value in [(0x98,200),(0x9c,140),(0xa0,20),(0xf0,85)]:
            stub(m.read(vt+idx),0,value)
        m.cpu.mem_write(0x46ff00,bytes.fromhex('c7410401000000 c7410c02000000 c7411403000000 c3'))
        m.cpu.mem_write(0x402180,bytes.fromhex('8b01 c3'))
        for f,count,value in [(0x6be920,4,fields),(0x4fa3a0,12,0)]:
            stub(f,count,value)
            m.cpu.mem_write(f+5,b'\xc3')
        stub(0x470250)
        for control,right in [(0,1),(1,0),(1,1)]:
            calls.clear()
            m.write(target+4, control, right)
            m.call(0x833bf0, fire)
            self.assertEqual([c for c in calls if c[0]==0x4fa3a0],
                             [(0x4fa3a0,obj,42004,20,0,0,0,right,0,0,fields,0,0)] if control else [])
            self.assertEqual([c[-1] for c in calls if c[0]==0x6be920],[0] if control else [])

    def test_game(self):
        """执行共用的章鱼、猫妖抓取以及治疗和定时火伤收发测试。"""
        subprocess.run(['cargo', '--config', 'profile.dev.package.dnf-game.opt-level=0',
                        'test', '--offline', '--locked', '-p', 'dnf-game', '--lib', '--',
                        'jungle_lugaru', 'monster_attack_sync', 'temple_starfish_pounce'],
                       cwd=ROOT, check=True)


if __name__ == '__main__':
    unittest.main()
