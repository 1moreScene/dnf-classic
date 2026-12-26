"""树精丛林夜叉族。隔离执行 Citris-60 原指令，并运行地图和两席回放。"""
import os
import re
import struct
import subprocess
import unittest

from test_monster_slot_evidence import Archive, Constructors, ROOT, dispatch, registry
from test_sky_dragon import scene
from audit_skycastle_expellers import monster_rows


class JungleHunter(unittest.TestCase):
    """原版虚表和脚本是断言来源，战斗实现不生成预期。"""

    def test_templates(self):
        """核对工厂、攻击空槽及实际候选房的夜叉、艾力斯和波动猎手伽雷斯。"""
        pvf = Archive.open(ROOT/'dnf-client/Script.pvf')
        mobs, maps = (registry(pvf, kind) for kind in ('monster', 'map'))
        image = Constructors()
        counts = {200: 0, 201: 0, 50095: 0}
        for room in [*range(3201, 3253), 3255, 60009]:
            rows = monster_rows(pvf.read(maps[room]).decode('cp949', 'replace'))
            for index, _, auto, level, _, kind in rows:
                if index in counts:
                    counts[index] += 1
                    self.assertEqual(kind, '[normal]')
        self.assertEqual(counts, {200: 70, 201: 6, 50095: 6})
        for index, addresses, slots, ints in (
            (200, 'e17264 81ceb0 81dab0 81bc00', [0,4], [50]),
            (201, 'e16b6c 81d3f0 81da50 81bc00', [0,1,2], [50]),
            (50095, 'e1795c 81d140 81db10 81bc00', [0,4,5], [50,100,5000]),
        ):
            self.assertEqual(dispatch(image, index)[2:], addresses.split())
            vt = int(addresses.split()[0],16)
            self.assertEqual(image.read(vt+0x6ec),{200:0x81de90,201:0x81dd60,50095:0x81dfc0}[index])
            self.assertEqual(image.read(vt+0x6b4),0x81bd50)
            self.assertEqual(image.read(vt+0x5ec),0x81d930)
            self.assertEqual(image.read(vt+0x274),0x81d520 if index == 50095 else 0x81bd30)
            raw = pvf.read(mobs[index]).decode('cp949', 'replace')
            motion = raw.split('[attack motion]')[1].split('[/attack motion]')[0]
            self.assertEqual([i for i,p in enumerate(motion.split(chr(96))[1::2]) if p],slots)
            self.assertEqual(list(map(int,re.search(r'\[int data\]([^\[]+)',raw)[1].split())),ints)

    def test_projectile_counter(self):
        """执行 81D520 和 +1C0，检查 PTL、控制者、概率、严格时限及 STUCK 后续父调用。"""
        m,obj,_,calls,stub = scene()
        vt,source,body = 0xe1795c,0x2020000,0x2030000
        m.write(obj,vt)
        m.write(source,vt)
        m.write(source+0xc8,body)
        m.write(obj+0x3080,100)
        m.write(obj+0x30b4,5000)
        stub(m.read(vt+0x2c),1,1)
        request,submit = m.read(vt+0x2a0),m.read(vt+0x2a4)
        stub(request,5)
        stub(submit)
        stub(0x50a220,3)
        stub(0x557bf0)
        stub(0xbc3c70)
        stub(0x407070,1)
        for pc,slot in [(0x4a8e70,0),(0x92b830,4),(0xbc3b90,8)]:
            m.cpu.mem_write(pc,b'\xa1'+struct.pack('<I',body+slot)+b'\xc3')
        for ptl,ctrl,roll,delay,expected in [
            (0,1,99,5001,False),(1,0,99,5001,False),(1,1,99,5000,False),
            (1,1,99,5001,True),(1,1,100,5001,True)]:
            for stuck in [0,1]:
                calls.clear()
                m.write(body+0x78,ptl)
                m.write(body,ctrl,roll,delay)
                m.call(m.read(vt+0x274),obj,source,0,stuck)
                self.assertEqual(calls[-1],(0x50a220,source,0,stuck))
                self.assertEqual((submit,) in calls,expected)
                if expected:
                    self.assertEqual(m.read(next(c[1] for c in calls if c[0]==0x407070)),5)
                    self.assertEqual(next(c[1] for c in calls if c[0]==request),8)

    def test_jump_enabled(self):
        """81C620 的 150 是严格小于，且使用 X 轴绝对距离。"""
        m,obj,_,calls,stub = scene()
        vt,hero,hero_vt,slots,store=0xe16b6c,0x2020000,0x2030000,0x2040000,0x2050000
        m.write(obj,vt)
        m.write(obj+0x2430,hero)
        m.write(obj+0x3008,150)
        m.write(obj+0x2610,slots)
        m.write(hero,hero_vt)
        m.write(hero_vt+0x98,0x2060000)
        m.cpu.mem_write(0x2060000,bytes.fromhex('8b4104 c3'))
        stub(m.read(vt+0x98),0,500)
        m.write(0x1298bc8,store,0)
        m.write(store+0x44,store+0x100,store+0x200)
        stub(0x404540,1)
        for x,enabled in [(350,False),(351,True),(649,True),(650,False),(500,True)]:
            for jump in [0,1]:
                m.write(hero+4,x)
                m.write(obj+0x301d,jump)
                calls.clear()
                m.call(0x81c620,obj)
                self.assertEqual(any(c[0]==0x404540 for c in calls),enabled and jump==1)
                if not enabled or not jump:
                    self.assertEqual(m.read(store+0x100),store+0x100)
                    self.assertEqual(m.read(store+0x200),store+0x200)

    def test_spit(self):
        """81C0B0 到 81BF50 走真实判等和两道闩锁。记录附层及左右向的 +2CC 原实参。"""
        for right in [0,1]:
            m,obj,_,calls,stub = scene()
            vt,ani,effect,ptl=0xe16b6c,0x2020000,0x2030000,0x2040000
            m.write(obj,vt)
            for offset,count,result in [(0x100,0,ani),(0x3b0,1,effect),(0x108,1,0),(0x104,10,0),
                                        (0x2d4,1,ptl),(0x2cc,13,0),(0xcc,0,right),(0xa0,0,7),(0x118,4,0)]:
                stub(m.read(vt+offset),count,result)
            stub(0xad9bc0,1)
            for frame in [5,7,6,6,7]:
                m.write(ani+0xf8,frame)
                m.call(0x81c0b0,obj)
                shots = [c for c in calls if c[0]==m.read(vt+0x2cc)]
                self.assertEqual(len(shots),int(m.read(obj+0x300e)&255))
            self.assertEqual([c[1:3] for c in calls if c[0]==m.read(vt+0x104)],[(1000,effect)])
            self.assertEqual([c[1:] for c in shots],[(30003,0,ptl,0,80 if right else 70,0,57,4,0,0,0,0,0)])

    def test_rolling_target(self):
        """81C980 从首个角色取坐标，从当前目标取方向。截断于预警预测前，记录两个平面轴与高度。"""
        from unicorn import UC_HOOK_CODE
        m,obj,_,calls,stub = scene()
        vt,hero,target,room,ani = 0xe1795c,0x2020000,0x2030000,0x2040000,0x2050000
        m.write(obj,vt)
        m.write(obj+0xd4,room,ani)
        m.write(obj+0x2430,target)
        m.write(room+0x90,hero,hero+4)
        m.write(ani+0xf8,1)
        m.write(hero,vt,550,210)
        m.write(target,vt,300,240)
        m.write(obj+4,500,220)
        for offset,code in [(0x98,'8b4104 c3'),(0x9c,'8b4108 c3')]:
            m.cpu.mem_write(m.read(vt+offset),bytes.fromhex(code))
        stub(0x402180,0,5)
        stub(0x4a8e70,0,1)
        stub(0x92b830)
        stub(0x405400,1,hero)
        stub(m.read(vt+0x2c),1,1)
        stub(0x522b60,1)
        stub(m.read(vt+0x4b0),6)
        stub(m.read(vt+0x4c4),3)
        m.cpu.hook_add(UC_HOOK_CODE,lambda cpu,*args:cpu.emu_stop(),begin=0x81cb9e,end=0x81cb9e)
        for x,y,dx,dy,vx,vy in [(300,240,0,3,350,-10),(500,180,1,2,450,10)]:
            m.write(target+4,x,y)
            calls.clear()
            m.call(0x81c980,obj)
            self.assertIn((0x522b60,320),calls)
            self.assertIn((m.read(vt+0x4c4),dx,dy,0),calls)
            speeds=[(row[1],row[2]) for row in calls if row[0]==m.read(vt+0x4b0)]
            self.assertEqual(speeds,[(0,vx),(1,vy&0xffffffff)])

    def test_replay(self):
        """同一张 MAP 的控制席、观察席与实际 PVF 资源。"""
        program = os.environ.get('DNF_HUNTER_TEST_PROGRAM')
        cmd = [program] if program else [
            'cargo', '--config', 'profile.dev.package.dnf-game.opt-level=0', 'test',
            '--offline', '--locked', '-p', 'dnf-game', '--lib', '--',
        ]
        run = subprocess.run([*cmd, 'jungle_hunter', '--nocapture'], cwd=ROOT, stdout=subprocess.PIPE,
                             encoding='utf-8', errors='replace')
        self.assertEqual(run.returncode, 0, run.stdout)
        for name in ('ai', 'conditions', 'spit_peer', 'rolling_counter'):
            self.assertIn(f'::jungle_hunter_{name} ... ok',run.stdout)


if __name__ == '__main__':
    unittest.main()
