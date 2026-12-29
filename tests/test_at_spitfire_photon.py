"""在隔离 CPU 运行 71B218 和 67D271。光子爆弹按技能真实列发射，独立于 99 的命中附加。"""
import hashlib
import re
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_ECX, UC_X86_REG_ESI, UC_X86_REG_ESP
)
from reference_game_windows_exe import OriginalGameWindows, ROOT
from reference_pvf import Archive


class Photon(unittest.TestCase):
    """复核男女枪共用的 18 字节以及仅 22258 写入的眩晕尾部。"""

    @classmethod
    def setUpClass(cls):
        """读取女枪原表，不替换成男枪素材。"""
        raw = Archive.open(ROOT / 'dnf-client/Script.pvf').read('skill/atgunner/napalmbomb.skl')
        assert hashlib.sha256(raw).hexdigest() == 'c9b8ebc8df9c5026c078f4b25d79f543d1f4e147c1e552cfe203b128d4ff8f6e'
        text = raw.decode('cp949')
        section = re.search(r'\[static data\](.*?)\[/static data\]', text, re.S)
        cls.static = list(map(int, section[1].split()))
        cls.tables = {}
        sections = re.findall(r'\[level info\](.*?)\[/level info\]', text, re.S)
        assert len(sections) == 2
        for mode, block in zip(('dungeon', 'pvp'), sections):
            width, *values = map(int, block.split())
            assert width == 10
            cls.tables[mode] = [values[i:i+width] for i in range(0,len(values),width)]

    def setUp(self):
        """保留 43F720、4D9B00 与原缓冲区写入器，仅在技能读值与发射器查询边界提供测试输入。"""
        self.m = m = OriginalGameWindows()
        self.actor, self.skill, self.buf, self.motion = (m.manager+i for i in (0x1000,0x6000,0x7000,0x8000))
        m.write(self.actor, m.manager)
        for slot, result, n in ((0x670, 7, 4), (0x6a0, self.skill, 4), (0x1dc, 60, 0),
                                (0x2d4, self.motion, 4), (0xcc, 1, 0)):
            f = m.stop + 4*slot
            m.write(m.manager + slot, f)
            m.cpu.mem_write(f,b'\xb8'+struct.pack('<I',result)+b'\xc2'+struct.pack('<H',n))
        for address, code in ((0x402180,'8b01c3'),(0x562570,'c20800'),(0x562690,'c22000'),(0x562760,'c21800')):
            m.cpu.mem_write(address,bytes.fromhex(code))
        m.write(0xfc5cac,256,self.buf,0)
        m.cpu.hook_add(UC_HOOK_CODE,self.read)

    def read(self, cpu, address, size, user):
        """记录列与实际等级、owner、伤害种类。装备与场景平衡留给同名 Rust 回放。"""
        if address not in (0x562570,0x562690,0x562760):
            return
        sp=cpu.reg_read(UC_X86_REG_ESP)
        m=self.m
        self.assertEqual(cpu.reg_read(UC_X86_REG_ECX),self.skill)
        col=m.read(sp+4)
        if address==0x562570:
            self.assertEqual(m.read(sp+8),self.actor)
            self.fixed.append(col)
            result=self.constants[col]
        else:
            level=m.read(sp+8)
            self.assertEqual(m.read(sp+12),self.actor)
            self.columns.append((col,level,m.read(sp+24)))
            result=(self.current if level==7 else self.rows[0])[col]
        cpu.reg_write(UC_X86_REG_EAX,result)

    def test_shot(self):
        """验证未蓄和满蓄的全部写入。女枪出手时读 L7、8、9，不受倍率影响。"""
        for mode, rows in self.tables.items():
            with self.subTest(mode=mode):
                self.rows = rows
                self.shot(mode == 'dungeon')

    def shot(self, vary):
        """地下城改写静态和等级列，决斗场按实际第七级输入，核对两套 28 字节。"""
        m=self.m
        for female in (0,1):
            for full in (False,True):
                self.fixed,self.columns=[],[]
                self.constants=[v + vary*i for i,v in enumerate(self.static)]
                self.current=[v + vary*i for i,v in enumerate(self.rows[6])]
                m.write(0xfc5cb4,0)
                m.write(self.actor+0x2414,female)
                m.write(self.actor+0x342c,300+(self.constants[1] if full else 0))
                m.write(self.actor+0x3a48,300,self.constants[1])
                for register,value in ((UC_X86_REG_EBP,m.stack),(UC_X86_REG_ESP,m.stack-0x100),
                                       (UC_X86_REG_ESI,self.actor)):
                    m.cpu.reg_write(register,value)
                m.cpu.emu_start(0x71b218,0x71b4fb,count=3000)
                sp=m.cpu.reg_read(UC_X86_REG_ESP)
                row=self.current
                self.assertEqual([m.read(sp+4*i) for i in range(4)],
                                 [self.actor,22258 if female else 22209,row[6],self.motion])
                self.assertEqual(self.fixed,[3,4,5,0])
                columns=[(i,7,0 if i==5 else 13) for i in range(6)]+[(1,1,13)]
                if female:
                    columns.extend((i,7,13) for i in range(7,10))
                self.assertEqual(self.columns, columns+[(6,7,13)])
                base=[row[i]*(self.constants[3+i] if full else 100)//100 for i in range(3)]
                base[0]-=100
                expected=struct.pack('<5HI2H',*base,*row[3:6],self.constants[0],self.rows[0][1])
                if female:
                    tenth=struct.unpack('<f',struct.pack('<f',.1))[0]
                    expected+=struct.pack('<fHI',tenth*row[7],row[8],row[9])
                self.assertEqual(m.read(sp+28),self.buf)
                self.assertEqual(m.read(sp+24),len(expected))
                self.assertEqual(bytes(m.cpu.mem_read(self.buf,len(expected))),expected)

    def test_photon_slot(self):
        """运行 67D271 直到 67D2E0 写入空槽，跳过已有状态，验证首次落地层和散点表的入口。"""
        m=self.m
        self.assertEqual(m.read(0x61ac94+4*(22258-0x56f1)),0x6145d9)
        self.assertEqual(m.read(0x61ac94+4*(22259-0x56f1)),0x614615)
        self.assertEqual([m.read(0xdc22a0+i*4) for i in range(3)],[0,10,20])
        m.write(self.actor+0x898,1)
        m.write(self.actor+0x620,6,18,18)
        m.write(0xfc5cb8,self.buf,18)
        m.cpu.reg_write(UC_X86_REG_ESI,self.actor)
        m.cpu.reg_write(UC_X86_REG_EBP,m.stack)
        m.cpu.emu_start(0x67d271,0x67d2eb,count=100)
        self.assertEqual([m.read(self.actor+0x620+i*4) for i in range(3)],[6,3,18])
        self.assertEqual(m.read(0xfc5cbc),28)


if __name__=='__main__':
    unittest.main()
