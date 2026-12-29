"""仅在隔离 CPU 执行 Citris-60 的变身与斗神意志读写和分支。"""
import hashlib
import json
from pathlib import Path
import struct
import sys
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EDI,
    UC_X86_REG_ESI, UC_X86_REG_ESP, UC_X86_REG_EIP, UC_X86_REG_ECX,
)

from reference_game_windows_exe import OriginalGameWindows
from reference_mage_exe import level_columns, static_columns
from reference_pvf import Archive
from reference_skill_exe import OriginalSkills
from test_monster_height import NativeHeight, body
from test_pvp_balance import native

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / 'docs/pvf-script/evidence/battle-mage-teana.json'


def waiting_frames(archive):
    """从真实待机 ANI 取第零帧，原法师按职业基础外观使用 0000 号皮肤。"""
    images = {}
    root = ROOT / 'dnf-client'
    for name in ('job', 'battle-mage'):
        index = json.loads((root / f'{name}-resources.json').read_text(encoding='utf8'))
        for pack in index['packages']:
            for row in pack['entries']:
                images[row['path'].lower()] = (root / pack['output'], row['offset'], row['bytes'])
    skin = 'sprite/character/mage/equipment/avatar/skin/mg_body%04d.img'
    images[skin] = images[skin % 0]
    for motion in ('bellatrix/staynone', 'stay'):
        yield body(archive, images, f'character/mage/animation/{motion}.ani')


def pvp_rows(archive, skill_path):
    """复用决斗场原表和 562760 调用现场，再按 746A20 的参数执行 562690 及 B1AF30。"""
    etc = archive.read('etc/etcparameter.etc').decode('cp949')
    values = list(map(float, etc.split('[PVP equalization]')[1].split('[/PVP equalization]')[0].split()))
    rows = [values[i:i+13] for i in range(0,len(values),13)]
    rate = float(etc.split('[PVP skill damage equalization rate]')[1].split()[0])
    skill = archive.read(skill_path).decode('cp949')
    mode = skill.split('[pvp]')[1].split('[/pvp]')[0]
    width, *columns = map(int, mode.split('[level info]')[1].split('[')[0].split())
    x = OriginalSkills()
    damages = []
    for i in (6,7,8,9,10,11,12,14,15):
        d = native(x, rows, rate, columns[i::width], 60, 1, 0, 20, 30, 48, 2)
        damages.append([i, d])
    x.write_vector(x.skill+0x23c, [columns[i::width] for i in range(3)], 16,
                   lambda at, vs: x.write_vector(at, vs, 8, x.protect))
    defenses = []
    for actual, registered in ((48,48), (48,60), (59,60), (60,48), (60,60)):
        d = x.call(0x562690, [2,1,0,actual,registered,1,0,0])
        assert x.cpu.reg_read(UC_X86_REG_EIP) == x.stop
        defenses.append([actual,registered,d])
    return dict(damages=damages, defenses=defenses)


def native_hud():
    """执行扩展栏创建、角色虚表与图像分派，记录送入绘图和公共冷却函数的原坐标。"""
    m = OriginalGameWindows()
    cpu = m.cpu
    manager, actor, form, surface, hud, parent = [m.manager + i for i in
        (0, 0x1000, 0x6000, 0x7000, 0x8000, 0xa000)]
    m.write(0x108C6F0, manager)
    m.write(0x10DC134, actor)
    m.write(0x116A524, surface)
    m.write(surface + 8, 7)
    m.write(actor, 0xDF304C)
    m.write(actor + 0xD4, manager)
    m.write(actor + 0x3608, form)
    m.write(form, form + 0x100)
    m.write(form + 0x168, m.stop + 0x68)
    cpu.mem_write(m.stop + 0x68, bytes.fromhex('b801000000c3'))
    m.write(form + 0xB8, 1)
    m.write(form + 0xE4, 1)
    # 保留 BCBAF0 和 B96E80 的原虚表，跳过设备提交、游戏时钟与状态整数访问器。
    images = [m.manager + 0xb000 + 0x100*i for i in range(5)]
    m.write(actor + 0x36D8, *images)
    for image in images:
        m.write(image, 0xEE460C)
    for address, code in [(0x402180, '8b01c3'), (0xBC3B90, '31c0c3'), (0xB96EF0, 'c23000'),
                          (0x401E80, 'c3')]:
        cpu.mem_write(address, bytes.fromhex(code))
    cpu.hook_add(UC_HOOK_CODE, m.allocate, begin=0x401E80, end=0x401E80)

    def capture(cpu, address, size, user):
        """在图像虚函数和冷却入口取前两个实参。"""
        xy = list(struct.unpack('<2i', cpu.mem_read(cpu.reg_read(UC_X86_REG_ESP) + 4, 8)))
        if address == 0xB96EF0:
            index = images.index(cpu.reg_read(UC_X86_REG_ECX))
            assert index == (0, 1, 3)[len(draw)]
            draw.append(xy)
        else:
            cooldown.append(xy)

    def run(start, end):
        """限定原片段的栈和返回点，避免截断执行被误记成空结果。"""
        cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x800)
        cpu.reg_write(UC_X86_REG_EBP, m.stack)
        cpu.emu_start(start, end, count=20000)
        assert cpu.reg_read(UC_X86_REG_EIP) == end

    for address in (0xB96EF0, 0x483A20):
        cpu.hook_add(UC_HOOK_CODE, capture, begin=address, end=address)
    m.control(parent, (0, 416, 640, 64))
    m.write(hud + 8, parent)
    cpu.reg_write(UC_X86_REG_ESI, hud)
    cpu.reg_write(UC_X86_REG_EBX, 0)
    m.write(0x108D7B8, 1)
    run(0xA4BFDB, 0xA4C061)
    slots = m.children(parent)
    upper = [list(struct.unpack('<4i', cpu.mem_read(slot + 0x14, 16))) for slot in slots]
    rows = []
    for mode, extended in ((0, 0), (0, 1), (1, 1), (2, 1)):
        draw, cooldown = [], []
        m.write(manager + 4, mode)
        m.write(0x108D7B8, extended)
        m.call(0xA42F20, hud, extended)
        assert all(cpu.mem_read(slot + 0x10, 1)[0] == extended for slot in slots)
        run(0xA54C8B, 0xA54CAC)
        assert cooldown == draw[1:]
        rows.append([mode, extended, *draw])
    return dict(upper=upper, commands=rows)


def native_rows():
    """取同版技能原列。仅代替技能值、场景、时钟、状态队列和资源查询。"""
    path = ROOT / 'dnf-client/Script.pvf'
    archive = Archive.open(path)
    skill_path = 'skill/mage/bellatrix.skl'
    combo_path = 'skill/mage/combomastery.skl'
    static = static_columns(archive, skill_path)
    threshold = static_columns(archive, combo_path)
    level = level_columns(archive, skill_path, 1)
    results = dict(exe=hashlib.sha256((ROOT/'raw-exe/DNF.exe').read_bytes()).hexdigest(),
                   pvf=hashlib.sha256(path.read_bytes()).hexdigest(), static=static,
                   level=level, threshold=threshold, combo=[], return_gate=[], hp=[],
                   entry=[], change_status=[], explosion=[], pvp=pvp_rows(archive, skill_path))
    results['attack_types'] = {
        path: archive.read(path).decode('cp949').split('[attack type]')[1].split('`')[1]
        for path in sorted(archive.by_path)
        if 'mage/attackinfo/bellatrix' in path and path.endswith('.atk')
    }
    m = OriginalGameWindows()
    table, actor, form, scene, skill, buf, arg = [
        m.manager+n for n in (0, 0x1000, 0x6000, 0x7000, 0x8000, 0x9000, 0xA000)]
    m.write(actor, table)
    m.write(actor+0x3608, form)
    m.write(actor+0x3914, form)
    m.write(actor+0xD4, scene)
    m.write(scene+0x114, m.manager)
    m.write(form, table, actor)
    m.write(form+0x80, static[5])
    m.write(form+0x88, level[0])
    m.write(0xFC5CAC, 256, buf, 0)
    for offset, code in ((0x68, 'b801000000c3'), (0x670, 'c20400'), (0x6A0, 'c20400'),
                         (0x2A0, 'c21400'), (0x78C, 'c21000'), (0x240, 'c3'),
                         (0x98, 'c20c00'), (0x9C, 'c3')):
        m.write(table+offset, m.stop+offset)
        m.cpu.mem_write(m.stop+offset, bytes.fromhex(code))
    for address, code in ((0x402180,'8b01c3'), (0xBC3B90,'c3'), (0x562570,'c20800'),
                          (0x549790,'c20400'), (0x733980,'c21000'), (0x562690,'c22000')):
        m.cpu.mem_write(address, bytes.fromhex(code))

    def boundary(cpu, address, size, user):
        """记录真正发送的状态向量、能力种类及修改值。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        if address == m.stop+0x670:
            cpu.reg_write(UC_X86_REG_EAX, rank)
        elif address == m.stop+0x6A0:
            cpu.reg_write(UC_X86_REG_EAX, skill)
        elif address == 0x549790:
            assert m.read(sp+4) == 0
            cpu.reg_write(UC_X86_REG_EAX, count)
        elif address == 0x562570:
            cpu.reg_write(UC_X86_REG_EAX, columns[m.read(sp+4)])
        elif address == 0x562690:
            cpu.reg_write(UC_X86_REG_EAX, levels[m.read(sp+4)])
        elif address == m.stop+0x98:
            changes.append(list(struct.unpack('<iif',cpu.mem_read(sp+4,12))))
        elif address == 0xBC3B90:
            cpu.reg_write(UC_X86_REG_EAX, elapsed)
        elif address == m.stop+0x240:
            cpu.reg_write(UC_X86_REG_EAX, before)
        elif address == 0x733980:
            row['search'] = list(struct.unpack('<4i', cpu.mem_read(sp+4,16)))
            cpu.reg_write(UC_X86_REG_EAX, count)
        elif address == m.stop+0x78C:
            row['use'] = list(struct.unpack('<4i', cpu.mem_read(sp+4,16)))
            cpu.reg_write(UC_X86_REG_EAX, available)
        elif address == m.stop+0x2A0:
            v = m.read(sp+8)
            start, end = m.read(v+4), m.read(v+8)
            row['arguments'] = list(struct.unpack('<'+'i'*((end-start)//4), cpu.mem_read(start,end-start)))
            row['state'], row['priority'] = m.read(sp+4), m.read(sp+12)
        elif address in (0x740125, 0x740173):
            cpu.emu_stop()

    def run(start, end, ebx=0):
        """从已完成上游查询的现场进入，要求原指令到达指定出口。"""
        m.cpu.mem_write(m.stack-0x1800, bytes(0x1800))
        for reg, val in ((UC_X86_REG_ESI,actor), (UC_X86_REG_EDI,skill),
                         (UC_X86_REG_EBX,ebx), (UC_X86_REG_EBP,m.stack-0x100),
                         (UC_X86_REG_ESP,m.stack-0x1000)):
            m.cpu.reg_write(reg, val)
        m.cpu.emu_start(start, end, count=30000)
        return m.cpu.reg_read(UC_X86_REG_EIP)

    m.cpu.hook_add(UC_HOOK_CODE, boundary)
    for slot in (0xF4,0x100,0x2F4,0x394,0x3B4):
        m.write(table+slot,m.read(0xDF304C+slot))
    m.write(table+0x75C,m.stop+0x75C)
    m.cpu.mem_write(m.stop+0x75C,bytes.fromhex('31c0c3'))
    m.cpu.mem_write(0x404590,bytes.fromhex('c20400'))
    # 4DC850 的普攻路径在执行职业技能登记之前已通过 +798 开放全部派生指令。
    assert m.read(0x4DCA9C+8*4)==0x4DC95A and m.read(0xDF304C+0x798)==0x72CDA0
    assert run(0x72CF89,0x72CFB9)==0x72CFB9
    results['attack_commands']=[m.read(form+off)&255 for off in (0xB8,0xE4,0x110)]
    # 32[0] 的每次更新关闭受击框，退出恢复。保留 +2F4 真正的派发，替代附加物销毁和残影移除。
    assert m.read(0x7430D0+4*(m.read(0x743134+32)&255))==0x73D69F
    m.write(table+0x64,m.stop+0x64)
    m.cpu.mem_write(m.stop+0x64,bytes.fromhex('c20400'))
    m.cpu.mem_write(0x5BA0E0,bytes.fromhex('c3'))
    results['return_hitbox']=[]
    for stage in (0,1):
        m.write(actor+0x35E0,stage)
        m.write(actor+0x49D,1)
        assert run(0x73D69F,0x73EA9A)==0x73EA9A
        results['return_hitbox'].append(m.read(actor+0x49D)&255)
        if stage==0:
            assert run(0x743BC7,0x743BF5)==0x743BF5
            results['return_hitbox'].append(m.read(actor+0x49D)&255)
    # 756090 / 755F00 将同一角色身高置回 -1，按 4CBDCB 原判定重读实际待机首帧。
    results['height_cache'] = []
    height = NativeHeight()
    m.write(0x1164314, 0)
    for i,(entry,first) in enumerate(zip((0x756090,0x755F00),waiting_frames(archive),strict=True)):
        motion=m.manager+0xB000+i*0x1000
        NativeHeight.frame(m, motion, **first)
        m.write(actor+(0x362C if i==0 else 0x1AF4),motion)
        m.write(actor+0x3608,form if i==0 else 0)
        m.call(entry,form,0)
        assert m.read(actor+0x15C)==0xFFFFFFFF
        assert run(0x4CBDCB,0x4CBE6E)==0x4CBE6E
        top, width = height.measure(motion=first)
        assert m.read(actor+0x15C)==top
        results['height_cache'].append([first['xy'][1],first['trim'][1],top,width])
    m.write(actor+0x3608,form)
    motion=m.manager+0xD000
    m.write(actor+0xD8,motion)
    m.write(motion+0x12C,motion+0x600)
    results['warning']=[]
    for relative in (-1,0,250,499,500,501,750,999,1000,4999,5000):
        m.cpu.mem_write(motion+0x600,bytes(24))
        elapsed=level[0]-5000+relative
        m.call(0x755F60,form)
        mode,_,_,rgba,mono=struct.unpack('<5I',m.cpu.mem_read(motion+0x604,20))
        results['warning'].append([relative,mode,rgba>>24,mono])
    results['combo_frames'] = [m.call(0x731510,actor,i) for i in (0,1)]
    results['jump_dash'] = [m.call(0x7AA3B0+i*0x20, actor) for i in range(4)]
    columns = threshold
    for rank in (0,1):
        for count in sorted({0,101,*(n+i for n in threshold for i in (-1,0))}):
            assert run(0x72E067,0x72E0BB) == 0x72E0BB
            results['combo'].append([rank,count,m.cpu.reg_read(UC_X86_REG_EBX)])
    for rank in (1,6):
        levels = level_columns(archive,combo_path,rank)
        for stage in range(1,7):
            changes = []
            m.cpu.mem_write(arg,bytes([stage]))
            m.write(m.stack-0x100+12,arg)
            m.cpu.reg_write(UC_X86_REG_EBP,m.stack-0x100)
            m.cpu.reg_write(UC_X86_REG_ESP,m.stack-0x1000)
            m.cpu.reg_write(UC_X86_REG_ESI,actor)
            m.cpu.reg_write(UC_X86_REG_EAX,84)
            m.cpu.emu_start(0x739F2D,0x73A06F,count=30000)
            results['change_status'].append(dict(rank=rank,stage=stage,changes=changes))
    columns = static
    for count in (0, static[0]-1, static[0], static[0]+1):
        for available in (0,1):
            row = dict(count=count, available=available)
            row['exit'] = f'{run(0x74008A,0x740112):06X}'
            results['entry'].append(row)
    for hp in (-1,0,1,level[1]):
        m.write(form+0x70,hp)
        for elapsed in (0,static[5]-1,static[5],level[0]-1,level[0],level[0]+1):
            results['return_gate'].append([hp,elapsed,m.call(0x754610,form)])
    for before in (1000,):
        for requested in (-100,0,50,51,999,1000,1001):
            m.write(form+0x70,level[1])
            m.write(arg,requested)
            m.write(m.stack,m.stop,arg,0)
            m.cpu.reg_write(UC_X86_REG_ESP,m.stack)
            m.cpu.reg_write(UC_X86_REG_ECX,form)
            m.cpu.emu_start(0x755FF0,0x756043,count=100)
            left = m.cpu.reg_read(UC_X86_REG_EAX) if requested<before else level[1]
            results['hp'].append([before,requested,m.read(arg),left])
    for hit in (bytes(range(18)),struct.pack('<HH6hBB',0x112,9,470,231,40,0,0,0,1,0)):
        m.cpu.mem_write(arg,hit)
        m.cpu.reg_write(UC_X86_REG_EBP,m.stack-0x100)
        m.cpu.reg_write(UC_X86_REG_ESP,m.stack-0x1000)
        m.cpu.reg_write(UC_X86_REG_ESI,arg)
        m.cpu.reg_write(UC_X86_REG_EBX,0)
        m.write(m.stack-0x100+12,len(hit))
        m.cpu.emu_start(0x7336CE,0x7338A8,count=30000)
        results['explosion'].append(bytes(m.cpu.mem_read(buf,m.read(0xFC5CB4))).hex())
    return results


class BattleMageTeana(unittest.TestCase):
    """核对原始边界和可复核快照，避免把一次抄录当成执行结果。"""

    def test_native_hud(self):
        """原入口只由底栏模式决定纵坐标，扩展槽可见性不会改变变身图标。"""
        from reference_npk import parse_img
        data = native_hud()
        self.assertEqual(data['upper'], [[378 + 30*i, 405, 28, 28] for i in range(6)])
        for mode, extended, plate, upper, swing in data['commands']:
            y = 445 if mode else 389
            self.assertEqual([plate, upper, swing], [[404, y], [412, y+5], [443, y+5]],
                             (mode, extended))
        root = ROOT / 'dnf-client'
        manifest = json.loads((root / 'battle-mage-resources.json').read_text(encoding='utf8'))
        package, entry = next((p, e) for p in manifest['packages'] for e in p['entries']
                              if e['path'].lower() == 'sprite/character/mage/effect/bellatrix/ui.img')
        with (root / package['output']).open('rb') as archive:
            archive.seek(entry['offset'])
            image = archive.read(entry['bytes'])
        self.assertEqual(hashlib.sha256(image).hexdigest(), entry['sha256'])
        frame = parse_img(image)['frames'][0]
        self.assertEqual([frame[k] for k in ('trim_x', 'trim_y', 'width', 'height')], [0, 0, 75, 35])
        self.assertEqual(data['commands'][1][2][1] + frame['height'] - data['upper'][0][1], 19)

    def test_native(self):
        """核对门槛、状态出口、独立 HP、连击阶级、双层状态和爆炸附加数据。"""
        data = native_rows()
        self.assertEqual(json.loads(OUT.read_text(encoding='utf8')),data)
        self.assertEqual(data['combo_frames'],[4,4])
        self.assertEqual(data['jump_dash'],[1,3,6,6])
        self.assertEqual(data['attack_commands'],[1,1,1])
        self.assertEqual(data['return_hitbox'],[0,1,1])
        self.assertEqual(len(data['attack_types']),8)
        for path,kind in data['attack_types'].items():
            self.assertEqual(kind,'[magic]' if path.startswith('passiveobject/') else '[physic]')
        self.assertEqual([r[2:] for r in data['height_cache']],[[134,114],[84,32]])
        for y,trim,height,_ in data['height_cache']:
            self.assertEqual(height,-y-trim)
        for t,mode,alpha,mono in data['warning']:
            self.assertEqual((mode,alpha,mono),(0,(500-abs(t%1000-500))//5,int(t>=0)))
        for row in data['entry']:
            self.assertEqual('use' in row,row['count']>=4)
            self.assertEqual('state' in row,row['count']>=4 and row['available']==1)
            if 'state' in row:
                self.assertEqual((row['state'],row['arguments'],row['priority']),(31,[0],0))
        for rank,count,stage in data['combo']:
            self.assertEqual(stage,rank*sum(v<=count for v in data['threshold']))
        for row in data['change_status']:
            self.assertEqual([change[0] for change in row['changes']],[0,27])
        for hp,elapsed,result in data['return_gate']:
            self.assertEqual(result,int(elapsed>=data['static'][5] and (hp<=0 or elapsed>=data['level'][0])))
        for before,requested,after,left in data['hp']:
            self.assertEqual(after,max(before,requested))
            self.assertEqual(left,max(0,data['level'][1]-max(0,before-requested)))
        self.assertEqual(bytes.fromhex(data['explosion'][0]),
                         struct.pack('<HHB3IB',200,0,18,0,0,0,1)+bytes(range(18))+b'\0')


if __name__ == '__main__':
    if '--write' in sys.argv:
        OUT.write_text(json.dumps(native_rows(),ensure_ascii=False,indent=2)+'\n',encoding='utf8')
    else:
        unittest.main()
