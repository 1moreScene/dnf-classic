"""73、74 同版原生指令，用私有 PE 映像核对权重、状态、固定值、附加字节及抗性。"""
from pathlib import Path
from unittest.mock import patch
import hashlib
import struct

import math
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_ESI, UC_X86_REG_ESP, UC_X86_REG_EDI

import reference_mage_exe as mage
from reference_game_windows_exe import OriginalGameWindows
from reference_skill_exe import OriginalSkills
from reference_pvf import Archive

ROOT = Path(__file__).resolve().parents[1]


def test_mage_elementalist_awakening_cast():
    """执行 7407DD 的 74 分支，释放时间 -1 始终保留，与 S0 无关。"""
    with patch.object(mage, 'SPELLS', {74: 'elementalshower'}):
        rows = mage.casting_arguments()
    for row in rows:
        # 这里从 7407DD 进入，绕过了更早的跳跃可用性判定。空中附加项只验证向量写法。
        tail = [1000,1000,-1,0,1] if row['state']==6 else []
        assert row['output']['arguments'] == [0, 0, 74, row['prepare'], -1, 2, 4, 0]+tail
        assert row['output']['state'] == 10
        assert row['output']['priority'] == 1


def test_mage_elementalist_awakening_pvf():
    """验证等级上限、技能编号与 S14 后的静态表，容器直接读取当前 PVF。"""
    path = ROOT / 'dnf-client/Script.pvf'
    assert hashlib.sha256(path.read_bytes()).hexdigest() == 'a3c310fac8d741d1dea7a06ef6a33c356efc51901b0a4bb40ed2c7767ec54697'
    a = Archive.open(path)
    for name, limit in [('elementalweak', 10), ('elementalshower', 20)]:
        script = ' '.join(a.read(f'skill/mage/{name}.skl').decode('cp949').split())
        assert '[growtype maximum level] 0 0 0 0 0' in script
        assert f'[second growtype maximum level] 0 0 {limit} 0 0 0 0 0 0 0' in script
        assert '[weapon effect type]' not in script
    assert mage.level_columns(a, 'skill/mage/elementalweak.skl', 1) == [3, -3, 5000]
    assert mage.level_columns(a, 'skill/mage/elementalshower.skl', 1) == [218, 871, 40, 545, 2178]
    assert mage.static_columns(a, 'skill/mage/elementalshower.skl')[14::2] == [15,16,18,17,57,56,26,31,27,59,58,55]


def test_mage_elementalist_awakening_weights():
    """7501BE 原比较、整数阈值及 72C1F0 的按余数分组。外部只提供 S8 和随机源。"""
    m = OriginalGameWindows()
    actor = m.manager + 0x1000
    m.cpu.mem_write(0x562570, bytes.fromhex('b80a000000c20800'))
    m.cpu.mem_write(0x92B830,b'\xa1'+struct.pack('<I',m.manager)+b'\xc3')
    for weights,expected,dominant in [
        ((0,0,0,0),(1,1,1,1),0), ((1,3,3,4),(0,3,3,4),3),
        ((9,10,40,41),(0,10,40,41),3), ((5,10,10,5),(5,10,10,5),1),
    ]:
        m.write(actor+0x3854,*weights)
        for register,value in ((UC_X86_REG_EBP,m.stack-0x100),(UC_X86_REG_ESP,m.stack-0x1000),
                               (UC_X86_REG_ESI,actor),(UC_X86_REG_EDI,0)):
            m.cpu.reg_write(register,value)
        m.cpu.emu_start(0x7501BE,0x750260,count=1000)
        assert struct.unpack('<4i',m.cpu.mem_read(actor+0x3854,16))==expected
        assert m.read(m.stack-0x100+8)==dominant
        for draw in [0,1,2,3,4,5,10,20,45,99,100]:
            m.write(m.manager,draw)
            assert m.call(0x72C1F0,actor)==next(i for i in range(4) if draw%sum(expected)<sum(expected[:i+1]))


def test_mage_elementalist_awakening_mastery():
    """执行完整 72D990，保留实际 x87、精通映射与截断。"""
    m = OriginalSkills()
    m.write_i(m.actor_table + 0x670,m.code + 0x1400)
    m.cpu.mem_write(m.code + 0x1400,bytes.fromhex('b801000000c20400'))
    m.write_i(m.actor_table + 0x6A0,m.code + 0x1440)
    m.cpu.mem_write(m.code + 0x1440,b'\xb8'+struct.pack('<I',m.skill)+bytes.fromhex('c20400'))
    m.cpu.mem_write(0x562690,bytes.fromhex('b80a000000c22000'))
    m.reset()
    m.protect(m.skill+0x70,0)
    for value,result in [(218,239),(871,958),(545,599),(2178,2395),(100,109)]:
        assert m.call(0x72D990,[2,74,value],receiver=m.actor)==result


def test_mage_elementalist_awakening_drop_writer():
    """运行 72DC00 的四个物件入口直到 4FA610，检查运动资料和七字节原缓冲。"""
    m = OriginalGameWindows()
    actor, table, motion, data = (m.manager + n * 0x1000 for n in range(1, 5))
    m.write(actor, table)
    m.write(table + 0x2D4, table + 0x400)
    m.cpu.mem_write(table + 0x400, b'\xb8' + struct.pack('<I', motion) + bytes.fromhex('c20400'))
    m.write(0xFC5CAC, 7, data, 0)
    # 控制权、抽取的组和随机数由测试给出。72D990 已独立验证，这里取无精通结果。
    for address, slot in [(0x4A8E70, 0), (0x72C1F0, 4), (0x92B830, 8)]:
        m.cpu.mem_write(address, b'\xa1' + struct.pack('<I', m.manager + slot) + b'\xc3')
    m.cpu.mem_write(0x72D990, bytes.fromhex('8b44240cc20c00'))
    m.cpu.mem_write(0x4FA610, b'\xc3')
    packets = []

    def create(cpu, address, size, user):
        """只截获公共生成入口的原始参数，保持上层 x86 堆栈清理。"""
        stack = cpu.reg_read(UC_X86_REG_ESP)
        args = struct.unpack('<10I', cpu.mem_read(stack + 4, 40))
        packets.append((args, bytes(cpu.mem_read(args[7], args[6]))))

    m.cpu.hook_add(UC_HOOK_CODE, create, begin=0x4FA610, end=0x4FA610)
    for group in range(4):
        for flag, drop, explosion, size in [(0, 218, 871, 130), (1, 545, 2178, 160)]:
            for control in [0, 1]:
                m.write(m.manager, control, group, flag)
                m.call(0x72DC00, actor, 420, 240, drop, explosion, size, flag)
                assert len(packets) == control
                if control:
                    args, payload = packets.pop()
                    assert args == (actor, 23033 + group, drop, motion, 0, 0, 7, data, 0, 0)
                    assert payload == struct.pack('<IHB', explosion, size, flag)
                    assert (m.read(motion), m.read(motion + 4), m.read(motion + 0x58)) == (420, 240, 1 - flag)


def test_mage_elementalist_awakening_drop_reader():
    """5F9780 原 +374 安装额外伤害，只在最终轮改爆炸 ATK 的反应。"""
    m = OriginalSkills()
    obj,table,data=m.actor+0x1000,m.actor_table+0x1000,m.actor+0x6000
    m.write_i(table+0x198,m.code+0x1200)
    m.cpu.mem_write(m.code+0x1200,bytes.fromhex('33c0c3'))
    for address,code in [(0x4A9D80,'c20800'),(0xADDAC0,'c20400'),(0xC5BA03,'33c0c3')]:
        m.cpu.mem_write(address,bytes.fromhex(code))
    scales=[]
    def scale(cpu,address,size,user):
        """记录四个动画实例收到的 ADDAC0 入参。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        scales.append(struct.unpack('<f',cpu.mem_read(sp+4,4))[0])
    m.cpu.hook_add(UC_HOOK_CODE,scale,begin=0xADDAC0,end=0xADDAC0)
    for final,damage,size in [(0,871,130),(1,2178,160)]:
        m.reset()
        scales.clear()
        m.write_i(obj,table)
        m.write_i(obj+0x42C,m.skill)
        m.write_i(obj+0x430,m.skill+0x1C8)
        m.write_i(m.skill+0xEC,1)
        m.protect(m.skill,0)
        m.write_i(obj+0xF4,m.actor+0x7100)
        m.cpu.mem_write(data,struct.pack('<IHB',damage,size,final))
        m.call(0x5F9780,[data,7],receiver=obj)
        assert len(scales)==4 and all(math.isclose(scale,size/100,rel_tol=1e-6) for scale in scales)
        assert m.read_i(m.skill+0xEC)==1+final
        assert m.read_i(obj+0x880)==final
        fixed=m.call(0x402180,[],receiver=m.skill)
        assert struct.unpack('<f',struct.pack('<I',fixed))[0]==damage


def test_mage_elementalist_awakening_resistance():
    """5D6730 的基值和倍率运算，沿用原 402180、4AE350 两份池读写。"""
    m=OriginalSkills()
    target=m.actor+0x2000
    m.write_i(0x108D90C,1)
    m.cpu.mem_write(0x108D904,struct.pack('<f',0.5))
    for base,rate,change,floor,expected in [(10,1,3,-3,7),(0,1,3,-3,-3),(-5,1,3,-3,-5),(1,2,3,-3,-2),(1,.5,30,-3,-6)]:
        m.reset()
        for offset,value in [(0x70,2),(0x74,change),(0x78,floor)]:
            m.write_i(m.skill+offset,value)
        m.protect(target+0x78,base)
        m.cpu.mem_write(target+0x98,struct.pack('<f',rate))
        m.call(0x5D6730,[target],receiver=m.skill)
        actual=m.call(0x402180,[],receiver=target+0x78)
        assert actual==expected,(base,rate,change,floor,actual,expected)
    assert struct.unpack('<13I',m.cpu.mem_read(0xD48B7C,52))==(23023,23021,23012,23015,23013,23014,23027,23025,23020,23033,23034,23035,23036)


def test_mage_elementalist_awakening_hit_filter():
    """执行 5D6980 至真实目标分配入口，用允许和拒绝两类物件逐项验证 D48B7C 边界。"""
    m = OriginalGameWindows()
    table, source, target, definition, attack = (m.manager + n * 0x1000 for n in range(1, 6))
    # +2C 按实参掩码校验对象，+1A0 及 +1A8 仅交回私有资料。
    m.write(source, table, 0x21)
    m.write(target, table, 0x11)
    m.write(table + 0x2C, table + 0x400)
    m.cpu.mem_write(table + 0x400, bytes.fromhex('8b4104 23442404 3b442404 0f94c0 c20400'))
    m.write(table + 0x1A0, table + 0x420)
    m.cpu.mem_write(table + 0x420, b'\xb8' + struct.pack('<I', definition) + b'\xc3')
    m.write(table + 0x1A8, table + 0x430)
    m.cpu.mem_write(table + 0x430, b'\xb8' + struct.pack('<I', attack) + b'\xc3')
    m.cpu.mem_write(0x4700D0, bytes.fromhex('8b4104c3'))
    accepted = []

    def allocate(cpu, address, size, user):
        """到达 5D6A32 说明类别、元素和伤害都过门。终止于真实分配之前。"""
        accepted.append(m.read(definition))
        cpu.emu_stop()

    m.cpu.hook_add(UC_HOOK_CODE, allocate, begin=0x5D6A32, end=0x5D6A32)
    for index in range(23001, 23044):
        m.write(definition, index)
        for stuck, damage, elements in [(1, 1, 1), (0, 0, 1), (0, 1, 0), (0, 1, 1)]:
            m.write(0, 0)
            m.write(attack + 4, damage)
            m.write(attack + 0x44, elements)
            m.call(0x5D6980, m.manager, source, target, 0, stuck)
    assert accepted == [23012, 23013, 23014, 23015, 23020, 23021, 23023, 23025,
                        23027, 23033, 23034, 23035, 23036]


def test_mage_elementalist_awakening_grab():
    """执行魔法师 +30C 到公共抓取资格检查边界，准备可抓、释放拒绝。"""
    m = OriginalSkills()
    m.cpu.mem_write(0x4BC280, bytes.fromhex('b801000000c20800'))
    for phase, skill, style, expected in [(0, 74, 0, 1), (1, 74, 0, 0), (1, 74, 1, 1), (1, 73, 0, 1)]:
        m.reset()
        m.protect(m.actor + 0x1E20, 10)
        m.protect(m.actor + 0x2CF0, phase)
        m.write_i(m.actor + 0x2CF8, style)
        m.protect(m.actor + 0x2CFC, skill)
        assert m.call(0x72DB30, [0, 0], receiver=m.actor) & 255 == expected


if __name__ == '__main__':
    for name,check in list(globals().items()):
        if name.startswith('test_'):
            check()
            print(name)
