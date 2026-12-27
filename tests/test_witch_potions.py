"""Citris-60 人偶、酸雨和熔岩原指令。只替换场景、技能查询及末端工厂边界。"""
import hashlib
import json
import re
import struct
import sys
import unittest
from pathlib import Path

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_ECX, UC_X86_REG_EDI,
                               UC_X86_REG_ESI, UC_X86_REG_ESP, UC_X86_REG_EIP)
from reference_game_windows_exe import OriginalGameWindows
from reference_mage_exe import static_columns, level_columns
from reference_pvf import Archive
from reference_skill_exe import OriginalSkills

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / 'docs/pvf-script/evidence/witch-potions.json'
NAMES = {43:'provocationdoll', 87:'friendlyjackfrost', 88:'friendlyjol', 93:'improvedshururu',
         99:'acidcloud', 101:'lavapotion'}


def native_rows():
    """执行原三套生产者、人偶类型查询和投掷器消费者，保留原等级选择、缓冲区与循环。"""
    m = OriginalGameWindows()
    pvf_path = ROOT / 'dnf-client/Script.pvf'
    pvf = Archive.open(pvf_path)
    static, levels = {}, {43:5, 87:1, 88:1, 93:3, 99:1, 101:1}
    rows = {}
    for idx, name in NAMES.items():
        path = f'skill/mage/{name}.skl'
        rows[idx] = level_columns(pvf, path, levels[idx])
        static[idx] = static_columns(pvf, path)
    table, actor, obj, buffer = [m.manager+n for n in (0, 0x1000, 0x6000, 0xb000)]
    m.write(actor, table)
    m.write(obj, table)
    m.write(0xfc5cac, 1024, buffer, 0)
    m.write(obj+0xd8, obj+0x4000)
    m.write(obj+0x4168, 0x20)
    for offset, code in ((0x1dc,'b83c000000c3'), (0x670,'c20400'), (0x6a0,'8b442404c20400'),
                         (0x2cc,'c23400'), (0x198,'b8'+struct.pack('<I', actor).hex()+'c3'),
                         (0x170,'c20400'), (0x174,'33c0c3'), (0x68,'b801000000c3'), (0xcc,'c3'),
                         (0x4b0,'c21800'),(0x4c4,'c20c00'),
                         (0x98,'b890010000c3'), (0x9c,'b8e6000000c3'),
                         (0xa0,'b80a000000c3'), (0xf0,'b83d000000c3')):
        m.write(table+offset, m.stop+offset*4)
        m.cpu.mem_write(m.stop+offset*4, bytes.fromhex(code))
    for address, code in ((0x562570,'c20800'), (0x562690,'c22000'), (0x4a9d80,'c20800'),
                          (0x4aae90,'c3'), (0x4a8e70,'c3'), (0x441a70,'33c0c20400'),
                          (0x43fbb0,'33c0c3'), (0x4fa3a0,'c3'),(0x501c80,'c3')):
        m.cpu.mem_write(address, bytes.fromhex(code))

    outputs = []
    def boundary(cpu, address, size, user):
        """技能、当前等级和场景控制权为输入。原 4F2E70、5E0940、5C42C0 保持执行。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        if address == m.stop+0x670*4:
            cpu.reg_write(UC_X86_REG_EAX, levels[m.read(sp+4)])
        elif address in (0x562570, 0x562690):
            data = static if address == 0x562570 else rows
            skill = cpu.reg_read(UC_X86_REG_ECX)
            if address == 0x562690:
                assert m.read(sp+8) == levels[skill]
            cpu.reg_write(UC_X86_REG_EAX, data[skill][m.read(sp+4)])
        elif address == 0x4a8e70:
            cpu.reg_write(UC_X86_REG_EAX, controlling)
        elif address == m.stop+0xcc*4:
            cpu.reg_write(UC_X86_REG_EAX, direction)
        elif address == 0x501c80:
            outputs.append('501C80')
        elif address in (m.stop+0x4b0*4,m.stop+0x4c4*4):
            count=6 if address==m.stop+0x4b0*4 else 3
            outputs.append([m.read(sp+n*4) for n in range(1,count+1)])
        elif address in (m.stop+0x2cc*4, 0x4fa3a0):
            if address == 0x4fa3a0:
                assert m.read(sp+4) == actor
                sp += 4
                args = [m.read(sp+4*n) for n in range(1,12)]
            else:
                args = [m.read(sp+4*n) for n in range(1,14)]
                del args[2:4]
            size, ptr = args[7:9]
            outputs.append(dict(index=args[0], parameter=args[1], xyz=args[2:5],
                                direction=args[5], additional=cpu.mem_read(ptr,size).hex()))
    m.cpu.hook_add(UC_HOOK_CODE, boundary)

    def run(start, end, esi, edi):
        """中段入口预置角色、技能指针与基址寄存器，并确认原指令实际到达预期出口。"""
        m.write(m.stack+12, 1)
        for reg, value in ((UC_X86_REG_ESI,esi), (UC_X86_REG_EDI,edi),
                           (UC_X86_REG_EBP,m.stack), (UC_X86_REG_ESP,m.stack-0x200)):
            m.cpu.reg_write(reg,value)
        m.cpu.emu_start(start,end,count=5000)
        assert m.cpu.reg_read(UC_X86_REG_EIP) == end

    results = dict(exe=hashlib.sha256((ROOT/'raw-exe/DNF.exe').read_bytes()).hexdigest(),
                   pvf=hashlib.sha256(pvf_path.read_bytes()).hexdigest(),
                   dolls=[], clouds=[], lava=[], recalls=[], monsters=[], champions=[], offsets=[], travel=[],
                   caps=[m.read(0xfd63d8+kind*4) for kind in (0xa6,0xa7)])
    for grade in range(4):
        outputs.clear()
        m.write(obj+0x3014, grade)
        m.write(m.stack, 0, m.stop)
        run(0x7d4766, m.stop, obj, actor)
        results['dolls'].append(dict(grade=grade, objects=list(outputs)))
        for direction in (0,1):
            outputs.clear()
            if grade in (1,2):
                column=4+grade*2
                m.write(obj+0x3018,*static[93][column:column+2])
            m.call(0x7d4580,obj)
            results['travel'].append(dict(grade=grade, direction=direction, calls=list(outputs)))
    for grade in range(3):
        m.write(actor+0x3970, grade)
        for friend in (0,1):
            levels[87] = levels[88] = friend
            outputs.clear()
            run(0x752726, 0x75299f, actor, 99)
            results['clouds'].append(dict(grade=grade, friend=friend, objects=list(outputs)))
            outputs.clear()
            run(0x753270, 0x753302, actor, 101)
            throw = outputs.pop()
            m.call(0x69bfa0, obj, buffer, 3)
            assert m.read(0xfc5cbc) == 3
            assert m.cpu.mem_read(obj+0x87c,3).hex() == throw['additional']
            for controlling in (0,1):
                outputs.clear()
                m.call(0x69c000, obj)
                assert m.cpu.reg_read(UC_X86_REG_EIP) == m.stop
                results['lava'].append(dict(grade=grade, friend=friend, controller=controlling,
                                            throw=throw, objects=list(outputs)))
    for kind in range(10):
        m.write(obj+0x2268,kind)
        results['champions'].append([kind,m.call(0x4a9920,obj)])
    for idx in (49999,50000,51000,51001,55999,56000,60000,60001):
        m.write(obj+0x1d8,idx)
        results['monsters'].append([idx,m.call(0x501350,obj)&255])
    for skill in (42,43,44):
        m.write(obj+0x3008,10250)
        m.write(buffer,0)
        m.call(0x7d46a0,obj,skill,buffer,4)
        results['recalls'].append([skill,m.read(obj+0x3008)])
    # 原 +2CC 对 4 的方向替换、横向镜像和另外两轴的直接相加。
    controlling = 1
    for direction in (0,1):
        outputs.clear()
        for row in (results['clouds'][0]['objects'][0],results['lava'][1]['objects'][0],
                    results['lava'][5]['objects'][0]):
            data=bytes.fromhex(row['additional'])
            m.cpu.mem_write(buffer,data)
            m.call(0x4fa8f0,actor,row['index'],row['parameter'],0,0,*row['xyz'],row['direction'],
                   0,len(data),buffer,0,0)
        results['offsets'].append(list(outputs))
    return results


class TestWitchPotions(unittest.TestCase):
    """同版本二进制与落盘证据的字节对比。"""

    def test_native(self):
        """零、一、二及未学档位、两种亲和等级、失败双爆和观察席均单独断言。"""
        data = native_rows()
        self.assertEqual(data,json.loads(OUT.read_text(encoding='utf8')))
        self.assertEqual([len(row['objects']) for row in data['dolls']], [0,1,1,0])
        self.assertEqual(data['recalls'], [[42,10250],[43,0],[44,10250]])
        self.assertEqual(data['caps'], [3,1])
        for row in data['travel']:
            self.assertEqual(row['calls'],(['501C80'] if row['grade']==0 else []) if row['grade'] in (0,3)
                             else [[0,10,10,0,0,1],[1,0,0,0,0,0],[row['direction'],4,0]])
        self.assertEqual([[o['xyz'] for o in batch] for batch in data['offsets']],
                         [[[300,230,210],[240,245,40],[240,245,10]],
                          [[500,230,210],[560,245,40],[560,245,10]]])
        for row in data['lava']:
            self.assertEqual([o['index'] for o in row['objects']],
                             ([23045,23045] if row['grade']==0 else [23044]) if row['controller'] else [])
            for obj in row['objects']:
                self.assertEqual(len(bytes.fromhex(obj['additional'])),[2,15,33][row['grade']])

    def test_weapon_costs(self):
        """读取原职业五套武器参数，在未声明武器类型时核对 5631F0、563460 的实际返回。"""
        exe = OriginalSkills()
        pvf = Archive.open(ROOT/'dnf-client/Script.pvf')
        raw = pvf.read('character/mage/mage.chr').decode('cp949')
        rates = list(map(float,re.search(r'\[weapon skill info\]([^\[]*)',raw)[1].split()))
        chain = dict(job=3,mode=0,slots=[dict(equipment=[],appendage=[]) for _ in range(23)],ai=None)
        for idx in (43,99,101):
            text=pvf.read('skill/mage/'+NAMES[idx]+'.skl').decode('cp949')
            self.assertNotIn('[weapon effect type]',text)
            for cool in re.findall(r'\[cool time\]\s*(\d+)',text):
                data=dict(weapon_effect_type='None',command_cool_time_reduction=0,command_mp_reduction=0,
                          consume_mp=[int(re.search(r'\[consume MP\]\s*(\d+)',text)[1])],cool_time=[int(cool)],
                          static_data=[],level_info=[],consume_items=[])
                for weapon in range(5):
                    owner=dict(skill_mp_multiplier=1,cool_time_multiplier=1,chain=chain,
                               weapon_multipliers=rates[weapon*4:weapon*4+4])
                    result=exe.skill_case(dict(index=idx,level=1,data=data,command_advantage=False,
                                               owner=owner,reads=[],now_ms=0,duration_ms=0,clocks=[],consume_maximum=2))
                    self.assertEqual((result['mp'],result['cool_time']),(40 if idx==43 else 80,int(cool)))


if __name__=='__main__':
    if '--write' in sys.argv:
        OUT.write_text(json.dumps(native_rows(),indent=2)+'\n',encoding='utf8')
    else:
        unittest.main()
