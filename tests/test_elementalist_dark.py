"""直接执行本地 Citris-60 的 26、31、58 入口、对象创建和第九装备槽分支。"""
from pathlib import Path
import re
import struct
import unittest
from unittest.mock import patch
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_EBX,
                               UC_X86_REG_ESI, UC_X86_REG_EDI, UC_X86_REG_EBP,
                               UC_X86_REG_ESP, UC_X86_REG_EIP, UC_X86_REG_FPCW)
import reference_mage_exe as casting
from reference_mage_objects_exe import elemental_parameters
from reference_skill_exe import OriginalSkills
from reference_pvf import Archive


ROOT = Path(__file__).resolve().parents[1]
SKILLS = {26: 'void', 31: 'sunburst', 58: 'blackhole'}


def spell_creations(rank, fraction, facing):
    """仅替换外部技能查询、PTL 分配与未学精通边界，保留 43F720 和原附加区序列化。"""
    m = OriginalSkills()
    pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
    ptl, buffer = m.actor + 0x4000, m.actor + 0x5000
    m.write_i(0xFC5CAC, 128)
    m.write_i(0xFC5CB0, buffer)
    sd = pvf.read('data/skill/mage.sd').decode('cp949')
    m.write_i(0x10DD6AC, 0x30)
    for slot, axis in ((0x10DD698, 'x'), (0x10DD694, 'z')):
        m.write_i(slot, int(re.search(rf'`bh {axis} offset`\s*(\d+)', sd)[1]))
    m.write_i(m.actor + 0x15C, 70)
    m.protect(m.actor + 0x2D0C, casting.static_columns(pvf, 'skill/mage/blackhole.skl')[0])
    for slot, value, pop in ((0x2D4, ptl, 4), (0x1DC, 0, 0), (0xCC, facing, 0), (0x670, rank, 4)):
        stub = m.code + 0x1400 + slot
        m.write_i(m.actor_table + slot, stub)
        m.cpu.mem_write(stub, b'\xb8' + struct.pack('<I', value) + b'\xc2' + struct.pack('<H', pop))
    for fn, pop in ((0x562570, 8), (0x562690, 32), (0x4D9B00, 20), (0x68EEB0, 8)):
        m.cpu.mem_write(fn, b'\xc2' + struct.pack('<H', pop))

    def query(cpu, address, size, user):
        """按原字段索引取实表；68EEB0 在未学精通时原样返回减去 100 后的值。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        if address == 0x562570:
            cpu.reg_write(UC_X86_REG_EAX, static[m.read_i(sp + 4)])
        elif address in (0x562690, 0x4D9B00):
            cpu.reg_write(UC_X86_REG_EAX, level[m.read_i(sp + 4)])
        elif address == 0x68EEB0:
            cpu.reg_write(UC_X86_REG_EAX, m.read_i(sp + 8))

    m.cpu.hook_add(UC_HOOK_CODE, query)
    rows = {}
    for skill, start, end in ((26, 0x74F249, 0x74F38F), (31, 0x750EA4, 0x750ED4),
                              (58, 0x7505D0, 0x750850)):
        path = f'skill/mage/{SKILLS[skill]}.skl'
        static = casting.static_columns(pvf, path)
        level = casting.level_columns(pvf, path, rank)
        frame = 0x200F000
        m.write_i(frame - 0x28, fraction)
        for reg, value in ((UC_X86_REG_EBP, frame), (UC_X86_REG_ESP, frame-0x1000),
                           (UC_X86_REG_ESI, m.actor), (UC_X86_REG_EDI, m.skill),
                           (UC_X86_REG_EBX, rank), (UC_X86_REG_FPCW, 0x27f)):
            m.cpu.reg_write(reg, value)
        m.cpu.emu_start(start, end, count=50000)
        assert m.cpu.reg_read(UC_X86_REG_EIP) == end
        sp = m.cpu.reg_read(UC_X86_REG_ESP)
        args = [m.read_i(sp + 4*i) for i in range(13)]
        data = bytes(m.cpu.mem_read(args[10], args[9]))
        rows[skill] = dict(index=args[0], parameter=args[1], position=args[4:7],
                           direction=args[7], secondary=args[8] == m.actor,
                           data=list(struct.unpack({26:'<2H',31:'<H',58:'<6HIh'}[skill],data)),
                           life=m.read_i(args[2]+0x59) if args[2] else None)
    return rows


def black_hole_parameters(values):
    """运行 6899B0，保留整数速度、计时器构造、原地面倍率、半径、速度和爆炸 ATK 赋值。"""
    m = OriginalSkills()
    obj, data, motions, area, attack = (m.actor+n for n in (0x1000, 0x2000, 0x3000, 0x5000, 0x6000))
    m.cpu.mem_write(data, struct.pack('<6HIh', *values))
    m.write_i(obj+0xf4, motions)
    for i in range(11):
        m.write_i(motions+4*i, motions+0x200*(i+1))
    m.write_i(obj+0x898, area)
    m.protect(area+0x10, 0)
    m.protect(attack+0x10, 0)
    m.write_i(obj+0x42c, attack)
    m.write_i(obj+0x430, attack+456)
    m.cpu.mem_write(0x4A9D80, b'\xc2\x08\x00')
    m.cpu.mem_write(0xAD8630, b'\xb8'+struct.pack('<I', 1000)+b'\xc3')
    m.cpu.mem_write(0xADE170, bytes.fromhex('8b442404 898104010000 c20400'))
    m.cpu.mem_write(0x537990, b'\xb8'+struct.pack('<I', attack)+bytes.fromhex('c20400'))
    m.cpu.mem_write(0xADDAC0, bytes.fromhex('8b442404 8901 c20400'))
    m.call(0x6899B0, [data, 18], receiver=obj)
    return dict(speeds=[struct.unpack('<f',m.cpu.mem_read(motions+i*0x200+0x104,4))[0] for i in (1,2)],
                timer=struct.unpack('<iiBB',m.cpu.mem_read(obj+0x89c,10)),
                radius=m.call(0x402180, [], receiver=area+0x10),
                scale=struct.unpack('<f',m.cpu.mem_read(motions+11*0x200,4))[0],
                fields=struct.unpack('<4i',m.cpu.mem_read(obj+0x884,16)),
                explosion=m.call(0x402180, [], receiver=attack+0x10))


def void_contact(weapon, draw):
    """执行 5F53C0 的动态槽位、装备 ID 比较、取余、附加请求与 4AA6D0 尾调用。"""
    m = OriginalSkills()
    obj, table, victim, equipment = (m.actor + n for n in (0x1000, 0x2000, 0x3000, 0x4000))
    m.write_i(obj, table)
    m.write_i(victim, table)
    m.write_i(equipment, table)
    m.write_i(equipment+8, weapon)
    m.write_i(0x20C5000 + 9*4, equipment)
    for offset, pointer in ((0x2B8, m.actor), (0x18, equipment)):
        stub = m.code+0x1600+offset
        m.write_i(table+offset, stub)
        m.cpu.mem_write(stub, b'\xb8' + struct.pack('<I', pointer) + b'\xc3')
    request = m.code+0x1C00
    m.write_i(table+0x428, request)
    for fn, pop in ((0xC5BA03, 0), (0x92B830, 0), (0x9388C0, 20),
                    (request, 28), (0x4AA6D0, 12)):
        m.cpu.mem_write(fn, b'\xc2'+struct.pack('<H', pop))
    events = []

    def boundary(cpu, address, size, user):
        """控制随机输入和外部 RTTI，记录实际进入的查表、直接请求和基础回调。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        if address == 0xC5BA03:
            cpu.reg_write(UC_X86_REG_EAX, m.read_i(sp+4))
        elif address == 0x92B830:
            events.append('draw')
            cpu.reg_write(UC_X86_REG_EAX, draw)
        elif address == 0x9388C0:
            events.append(('table', m.read_i(sp+4), m.read_i(sp+8), m.read_i(sp+12)==victim))
        elif address == request:
            events.append(('request', m.read_i(sp+4), m.read_i(sp+8), m.read_i(sp+12)==m.actor,
                           m.read_i(sp+16), cpu.reg_read(UC_X86_REG_ECX)==victim))
        elif address == 0x4AA6D0:
            events.append('base')

    m.cpu.hook_add(UC_HOOK_CODE, boundary)
    m.call(0x5F53C0, [victim, 0, 1], receiver=obj)
    return events


class DarkMagic(unittest.TestCase):
    """固定映像与本地 PVF 的原始数值回归。"""

    def test_dispatch(self):
        """OBJ 表、构造器、虚表及地面层的 4BA080 调用一起验证。"""
        m=OriginalSkills()
        for index, case, ctor, table, update, install in (
                (23012,0x614CDF,0x5F51A0,0xD64F5C,0x5F5210,0x5F52C0),
                (23015,0x614D8D,0x5F5790,0xD65A24,0x5F5AD0,0x5F5900),
                (23025,0x614F99,0x5FB490,0xD71CAC,0x689DB0,0x6899B0)):
            self.assertEqual(m.read_i(0x61ACF8+4*(index-23002)),case)
            self.assertEqual(case+0x2B+m.read_i(case+0x27),ctor)
            self.assertEqual(m.read_i(table+0x194),update)
            self.assertEqual(m.read_i(table+0x374),install)
        self.assertEqual(m.read_i(0xD64F5C+0x268),0x5F53C0)
        self.assertEqual(m.read_i(0xD71CAC+0x238),0x689610)
        self.assertEqual(bytes(m.cpu.mem_read(0x68A1F0,4)),bytes.fromhex('6a036a0a'))
        self.assertEqual(0x68A203+m.read_i(0x68A1FF),0x4BA080)

    def test_cast(self):
        """按技能保留五种静态列、施放动作和速度来源的差别。"""
        with patch.dict(casting.SPELLS, SKILLS, clear=True):
            rows=casting.casting_arguments()
        for row in rows:
            if row['state']!=0:
                continue
            release,motion,rate,charge={26:(700,1,4,1000),31:(10000,3,4,500),58:(800,1,0,1500)}[row['skill']]
            self.assertEqual(row['output']['arguments'],
                [0,0,row['skill'],row['prepare'],release,motion,4,rate,1000,1000,-1,charge])

    def test_creation(self):
        """一级未蓄、半蓄、满蓄三点均读原技能列。额外检查 31 的第二归属。"""
        for fraction, life, percent, ratio, speed, length, bonus, end in (
                (0,5300,-50,1000,[80,40],3000,-70,100),
                (500,6550,-25,1100,[100,50],3500,-48,200),
                (1000,7800,0,1200,[120,60],4000,-25,300)):
            for right in (0,1):
                rows=spell_creations(1,fraction,right)
                self.assertEqual(rows[26],dict(index=23012,parameter=percent,life=life,position=[38,0,62],
                    direction=4,secondary=False,data=[500,ratio]))
                self.assertEqual(rows[31],dict(index=23015,parameter=1,life=None,position=[0,0,70],
                    direction=4,secondary=True,data=[fraction]))
                self.assertEqual(rows[58],dict(index=23025,parameter=bonus,life=None,position=[200,0,80],
                    direction=right,secondary=False,data=[800,400,450,180,*speed,length,end]))

    def test_sunburst(self):
        """执行 5F5900 的 +374。保留非整数蓄力的截断和独立等级。"""
        rows=elemental_parameters('sunburst',0x5F5900)
        self.assertEqual([r['bonus'] for r in rows[:6]],[100,100,199,200,299,300])
        self.assertEqual(len(rows),18)

    def test_black_hole(self):
        """黑洞 +374 实际消费 18 字节，额外用奇数直径和负加成检查位宽。"""
        values=spell_creations(1,500,1)[58]['data']
        self.assertEqual(black_hole_parameters(values),dict(
            speeds=[125.,125.], timer=(400,-1,0,1),radius=225,scale=1.2362637519836426,
            fields=(180,100,50,3500),explosion=200))
        row=black_hole_parameters([777,381,451,181,101,53,70000,-3])
        self.assertEqual((row['speeds'],row['radius'],row['fields'],row['explosion']),
                         ([128.,128.],225,(181,101,53,70000),-3))

    def test_void_time_and_layers(self):
        """5F5210 的帧跳转使用运动时钟；另核对雷旋底层与雪人落地后序的 51F090 参数。"""
        m=OriginalSkills()
        obj, physical, particle, doc, body, layers, glow=(m.actor+i*0x1000 for i in range(1,8))
        self.assertEqual(m.read_i(0xD22D94+0x2C),0x4A23D0)
        # 虚无之球、陨星晶石在跳帧后仍会走同一判交与绘制入口。
        for table in (0xD64F5C,0xD6CAFC):
            self.assertEqual(m.read_i(table+0x18),0x4A6E70)
            self.assertEqual(m.read_i(table+0x258),0x4F8790)
        for call in (0x4F87D7,0x4A6EB1,0x4A6FF1,0x4A724A):
            self.assertEqual(call+5+m.read_i(call+1),0xADABE0)
        self.assertEqual(bytes(m.cpu.mem_read(0x750F58,7)), bytes.fromhex('c7400c02000000'))
        self.assertEqual(bytes(m.cpu.mem_read(0x69ABD2,6)), bytes.fromhex('6a006a005657'))
        for site in (0x750F66,0x69ABE4):
            self.assertEqual(site+5+m.read_i(site+1),0x51F090)
        m.write_i(obj+0xc8,physical)
        m.write_i(physical+0x78,particle)
        m.write_i(particle,m.actor_table)
        m.write_i(m.actor_table+0x2c,0x4a23d0)
        m.write_i(m.actor_table+0x10,m.code+0x1c00)
        m.cpu.mem_write(m.code+0x1c00,b'\xb8'+struct.pack('<I',doc)+b'\xc3')
        m.write_i(doc+0x59,7800)
        m.write_i(obj+0xd8,body)
        m.write_i(obj+0xf4,layers)
        m.write_i(layers,glow)
        m.cpu.mem_write(0x4AAE90,b'\xc3')
        m.cpu.mem_write(0xAD6F00,bytes.fromhex('8b442404 c20400'))
        m.cpu.mem_write(0xADB2A0,bytes.fromhex('8b442404 8981f8000000 c20400'))
        m.cpu.mem_write(0xB2FAA0,bytes.fromhex('31c0 c20400'))
        for age, frame, expected in ((7499,7,3),(7499,6,6),(7500,6,8),(7500,7,8)):
            m.write_i(particle+0x9c,age)
            for node in (body,glow):
                m.write_i(node+0xf8,frame)
            m.call(0x5F5210,[],receiver=obj)
            self.assertEqual([m.read_i(node+0xf8) for node in (body,glow)],[expected]*2)

    def test_void_weapon(self):
        """其他装备不消耗 RNG。边界 2 直接请求诅咒，3 仅转基础回调。"""
        self.assertEqual(void_contact(33640,2),['base'])
        self.assertEqual(void_contact(33641,103),['draw','base'])
        self.assertEqual(void_contact(33641,102),[
            'draw',('table',4,12,True),('request',4,12,True,1,True),'base'])


if __name__=='__main__':
    unittest.main()
