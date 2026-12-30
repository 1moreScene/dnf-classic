"""Citris-60 圣骑士攻击技能命中入口、物件附加区和本地图像声包差分。"""
import hashlib
import json
import re
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX, UC_X86_REG_EDI,
    UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP,
)
from reference_game_windows_exe import OriginalGameWindows, ROOT
from reference_npk import filename_key, read_index
from mage_evidence import Archive, decode, registry
from priest_crusader_attack_resources import dependencies, load_sources

GAME = ROOT / 'dnf-client'
EXE = ROOT / 'raw-exe' / 'DNF.exe'


class CrusaderAttack(unittest.TestCase):
    """本版原档的独立读取器与 Windows x86 隔离执行。"""

    @classmethod
    def setUpClass(cls):
        """按职业索引查找技能名，覆盖实际脚本和装备修正后的取值。"""
        cls.pvf = Archive.open(GAME / 'Script.pvf')
        cls.paths = {v['id']:v['path'] for v in registry(cls.pvf, 'skill/priestskill.lst')}

    def test_skill_table(self):
        """核验前置和职业登记，不把名称接近的同名其他职业脚本算入。"""
        self.assertEqual(hashlib.sha256(EXE.read_bytes()).hexdigest(),
                         '93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a')
        for i, name in [(27,'deflectwall'), (28,'flashglobe'), (43,'bladeofpurewhite'),
                        (44,'cancelbladeofpurewhite'), (73,'spearofvictory'),
                        (74,'hammerofcontrition'), (81,'judgement')]:
            self.assertEqual(self.paths[i],f'skill/priest/{name}.skl')
            text=' '.join(decode(self.pvf.read(self.paths[i]))[1].split())
            self.assertIn('[skill fitness growtype] 1 ', text)
            if i == 44:
                self.assertIn('[pre required skill] 43 ', text)

    def test_object_data(self):
        """保留 7641FF、777E25、778208 的真实打包指令，外部技能读取按列提供同版各等级行。"""
        m=OriginalGameWindows()
        actor,vt,skill,data=[m.manager+i*0x1000 for i in range(4)]
        m.write(actor,vt)
        m.write(vt+0x1dc,m.stop+0x100)
        m.write(0xfc5cac,128,data,0)
        fixed,level=[],[]
        def getter(cpu,address,size,user):
            """只替换虚表分类、静态列和等级列。区分有效等级与技能所有者。"""
            sp=cpu.reg_read(UC_X86_REG_ESP)
            index=m.read(sp+4)
            if address==m.stop+0x100:
                self.assertEqual(cpu.reg_read(UC_X86_REG_ECX),actor)
                value=index
            else:
                self.assertEqual(cpu.reg_read(UC_X86_REG_ECX),skill)
                if address==0x562570:
                    self.assertEqual(m.read(sp+8),actor)
                    value=fixed[index]
                else:
                    self.assertEqual(m.read(sp+12),actor)
                    value=level[index]
            cpu.reg_write(UC_X86_REG_EAX,value)
        for addr,ret in [(m.stop+0x100,4),(0x562570,8),(0x4d9b00,16),(0x562690,32)]:
            m.cpu.mem_write(addr,b'\xc2'+struct.pack('<H',ret))
            m.cpu.hook_add(UC_HOOK_CODE,getter,begin=addr,end=addr)
        for key,begin,end in [(27,0x7641ff,0x7642c1),(28,0x777e25,0x777f0e),(81,0x778208,0x778297)]:
            text=' '.join(decode(self.pvf.read(self.paths[key]))[1].split())
            fixed[:]=map(int,re.search(r'\[static data\] (.*?) \[/static data\]',text)[1].split())
            groups=re.findall(r'\[level info\] (.*?) \[/level info\]',text)
            self.assertGreaterEqual(len(groups),2)
            for group in groups:
                width,*rows=map(int,group.split())
                self.assertEqual(len(rows)%width,0)
                for n in range(0,len(rows),width):
                    level[:]=rows[n:n+width]
                    for reg,value in [(UC_X86_REG_ESI,actor),(UC_X86_REG_EBP,m.stack),
                                      (UC_X86_REG_ESP,m.stack-128),(UC_X86_REG_EAX,n//width+1),
                                      (UC_X86_REG_EBX,skill),(UC_X86_REG_EDI,skill if key==27 else n//width+1)]:
                        m.cpu.reg_write(reg,value)
                    m.cpu.emu_start(begin,end,count=500)
                    self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP),end)
                    if key==27:
                        speed,x,y,h,r=fixed
                        wanted=struct.pack('<5Hii',speed,x//2,y//2,h,r,level[1],level[2])
                    elif key==28:
                        tenth=struct.unpack('<f',struct.pack('<f',0.1))[0]
                        wanted=struct.pack('<HiiHffi',fixed[1],level[2],level[1],fixed[2]//2,
                                           fixed[3]*tenth,level[3],level[4])
                    else:
                        wanted=struct.pack('<HHHii',*fixed[:3],*level[1:3])
                    self.assertEqual(m.read(0xfc5cb4),len(wanted))
                    self.assertEqual(bytes(m.cpu.mem_read(data,len(wanted))),wanted)
                    self.assertEqual(m.cpu.reg_read(UC_X86_REG_ESP),m.stack-128)

    def test_blade_spear_hammer(self):
        """隔离执行纯白攻速、定额与命中倍率，矛的蓄力插值与组包，以及锤冲击的生成参数。"""
        m=OriginalGameWindows()
        actor,vt,skill,data=[m.manager+i*0x1000 for i in range(4)]
        m.write(actor,vt)
        m.write(vt+0x1dc,m.stop+0x100)
        m.write(0xfc5cac,128,data,0)
        fixed,level=[],[]
        def get(cpu,address,size,user):
            """用真实有效等级行替代外部技能存储，攻击实例的三个字段按原调用地址读写。"""
            sp=cpu.reg_read(UC_X86_REG_ESP)
            ptr=cpu.reg_read(UC_X86_REG_ECX)
            i=m.read(sp+4)
            if address==m.stop+0x100:
                self.assertEqual(ptr,actor)
                value=i
            elif address in (0x404540,0x402180):
                self.assertIn(ptr-actor,(0x244,0x234,0x3bc))
                if address==0x404540:
                    m.write(ptr,m.read(i))
                value=m.read(ptr)
            else:
                self.assertEqual(ptr,skill)
                self.assertEqual(m.read(sp+(8 if address==0x562570 else 12)),actor)
                value=(fixed if address==0x562570 else level)[i]
            cpu.reg_write(UC_X86_REG_EAX,value)
        for addr,ret in [(m.stop+0x100,4),(0x562570,8),(0x4d9b00,16),(0x562690,32),
                         (0x404540,4),(0x402180,0)]:
            m.cpu.mem_write(addr,b'\xc2'+struct.pack('<H',ret))
            m.cpu.hook_add(UC_HOOK_CODE,get,begin=addr,end=addr)

        def run(start,end,rank):
            """只启动技能入口中参与本次测试的原指令段。"""
            for reg,v in [(UC_X86_REG_ESI,actor),(UC_X86_REG_EBP,m.stack),(UC_X86_REG_ESP,m.stack-128),
                          (UC_X86_REG_EBX,skill if start!=0x764411 else rank),(UC_X86_REG_EDI,skill)]:
                m.cpu.reg_write(reg,v)
            m.cpu.emu_start(start,end,count=900)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP),end)
        for key in (43,73,74):
            text=' '.join(decode(self.pvf.read(self.paths[key]))[1].split())
            if key==73:
                fixed[:]=map(int,re.search(r'\[static data\] (.*?) \[/static data\]',text)[1].split())
            for group in re.findall(r'\[level info\] (.*?) \[/level info\]',text):
                width,*rows=map(int,group.split())
                for n in range(0,len(rows),width):
                    rank=n//width+1
                    level[:]=rows[n:n+width]
                    if key==43:
                        m.write(m.stack-0x1c,rank)
                        run(0x76f67e,0x76f6c2,rank)
                        speed=struct.unpack('<f',m.cpu.mem_read(m.stack-128-4,4))[0]
                        self.assertAlmostEqual(speed,1+level[1]/100,places=5)
                        run(0x76f6dc,0x76f795,rank)
                        self.assertEqual(m.read(actor+0x244),(level[3]-100)&0xffffffff)
                        for slot,want in [(0x234,level[0]*100//level[3]),(0x3bc,1+level[2]/100)]:
                            self.assertAlmostEqual(struct.unpack('<f',m.cpu.mem_read(actor+slot,4))[0],
                                                   want,places=5)
                    elif key==73:
                        for stage in (0,1,19,50,90,99,100):
                            m.write(actor+0x35f4,stage)
                            run(0x764411,0x764524,rank)
                            percent=level[0]+(level[2]-level[0])*stage//100
                            power=level[1]+(level[3]-level[1])*stage//100
                            self.assertEqual(m.read(m.stack-0x20),fixed[2+int(stage==100)])
                            self.assertEqual(m.read(0xfc5cb4),11)
                            self.assertEqual(bytes(m.cpu.mem_read(data,11)),struct.pack(
                                '<Bhii',stage,percent-100,power*100//percent,fixed[4+int(stage==100)]))
                    else:
                        m.write(m.stack-0x14,rank)
                        run(0x7645ba,0x7645f6,rank)
                        self.assertEqual(struct.unpack('<13I',m.cpu.mem_read(m.stack-128-52,52)),
                                         (24023,level[1],0,0,290,0,0,4,0,0,0,0,0))

    def test_packs(self):
        """用 NPK 的真实目录核对输出及一一对应的同版图像，声包按登记的正文哈希核对。"""
        client=load_sources()['client']
        source=Archive.open(client/'Script.pvf')
        scripts=dependencies(source)
        for name in scripts:
            self.assertEqual(source.read(name),self.pvf.read(name),name)
        key=filename_key(EXE)
        for group in ('audio','resources'):
            manifest=json.loads((GAME/f'crusader-attacks-{group}.json').read_text())
            self.assertTrue(manifest['packages'])
            for package in manifest['packages']:
                path=GAME/(package.get('output') or package['path'])
                self.assertEqual(hashlib.sha256(path.read_bytes()).hexdigest(),package['sha256'])
                with path.open('rb') as fp:
                    entries=read_index(fp,path.stat().st_size,key)
                    self.assertEqual(len(entries),len(package['entries']))
                    if group=='resources':
                        orig=client/package['source']
                        with orig.open('rb') as src:
                            index={e['path'].lower():e for e in read_index(src,orig.stat().st_size,key)}
                            for e in entries:
                                row=index[e['path'].lower()]
                                src.seek(row['offset'])
                                fp.seek(e['offset'])
                                self.assertEqual(fp.read(e['bytes']),src.read(row['bytes']),e['path'])


if __name__=='__main__':
    unittest.main()
