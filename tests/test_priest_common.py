"""按原版 75C3BE 和 FE8650 执行圣职者公共武器门、状态参数及两次生命判定。"""
import hashlib
import json
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
    UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP,
)
from reference_game_windows_exe import OriginalGameWindows, ROOT
from reference_npk import filename_key, read_index
from priest_common_resources import GROUP, Archive, dependencies, load_sources, remaining, MOUNTED


class PriestCommon(unittest.TestCase):
    """执行固定版本的实际分派指令，替换角色虚方法、SKL 读取及场景倍率边界。"""

    def test_native_weapon_state(self):
        """基础允许表读取 +333C，逐条捕获 5619D0 的技能及使能位。"""
        m = OriginalGameWindows()
        owner = m.manager + 0x1000
        m.write(owner, m.manager)
        m.write(m.manager+0x6a0, m.stop+0x100)
        m.cpu.mem_write(m.stop+0x100, bytes.fromhex('8b442404c20400'))
        m.cpu.mem_write(0x5619d0, bytes.fromhex('c20400'))
        seen = []

        def enable(cpu, address, size, user):
            """+6A0 以编号作为测试记录地址，保留原生调用次序与实参。"""
            self.assertEqual(m.read(cpu.reg_read(UC_X86_REG_ESP)+4), 1)
            seen.append(cpu.reg_read(UC_X86_REG_ECX))

        m.cpu.hook_add(UC_HOOK_CODE, enable, begin=0x5619d0, end=0x5619d0)
        for held, skills in ((1,[1,11,41,5,49,50,85,88,93]), (0,[2,3,31,35,4,75,76,77,78,90])):
            seen.clear()
            m.write(owner+0x333c, held)
            for reg, value in [(UC_X86_REG_ESI,owner), (UC_X86_REG_EBX,1), (UC_X86_REG_ESP,m.stack)]:
                m.cpu.reg_write(reg,value)
            m.cpu.emu_start(0x75c3be,0x75c538,count=300)
            self.assertEqual(seen, skills)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_ESP),m.stack)

    def test_native_cancel(self):
        """756900 的 +798 逐项核查开启、禁用、未学习和离手门。仅在原指令中模拟学习 65。"""
        m = OriginalGameWindows()
        owner = m.manager + 0x1000
        m.write(owner, m.manager)
        m.write(m.manager+0x670, m.stop+0x100)
        m.write(m.manager+0x6a0, m.stop+0x200)
        m.cpu.mem_write(0x4a8e70, bytes.fromhex('b001c3'))
        m.cpu.mem_write(0x4dab60, bytes.fromhex('c20400'))
        m.cpu.mem_write(m.stop+0x100, bytes.fromhex('c20400'))
        m.cpu.mem_write(m.stop+0x200, bytes.fromhex('8b442404c20400'))
        m.cpu.mem_write(0x5619d0, bytes.fromhex('c20400'))
        pairs = [(1,6),(11,12),(2,59),(3,60),(31,32),(4,46),(8,9),(61,62),
                 (64,65),(43,44),(49,71),(41,72),(77,79),(78,80),(38,94),(85,95),(99,102)]
        passives, active = [], []

        def query(cpu, address, size, user):
            """所有 +670 等级均取同一测试等级，保留实际读到的编号。"""
            passives.append(m.read(cpu.reg_read(UC_X86_REG_ESP) + 4))
            cpu.reg_write(UC_X86_REG_EAX, learned)

        def record(cpu, address, size, user):
            """5619D0 的参数取低字节，寄存器高位不参与判定。"""
            active.append((cpu.reg_read(UC_X86_REG_ECX), m.read(cpu.reg_read(UC_X86_REG_ESP)+4)&255))

        m.cpu.hook_add(UC_HOOK_CODE,query,begin=m.stop+0x100,end=m.stop+0x100)
        m.cpu.hook_add(UC_HOOK_CODE,record,begin=0x5619d0,end=0x5619d0)
        for held, learned, requested, allowed in [(1,1,1,1),(0,1,1,1),(1,0,1,1),(1,1,0,1),(1,1,1,0)]:
            passives.clear()
            active.clear()
            m.write(owner+0x333c,held)
            m.write(owner+0x2c7f,allowed)
            m.call(0x756900,owner,requested)
            self.assertEqual(passives,[i for _,i in pairs] if requested and allowed else [])
            blocked={2,3,4,31,77,78} if held else {1,11,41,49,85}
            self.assertEqual(active,[(i,int(i not in blocked and learned and requested and allowed))
                                     for i,_ in pairs])

    def test_native_ranges(self):
        """75D1BB 的活体同队与包含边界，4ED814 的个人选择排除边界。"""
        m = OriginalGameWindows()
        owner, target = m.manager+0x1000, m.manager+0x6000
        m.write(owner,m.manager)
        m.write(target,m.manager)
        # 测试实例按 +4 和 +8 返回队伍与死亡位，距离存入施法者的 +12。
        for offset,data in [(0x1d0,'8b4104c3'),(0x400,'8b4108c3'),(8,'8b410cc20800')]:
            addr = m.stop+0x100+offset
            m.write(m.manager+offset,addr)
            m.cpu.mem_write(addr,bytes.fromhex(data))
        def passed(cpu, address, size, user):
            """到达遍历附着对象之前即停止，避免把虚构的场景列表交给净化。"""
            cpu.emu_stop()

        m.cpu.hook_add(UC_HOOK_CODE,passed,begin=0x75d1fe,end=0x75d1fe)
        for boundary in (1,139,373):
            for distance in (boundary-1,boundary,boundary+1):
                m.write(owner+4,11,0,distance)
                for team,dead in [(11,0),(10,0),(11,1)]:
                    m.write(target+4,team,dead)
                    m.write(m.stack+8,boundary)
                    for reg,value in [(UC_X86_REG_ESI,owner),(UC_X86_REG_EBX,target),
                                      (UC_X86_REG_EBP,m.stack),(UC_X86_REG_ESP,m.stack-200)]:
                        m.cpu.reg_write(reg,value)
                    m.cpu.emu_start(0x75d1bb,0x75d367,count=60)
                    result=m.cpu.reg_read(UC_X86_REG_EIP)
                    self.assertEqual(result==0x75d1fe,team==11 and not dead and distance<=boundary)
                m.cpu.reg_write(UC_X86_REG_EAX,distance)
                m.cpu.reg_write(UC_X86_REG_ECX,boundary)
                m.cpu.emu_start(0x4ed814,0x4ed818,count=2)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP)==0x4ed818,distance<boundary)

    def test_native_missing_target(self):
        """4E8E87…4E8ED2 分开验证缺省本人、已选择队员和选定后离场的空指针。"""
        m = OriginalGameWindows()
        owner, vector, data = m.manager+0x1000, m.manager+0x5000, m.manager+0x5100
        m.write(vector, 0, data)
        m.write(data, 1, 10)
        m.cpu.mem_write(0x40fe50, bytes.fromhex('8b4108c3'))
        m.cpu.mem_write(0x51cce0, bytes.fromhex('8b01c20400'))
        m.cpu.mem_write(0xc5ba03, bytes.fromhex('8b442404c3'))
        m.write(owner+0xd4, data+16)
        for n, member, expected in ((1, 0, owner), (2, data+128, data+128), (2, 0, 0)):
            m.write(vector+8, n)
            m.write(data+16, member)
            m.write(owner+0x2d28, 0xfefefefe)
            for reg, value in ((UC_X86_REG_ESI, owner), (UC_X86_REG_EBX, vector), (UC_X86_REG_ESP, m.stack)):
                m.cpu.reg_write(reg, value)
            m.cpu.emu_start(0x4e8e87, 0x4e8d7e, count=40)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x4e8d7e)
            self.assertEqual(m.read(owner+0x2d28), expected)

    def test_native_cure_control(self):
        """75D24C 仅销毁实际绑定该受体且本端控制的符文幽灵，保留类型和控制权查询边界。"""
        m = OriginalGameWindows()
        obj, target = m.manager+0x1000, m.manager+0x5000
        m.write(obj, m.manager)
        m.write(m.manager+0x2c, m.stop+0x100)
        m.write(m.manager+0x198, m.stop+0x200)
        m.write(m.manager+0x170, m.stop+0x300)
        m.cpu.mem_write(m.stop+0x100, bytes.fromhex('8b4104c20400'))
        m.cpu.mem_write(m.stop+0x200, bytes.fromhex('8b4110c3'))
        m.cpu.mem_write(m.stop+0x300, bytes.fromhex('ff4114c20400'))
        m.cpu.mem_write(0xc5ba03, bytes.fromhex('8b4424048b4008c3'))
        m.cpu.mem_write(0x4a8e70, bytes.fromhex('8b410cc3'))
        for mask in range(16):
            m.write(obj+4, int(bool(mask&1)), obj if mask&2 else 0,
                    int(bool(mask&4)), target if mask&8 else target+4, 0)
            for reg, value in ((UC_X86_REG_EDI, obj), (UC_X86_REG_EBX, target), (UC_X86_REG_ESP, m.stack)):
                m.cpu.reg_write(reg, value)
            m.cpu.emu_start(0x75d24c, 0x75d29b, count=48)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x75d29b)
            self.assertEqual(m.read(obj+20), int(mask == 15))

    def test_rune_placements(self):
        """按开放入口的 MAP 标签解析，区分场景坐标、怪物编号与物件编号。"""
        from audit_death_actions import placements
        root = ROOT/'dnf-client'
        pvf = Archive.open(root/'Script.pvf')
        maps = set()
        for group in ('dungeon-entry', 'dungeon-monster-objects', 'dungeon-monster-actions'):
            scripts = json.loads((root/f'{group}-resources.json').read_bytes())['scripts']
            maps.update(p for p in scripts if p.endswith('.map'))
        self.assertTrue(maps)
        ids = (1086, 1089, 51324, 51325, 51326, 51327)
        for path in sorted(maps):
            data = pvf.read(path)
            if not any(str(i).encode() in data for i in ids):
                continue
            for kind, index in placements(data.decode('cp949','replace')):
                self.assertNotIn(index, ids, (path, kind, index))

    def test_native_cast(self):
        """使用跳转表的真实索引和非表内测试值，验证目标直径、S0/S1、动作和等待出手。"""
        m=OriginalGameWindows()
        owner=m.manager+0x1000
        m.write(owner,m.manager)
        m.write(m.manager+0x670,m.stop+0x100)
        # 19 中 24 等级为零，按个人施法继续。
        m.cpu.mem_write(m.stop+0x100,bytes.fromhex('31c0c20400'))
        m.cpu.mem_write(0x562570,bytes.fromhex('c20800'))
        calls=[]

        def column(cpu,address,size,user):
            """取该次原调用选择的静态列，验证修正来源是施法者。"""
            sp=cpu.reg_read(UC_X86_REG_ESP)
            col=m.read(sp+4)
            self.assertEqual(m.read(sp+8),owner)
            calls.append(col)
            cpu.reg_write(UC_X86_REG_EAX,[745,317][col])

        m.cpu.hook_add(UC_HOOK_CODE,column,begin=0x562570,end=0x562570)
        ids=[m.read(0xfe8650+4*i) for i in range(20)]
        self.assertEqual(ids,[7,20,21,19,22,81,35,99,101,28,51,52,53,55,64,23,45,69,47,48])
        for skill in ids[:-2]:
            calls.clear()
            for reg,value in [(UC_X86_REG_EBP,m.stack),(UC_X86_REG_ESP,m.stack-200),
                              (UC_X86_REG_ESI,owner),(UC_X86_REG_EAX,skill)]:
                m.cpu.reg_write(reg,value)
            m.cpu.emu_start(0x7670ce,0x767206,count=150)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP),0x767206)
            motion,release,radius=[m.read(m.stack-i) for i in (0x18,0x2c,0x1c)]
            if skill in [7,20,21,19,22,51,53,55,23]:
                self.assertEqual((motion,release,radius,calls),(2,317,372,[1,0]))
            elif skill in [81,101]:
                self.assertEqual((motion,release,radius,calls),(2,0xffffffff,0xffffffff,[]))
            elif skill in [35,45,52]:
                self.assertEqual((motion,release,radius,calls),(2 if skill==52 else 3,317,0xffffffff,[1]))
            else:
                self.assertEqual((motion,release,radius,calls),(1 if skill==69 else 2,745,0xffffffff,[0]))

    def test_hp_twice(self):
        """同一生命消耗分别进入 7675B7、7776B2 的场景分支，在原浮点截断值两侧验证成功和失败。"""
        m=OriginalGameWindows()
        owner=m.manager+0x1000
        m.write(owner,m.manager)
        m.write(m.manager+0x240,m.stop+0x40)
        m.cpu.mem_write(m.stop+0x40,bytes.fromhex('8b4104c3'))
        m.write(0x108bdd8,m.manager+0x2000)
        m.cpu.mem_write(0x402180,bytes.fromhex('8b01c3'))
        for src,scale in [(0x44ab70,1.5),(0x44abc0,0.75)]:
            m.cpu.mem_write(src, b'\xd9\x05'+struct.pack('<I',src+8)+b'\xc3')
            m.cpu.mem_write(src+8,struct.pack('<f',scale))
        for mode,cost in [(4,220),(0,110)]:
            m.write(m.manager+0x2018,mode)
            for entry,passed,failed in [(0x7675b7,0x767602,0x7676e9),(0x7776b2,0x777743,0x7776f9)]:
                for hp in (cost-1,cost,cost+1):
                    m.write(owner+4,hp)
                    for reg,value in [(UC_X86_REG_EBP,m.stack),(UC_X86_REG_ESP,m.stack-200),
                                      (UC_X86_REG_ESI,owner),(UC_X86_REG_EAX,147)]:
                        m.cpu.reg_write(reg,value)
                    end=passed if hp>cost else failed
                    m.cpu.emu_start(entry,end,count=120)
                    self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP),end)

    def test_source_and_packs(self):
        """比较所需脚本哈希、重打图像及音效的原始正文，检查剩余图片是否已经由公共包提供。"""
        root=ROOT/'dnf-client'
        source=load_sources()['client']
        key=filename_key(ROOT/'raw-exe/DNF.exe')
        pvf=Archive.open(root/'Script.pvf')
        self.assertEqual(pvf.version,50325)
        self.assertEqual(hashlib.sha256(pvf.data).hexdigest(),'a3c310fac8d741d1dea7a06ef6a33c356efc51901b0a4bb40ed2c7767ec54697')
        images,scripts,sounds=dependencies(pvf)
        self.assertTrue(sounds.issuperset({'STRIKING_GET','FASTHEAL_GET','GET_02','CURE_SEND','POPAIN'}))
        original=Archive.open(source/'Script.pvf')
        for row in scripts:
            self.assertEqual(hashlib.sha256(original.read(row['path'])).hexdigest(),row['sha256'])
        for suffix in ('resources','audio'):
            data=json.loads((root/f'{GROUP}-{suffix}.json').read_bytes())
            for row in data['packages']:
                path=root/row.get('output',row.get('path'))
                self.assertEqual(hashlib.sha256(path.read_bytes()).hexdigest(),row['sha256'])
                if suffix=='resources':
                    sources={e['path'].lower():source/'ImagePacks2'/e['source'] for e in row['entries']}
                else:
                    src=source/'SoundPacks'/path.name.removeprefix(GROUP+'_')
                    sources={e.lower():src for e in row['entries']}
                with path.open('rb') as dst:
                    entries=read_index(dst,path.stat().st_size,key)
                    self.assertEqual(set(sources),{e['path'].lower() for e in entries})
                    for src in set(sources.values()):
                        with src.open('rb') as raw:
                            by_name={e['path'].lower():e for e in read_index(raw,src.stat().st_size,key)}
                            for entry in entries:
                                key_name=entry['path'].lower()
                                if sources[key_name]!=src:
                                    continue
                                old=by_name[key_name]
                                raw.seek(old['offset'])
                                dst.seek(entry['offset'])
                                self.assertEqual(dst.read(entry['bytes']),raw.read(old['bytes']),key_name)
        installed=json.loads((root/f'{GROUP}-resources.json').read_bytes())['packages']
        self.assertEqual(remaining(root,images),{e['path'].lower() for p in installed for e in p['entries']})
        for group in (*MOUNTED, GROUP):
            for pack in json.loads((root/f'{group}-resources.json').read_bytes())['packages']:
                path=root/pack['output']
                with path.open('rb') as fp:
                    images.difference_update(e['path'].lower() for e in read_index(fp,path.stat().st_size,key))
        self.assertFalse(images)


if __name__=='__main__':
    unittest.main()
