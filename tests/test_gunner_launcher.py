"""核对男枪炮师学习入口、指令、脚本消费者及逐包字节。游戏与客户端测试使用同一 cargo 进程。"""
import json
from pathlib import Path
import subprocess
import struct
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0,str(ROOT/'tools'))
from gunner_launcher_evidence import collect, files, sha, cannon_layers
from gunner_launcher_resources import dependencies
from gunner_common_evidence import Archive
from reference_physics_exe import OriginalPhysics
from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_ECX, UC_X86_REG_EDI, UC_X86_REG_ESI, UC_X86_REG_ESP


class Launcher(unittest.TestCase):
    """原脚本与原指令隔离执行，对比固定证据和安装包。"""

    @classmethod
    def setUpClass(cls):
        """整个套件只映射原始和项目 PVF 各一次。"""
        rows, cls.data=collect()
        cls.rows={i['id']:i for i in rows}
        cls.outputs=files(rows,cls.data)

    def test_scope(self):
        """只看普通转职的第三列会漏掉两个觉醒；CHR 与导师入口另外逐项核对。"""
        for path,body in self.outputs.items():
            self.assertEqual(body,path.read_text(encoding='utf8'),path)
        self.assertEqual(self.data['names'],['枪炮师','狂暴者'])
        for group,expected in [('转职',[17,21,34,36,39,40,41,44,45,52,62,71,73,74,75,88,89,92,173]),
                               ('偷学',[2,11,42]), ('觉醒',[54,65])]:
            self.assertEqual(sorted(k for k,v in self.rows.items() if v['group']==group),expected)
        self.assertEqual(self.data['teachers']['27'],[2,11,40,42])
        self.assertEqual(self.data['awakening'],[[65,1]])
        grants=dict(self.data['growth'])
        self.assertEqual({k:grants[k] for k in (44,92,173)},{44:1,92:1,173:1})
        for k,maximum in [(54,20),(65,10)]:
            row=self.rows[k]
            self.assertFalse(any(row['maximum']))
            self.assertEqual(row['second'][4],maximum)
            self.assertEqual(row['awakening'],[1])
        self.assertEqual(self.rows[54]['prereqs'],[39,5,45,5])

    def test_registers(self):
        """原 6FD550、70B370 与 5BC2C0 输入改变后逐项检查实际写出的数据。"""
        cancel=self.data['availability']['2']['cancel']
        for passive,skills in [(16,[12]),(17,[13,36]),(25,[14]),(74,[73]),(88,[40]),(89,[39])]:
            self.assertEqual(cancel[str(passive)],skills)
        off,low,high,changed=self.data['masteries']
        self.assertFalse(off['mp_bits'])
        for sample in (low,high,changed):
            self.assertEqual(sample['after']['54'],2)
            for k in ['12','40']:
                self.assertEqual(sample['after'][k],sample['initial'][k])
        self.assertLess(high['mp_bits']['36'],low['mp_bits']['36'])
        self.assertNotIn('73',low['mp_bits'])
        self.assertNotIn('36',changed['mp_bits'])
        self.assertEqual(changed['mp_bits']['73'],low['mp_bits']['36'])
        self.assertEqual(changed['after']['73'],2)
        a,b,c,d=[s['values'] for s in self.data['armor']]
        self.assertNotEqual(a,b)
        self.assertNotEqual(b,c)
        self.assertEqual(c,d)

    def test_cannon(self):
        """原 6005B0 与 6FDF20 检查满蓄分流、传输字节数及枪口参数。"""
        self.assertEqual(self.data['callbacks'],{'DF2844+2FC':'4F8D60','D7D4AC+194':'600430',
            'D7D4AC+268':'600550','D7D4AC+288':'600580','D7D4AC+374':'6005B0'})
        for i,row in enumerate(self.data['cannon_data']):
            full=i>=3
            self.assertEqual(row['consumed'],7)
            self.assertEqual(row['full'],int(full))
            self.assertEqual(row['life'],[251,345,777][i%3])
            self.assertEqual(row['normal' if full else 'explosion'],0)
            self.assertEqual(row['explosion' if full else 'normal'],[107,162,212][i%3])
        g=self.data['geometry']['2']
        self.assertEqual(g['frames'],[2,3])
        self.assertEqual(g['cannon'],[[148,0,104],[146,0,56]])
        self.assertEqual(g['steyr'],[170,65])
        self.assertEqual(g['flame'],[22204,176,88])
        self.assertEqual(g['explosion'],22218)

    def test_flame_binding(self):
        """执行原 13、36 的定点创建、第二组标识写入、随动和固定落点，替换技能号与对象查询。"""
        m = OriginalPhysics()
        stack = m.stop + 0x5000
        m.write_i(m.obj + 8, m.table)
        m.write_i(m.owner, m.owner_table)
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01c3'))
        self.assertEqual(m.read_i(0xdf2844 + 0x2cc), 0x4fa8f0)
        for i, offset in enumerate([0x98, 0x9c, 0xa0, 0xcc, 0x40, 0x44]):
            addr = m.code + 0x400 + i * 16
            m.write_i(m.owner_table + offset, addr)
            m.cpu.mem_write(addr, b'\xa1' + struct.pack('<I', m.owner + 4 + i * 4) + b'\xc3')
        # 仅替代原虚表 +24 的写 WORD 接口，记录写入顺序。
        m.write_i(0x108c6e8, m.owner)
        m.write_i(m.owner_table + 0x24, m.code + 0x500)
        m.cpu.mem_write(m.code + 0x500, bytes.fromhex('8b44240466ab c20400'))
        for skill, female, index, dx, dz in [
            (13, 0, 22201, 161, 78), (36, 0, 22204, 176, 88),
            (13, 1, 22201, 144, 65), (36, 1, 22204, 158, 60),
        ]:
            for right in (0, 1):
                m.write_i(m.owner + 0x3414, skill)
                m.write_i(m.owner + 0x2414, female)
                m.cpu.mem_write(m.owner + 4, struct.pack('<6i', 405, 190, 4, right, 0x111, 7))
                m.cpu.reg_write(UC_X86_REG_ESI, m.owner)
                m.cpu.reg_write(UC_X86_REG_EDI, m.owner + 0x3414)
                m.cpu.reg_write(UC_X86_REG_ESP, stack)
                m.cpu.reg_write(UC_X86_REG_EBP, stack + 0x100)
                m.cpu.emu_start(0x71065f, 0x71070b, count=100)
                frame = m.cpu.reg_read(UC_X86_REG_ESP) - 8
                m.cpu.reg_write(UC_X86_REG_EBP, frame)
                m.cpu.reg_write(UC_X86_REG_ESP, frame - 0x10)
                m.cpu.reg_write(UC_X86_REG_EDI, m.owner)
                m.cpu.emu_start(0x4fa927, 0x4faa21, count=100)
                sp = m.cpu.reg_read(UC_X86_REG_ESP)
                x = 405 + (dx if right else -dx)
                parent = m.owner if skill == 36 else 0
                self.assertEqual(struct.unpack('<8i', m.cpu.mem_read(sp, 32)),
                                 (m.owner, index, 0, x, 190, 4 + dz, right, parent))
                m.cpu.reg_write(UC_X86_REG_EBP, sp - 8)
                m.cpu.reg_write(UC_X86_REG_ESP, sp - 0x100)
                m.cpu.reg_write(UC_X86_REG_EDI, m.vector + 0x40)
                m.cpu.emu_start(0x4fa49b, 0x4fa4f1, count=100)
                self.assertEqual(struct.unpack('<2H', m.cpu.mem_read(m.vector + 0x40, 4)),
                                 (0x111, 7) if parent else (0xffff, 0))
                # 第二组用错开的位置建立绑定，核对三轴基准来自接收时刻的父对象。
                for origin, moved in [((405, 190, 4), (x - 3, 198, 15 + dz)),
                                      ((407, 191, 6), (x - 5, 197, 13 + dz))]:
                    m.cpu.mem_write(m.owner + 4, struct.pack('<3i', *origin))
                    m.cpu.mem_write(m.vector, struct.pack('<3f', x, 190, 4 + dz))
                    m.cpu.mem_write(stack, struct.pack('<II', m.stop, parent))
                    m.cpu.reg_write(UC_X86_REG_ESP, stack)
                    m.cpu.reg_write(UC_X86_REG_ECX, m.obj)
                    m.cpu.emu_start(0x521b70, m.stop, count=500)
                    m.cpu.mem_write(m.owner + 4, struct.pack('<3i', 402, 198, 15))
                    m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
                    m.cpu.emu_start(0x522d96, 0x522dfa, count=300)
                    self.assertEqual(struct.unpack('<3f', m.cpu.mem_read(m.vector, 12)),
                                     moved if parent else (x, 190, 4 + dz))

    def test_cannon_layers(self):
        """核对三档特效实际经过的 51F090 登记次序，第三张枪口动画排在来源前。"""
        self.assertEqual(cannon_layers(), [[0], [0], [0, 0, 1]])

    def test_resources(self):
        """逐个检查脚本、实际 IMG/WAV 分包及原包未提供的音效，禁止以别的音效替代。"""
        root=ROOT/'dnf-client'
        pvf=Archive.open(root/'Script.pvf')
        images=json.loads((root/'gunner-launcher-resources.json').read_text())
        audio=json.loads((root/'gunner-launcher-audio.json').read_text())
        scripts={s['path']:s['sha256'] for s in images['scripts']}
        for path in dependencies(pvf):
            self.assertEqual(scripts[path],sha(pvf.read(path)),path)
        for pack in images['packages']+audio['packages']:
            path=root/(pack.get('output') or pack['path'])
            self.assertEqual(sha(path.read_bytes()),pack['sha256'],path)
        self.assertEqual(audio['missing_roots'],['DIFFUSION_GUN_EX'])
        for tag in ['DIFFUSION_GUN_CHARGE','CANNONBALL_SHOT','MIRACLE_BUFF','ELECTRIC_HIT','FIRE_PILLAR_HIT']:
            self.assertIn(tag,audio['roots'])

    def test_runtime(self):
        """在一个构建中复用游戏测试、两席回放、手机输入和 854×480 离屏测试。"""
        subprocess.run(['cargo','test','--offline','--locked','--no-fail-fast','-p','dnf-game','-p','dnf-client',
                        '--lib','--','--test-threads=1','gunner_launcher_', 'gunner_heavy_', 'at_launcher_roster_',
                        'at_launcher_overheat_', 'equipment_mastery_', 'launcher_satellite_radar_edges',
                        'gunner_spitfire_cross_steyr','gunner_ranger_stolen_skills','gunner_mechanic_gseries_transform_refresh_mp',
                        'at_launcher_laser_','at_launcher_extruder_','at_launcher_grenade_party','at_launcher_bomb_touch',
                        'gunner_spitfire_room_contact','gunner_ammo_room_contact','gunner_ammo_bowgun_'],cwd=ROOT,check=True)


if __name__=='__main__':
    unittest.main()
