"""隔离执行 Citris-60 弹药强化的四条命中入口，对照实际 SKL 列号、单位、尾部和对象号。"""
import hashlib
from pathlib import Path
import re
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_ESP
from reference_game_windows_exe import OriginalGameWindows, ROOT
from reference_pvf import Archive


class Reinforcement(unittest.TestCase):
    """用相同的技能与目标输入驱动 6769D0、676E50、675120 和 5F65F0。"""

    @classmethod
    def setUpClass(cls):
        """只用用户提供的同版档案。项目 PVF 经过整理，验证与原版相同的脚本正文。"""
        path = 'skill/atgunner/weaponreinforce.skl'
        local = Archive.open(ROOT / 'dnf-client/Script.pvf')
        raw = local.read(path)
        assert hashlib.sha256(raw).hexdigest() == '68cca0bcc57c5173446edb7903d2b4f864e4a7250284495cfd908ba444182b34'
        original = Path.home() / 'Downloads/Citris60-1.1.0-full/Citris-60/Script.pvf'
        if original.exists():
            assert raw == Archive.open(original).read(path)
        cls.rows = {}
        for mode in ('dungeon', 'pvp'):
            block = re.search(rf'\[{mode}\](.*?)\[/{mode}\]',raw.decode('cp949'),re.S)[1]
            width, *values = map(int,re.search(r'\[level info\](.*?)\[/level info\]',block,re.S)[1].split())
            assert width == 26
            cls.rows[mode] = [values[i:i+width] for i in range(0,len(values),width)]

    def setUp(self):
        """虚方法提供对象身份、类别、技能、控制权。使用原 6BE920、4D9B00 及缓冲区写入器。"""
        self.m = m = OriginalGameWindows()
        self.table, self.actor, self.bullet, self.target, self.bounds, self.skill, self.buf = (
            m.manager + step for step in (0,0x1000,0x7000,0x9000,0xa000,0xb000,0xc000))
        for receiver in (self.actor,self.target,self.bullet):
            m.write(receiver,self.table)
        for offset,value,pop in ((0x670,1,4),(0x6a0,self.skill,4),(0x1dc,60,0),(0x198,self.actor,0),
                                 (0x2b8,self.actor,0),(0x40,0x111,0),(0x44,123,0),(0x9c,202,0),
                                 (0xcc,1,0),(0x2b4,self.bullet,0)):
            stub = m.stop + 0x100 + offset*4
            m.write(self.table+offset,stub)
            m.cpu.mem_write(stub,b'\xb8'+struct.pack('<I',value)+b'\xc2'+struct.pack('<H',pop))
        m.cpu.mem_write(m.read(self.table+0x670),bytes.fromhex('8b4110c20400'))
        m.cpu.mem_write(0x4a8e70,bytes.fromhex('8b4110c3'))
        m.write(self.bullet+16,1)
        for address,code in ((0xc5ba03,'8b442404c3'),(0x470bd0,'b001c20400'),
                             (0x438b60,'d901c3'),(0x92b830,'b81e000000c3'),(0x46ff80,'c20c00'),
                             (0x4aa6d0,'c20c00'),(0x562690,'c22000'),(0x562760,'c21800'),(0x4fa3a0,'c3')):
            m.cpu.mem_write(address,bytes.fromhex(code))
        m.write(self.actor+0x2414,1)
        m.write(self.bullet+0x898,-61,7)
        m.write(self.bullet+0x7f4,4)
        m.write(self.bullet+0x1d8,22219)
        m.write(0xfc5cac,256,self.buf,0)
        self.set_box(self.bounds,[100,200,80,20,10,4])
        m.cpu.hook_add(UC_HOOK_CODE,self.external)

    def set_box(self,at,values):
        """用单精度数替代窗口外的容器，保留原坐标求中心和截断操作。"""
        for i,v in enumerate(values):
            self.m.cpu.mem_write(at+i*8,struct.pack('<f',v))

    def external(self,cpu,address,size,user):
        """只替代技能值来源和外围对象查询，截获 4FA3A0 的最终入参，不执行下一层物件工厂。"""
        m=self.m
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address in (0x562760,0x562690):
            self.assertEqual(cpu.reg_read(UC_X86_REG_ECX),self.skill)
            col=m.read(sp+4)
            self.assertEqual(m.read(sp+8),self.rank)
            self.columns.append((col,m.read(sp+12),m.read(sp+24)))
            cpu.reg_write(UC_X86_REG_EAX,self.row[col])
        elif address==0x46ff80:
            self.set_box(cpu.reg_read(UC_X86_REG_ECX),[m.read(sp+4*i) for i in (1,2,3)]+[0]*3)
        elif address==0x4fa3a0:
            self.obj=[m.read(sp+4*i) for i in range(1,11)]
            self.payload=bytes(cpu.mem_read(self.obj[9],self.obj[8]))
            cpu.emu_stop()

    def dispatch(self,entry,rank=1,mode='dungeon',stuck=0,target=True,row=None):
        """向原 +268 传本次目标，必要时给爆炎弹传空的地形接触。"""
        m=self.m
        self.columns=[]
        self.obj=self.payload=None
        self.rank=rank
        self.row=self.rows[mode][max(rank-1,0)] if row is None else row
        m.write(self.actor+16,rank)
        m.write(self.bullet+0x8c0,0,2)
        if entry in (0x6769d0,0x676e50):
            m.call(entry,self.bullet,101,202,83,self.target if target else 0)
        else:
            m.call(entry,self.bullet,self.target,self.bounds,stuck)
        return self.payload

    def test_parameters(self):
        """实表两个模式与不同等级，另以每列唯一的输入区分实际相同的等级、几率和时长。"""
        for mode,rank,row in [('dungeon',1,None),('pvp',7,None),('dungeon',10,list(range(101,127)))]:
            for entry,damage,first,obj in ((0x676e50,0,2,22213),(0x675120,1,9,42004),
                                            (0x6769d0,16,18,42006),(0x5f65f0,17,22,42006)):
                with self.subTest(entry=hex(entry),mode=mode,rank=rank):
                    actual=self.dispatch(entry,rank,mode,row=row)
                    self.assertIsNotNone(actual)
                    self.assertEqual(self.obj[1],obj)
                    d=self.row
                    fire=first<16
                    owner=self.actor if fire else 0
                    end=first+(7 if fire else 4)
                    self.assertEqual(self.columns,[(damage,self.actor,0 if damage==1 else 13)]+
                                     [(c,owner,13) for c in range(first,end)])
                    self.assertEqual(self.obj[2],d[1] if damage==1 else 0)
                    bonus={0:-54+d[0],1:0,16:-54+d[16],17:d[17]-100}[damage]
                    if damage==0:
                        head=struct.pack('<Hh',100,bonus)
                    else:
                        xyz={1:[0,0,0],16:[101,202,83],17:[110,203,82]}[damage]
                        self.assertEqual(self.obj[3:6],xyz)
                        bounds=[100,200,80,20,10,4] if damage==1 else xyz+[0]*3
                        head=struct.pack('<HH6hBBBhf',0x111,123,*bounds,0,0,int(damage!=1),bonus,100.)
                    scale=struct.unpack('<f',struct.pack('<f',0.1))[0]
                    tail=struct.pack('<Bffii',9 if fire else 6,d[first]*scale,*d[first+1:first+4])
                    if fire:
                        tail+=struct.pack('<iBi',d[first+4],int(d[first+5]!=0),d[first+6])
                    self.assertEqual(actual,head+tail)

    def test_gates(self):
        """状态、模板、STUCK、未学、性别、地形和控制权都在 EXE 内决定是否带入 99。"""
        m=self.m
        self.assertEqual(m.read(0xd697c4+0x268),0x675120)
        self.assertEqual(m.read(0xd668e4+0x268),0x5f65f0)
        self.assertEqual(m.read(0x61ac94+4*(22259-0x56f1)),0x614615)
        self.assertEqual(self.dispatch(0x676e50,target=False),struct.pack('<H',100))
        for entry in (0x675120,0x5f65f0):
            self.assertIsNone(self.dispatch(entry,stuck=1))
        for obj,state in ((22219,3),(22220,4),(22221,4)):
            m.write(self.bullet+0x1d8,obj)
            m.write(self.bullet+0x7f4,state)
            self.assertIsNone(self.dispatch(0x675120))
        m.write(self.bullet+0x1d8,22219)
        for female,rank in ((1,0),(0,1)):
            m.write(self.actor+0x2414,female)
            for entry,size in ((0x676e50,4),(0x6769d0,21),(0x675120,0),(0x5f65f0,0)):
                self.assertEqual(len(self.dispatch(entry,rank) or b''),size)
                self.assertEqual(self.columns,[])
        m.write(self.actor+0x2414,1)
        m.write(self.bullet+16,0)
        for entry in (0x676e50,0x6769d0,0x675120,0x5f65f0):
            self.assertIsNone(self.dispatch(entry))


if __name__ == '__main__':
    unittest.main()
