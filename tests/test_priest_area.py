"""隔离执行圣职者 64 和 99 的原出手指令，独立核对本机增量包。"""
import hashlib
import json
import os
import re
import struct
import subprocess
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
    UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP,
)
from reference_game_windows_exe import OriginalGameWindows, ROOT
from reference_npk import filename_key, read_index
from mage_evidence import Archive, decode, registry
from priest_area_resources import GROUP, collect, load_sources


class PriestArea(unittest.TestCase):
    """使用固定版本原档。只替换外部数据取得和虚方法调用边界。"""

    def test_payload(self):
        """保留原版类别、列下标、定点参数、x87 运算及 WORD 和 DWORD 写入器。"""
        m = OriginalGameWindows()
        actor, vt, skill, data = [m.manager + n*0x1000 for n in range(4)]
        m.write(actor, vt)
        m.write(vt + 0x1dc, m.stop + 0x100)
        m.write(0xfc5cac, 128, data, 0)
        calls = []
        columns = []
        for addr, n in [(m.stop + 0x100,4),(0x4d9b00,16),(0x562690,32)]:
            m.cpu.mem_write(addr,b'\xc2'+struct.pack('<H',n))

        def query(cpu, addr, size, user):
            """+1DC 返回当前类别，4D9B00 和 562690 的读取值由测试指定。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            column = m.read(sp+4)
            if addr == m.stop + 0x100:
                self.assertEqual(cpu.reg_read(UC_X86_REG_ECX), actor)
                cpu.reg_write(UC_X86_REG_EAX,column)
                return
            self.assertEqual(cpu.reg_read(UC_X86_REG_ECX), skill)
            self.assertEqual(m.read(sp+8),cpu.reg_read(UC_X86_REG_EDI))
            self.assertEqual(m.read(sp+12),actor)
            calls.append((column,m.read(sp+16) if addr == 0x4d9b00 else None))
            cpu.reg_write(UC_X86_REG_EAX,columns[column])

        for addr in [m.stop + 0x100,0x4d9b00,0x562690]:
            m.cpu.hook_add(UC_HOOK_CODE,query,begin=addr,end=addr)
        archive = Archive.open(load_sources()['client'] / 'Script.pvf')
        by_id = {r['id']:r['path'] for r in registry(archive,'skill/priestskill.lst')}
        for key,entry,end in [(64,0x777caa,0x777da4),(99,0x778633,0x778725)]:
            text = ' '.join(decode(archive.read(by_id[key]))[1].split())
            samples = []
            for block in re.findall(r'\[level info\] (.*?) \[/level info\]',text):
                width,*ns = map(int,block.split())
                self.assertEqual(len(ns)%width,0)
                samples.extend(ns[i:i+width] for i in range(0,len(ns),width))
            self.assertGreaterEqual(len(samples),20)
            samples.append([0x10023,12345,311,71,4651] if key==64 else [97,517,239,285])
            for level,values in enumerate(samples,1):
                calls.clear()
                columns[:]=values
                for reg,value in [(UC_X86_REG_ESI,actor),(UC_X86_REG_EBX,skill),
                                  (UC_X86_REG_EDI,level),(UC_X86_REG_EBP,m.stack),
                                  (UC_X86_REG_ESP,m.stack-128)]:
                    m.cpu.reg_write(reg,value)
                m.cpu.emu_start(entry,end,count=1000)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP),end)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_ECX),actor)
                sp=m.cpu.reg_read(UC_X86_REG_ESP)
                args=[m.read(sp+i*4) for i in range(13)]
                if key == 64:
                    self.assertEqual(calls,[(0,0),(1,0),(2,None),(3,None),(4,None)])
                    tenth = struct.unpack('<f',struct.pack('<f',0.1))[0]
                    payload = struct.pack('<iffi',values[1],values[2]*tenth,values[3],values[4])
                    header = [24003,values[0],0,0,60,0,60]
                else:
                    self.assertEqual(calls,[(0,13),(1,0),(2,None),(3,None),(3,None)])
                    payload = struct.pack('<hiHH',values[0]-100,values[1]*100//values[0],values[2],values[3])
                    header = [24032,0,0,0,values[3]//2+20,0,0]
                self.assertEqual(args,header+[4,0,len(payload),data,0,0])
                self.assertEqual(bytes(m.cpu.mem_read(data,len(payload))),payload)

    def test_rising_layers(self):
        """执行 6AE570 与 4BA080，直接读取每帧及当前缓存，另核对 ADDAC0 的四次实参。"""
        m = OriginalGameWindows()
        obj, vt, array, body = [m.manager + i*0x1000 for i in range(4)]
        layers = [body + 0x1000*i for i in range(1,4)]
        add = m.stop + 0x100
        m.write(obj,vt)
        m.write(obj+0xec,body)
        m.write(obj+0xf4,array,array+12)
        m.write(array,*layers)
        m.write(vt+0x104,add)
        for item in [body,*layers]:
            frames = item+0x400
            m.write(item+0x60,frames,frames+2*0x8c)
            m.write(item+0xf8,1)
        seen = []

        def attach(cpu, addr, size, data):
            """仅替换公共挂接和缩放方法，记录原代码传入的实例和全部参数。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            n = 10 if addr == add else 1
            seen.append((cpu.reg_read(UC_X86_REG_ECX),[m.read(sp+4*i) for i in range(1,n+1)]))

        for addr, width in [(add,40),(0xaddac0,4)]:
            m.cpu.mem_write(addr,b'\xc2'+struct.pack('<H',width))
            m.cpu.hook_add(UC_HOOK_CODE,attach,begin=addr,end=addr)
        m.call(0x6ae570,obj,0)
        self.assertEqual(seen,[(obj,[i,p,0,0,0,0,1,0,0,1]) for i,p in enumerate(layers,1)])
        for item, flip in zip([body,*layers],[0,0,3,3]):
            self.assertEqual(m.read(item+0xc0),flip)
            self.assertEqual([m.read(item+0x454+i*0x8c) for i in range(2)],[flip]*2)
        for diameter in (149,200,285):
            seen.clear()
            m.write(m.stack+12,diameter)
            m.cpu.reg_write(UC_X86_REG_EBP,m.stack)
            m.cpu.reg_write(UC_X86_REG_ESP,m.stack-0x80)
            m.cpu.reg_write(UC_X86_REG_ESI,obj)
            m.cpu.emu_start(0x6ae778,0x6ae7bf,count=200)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP),0x6ae7bf)
            rate = struct.unpack('<f',struct.pack('<f',0.005))[0]
            bits = struct.unpack('<I',struct.pack('<f',rate*diameter))[0]
            self.assertEqual(seen,[(p,[bits]) for p in [body,*layers]])

    def test_hand_frames(self):
        """5F8910 按真实帧门和锁存位只重置一次命中，三处异常槽只取首个空槽。"""
        m = OriginalGameWindows()
        obj, vt, clip, fields = [m.manager+i*0x1000 for i in range(4)]
        reset = m.stop+0x100
        m.write(obj,vt)
        m.write(vt+0x1ac,reset)
        m.write(obj+0xd8,clip)
        m.write(0x1298bc8,fields)
        m.write(fields+0x44,fields+0x100,fields+0x200)
        calls = []

        def observe(cpu, addr, size, data):
            """帧推进、属性访问和声音赋值保留调用记录，测试不进入外部子系统。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            calls.append((addr,cpu.reg_read(UC_X86_REG_ECX),m.read(sp+4)))
            if addr==0x402180:
                cpu.reg_write(UC_X86_REG_EAX,123)

        for addr, width in [(0x4a8980,0),(reset,0),(0x402180,0),(0x404540,4),(0x404590,4),
                            (0x438b60,0),(0xc5c294,0),(0xc5abcd,0),(0x403410,8)]:
            m.cpu.mem_write(addr,b'\xc2'+struct.pack('<H',width))
            m.cpu.hook_add(UC_HOOK_CODE,observe,begin=addr,end=addr)
        for slots,chosen in [([18,18,18],0),([2,18,18],1),([2,4,18],2),([2,4,6],None)]:
            m.write(obj+0x87c,0)
            m.write(obj+0x27c,*slots)
            calls.clear()
            for frame in (0,4,5,5,7):
                m.write(clip+0xf8,frame)
                m.call(0x5f8910,obj)
                self.assertEqual(m.read(obj+0x87c),int(frame>=5))
                self.assertEqual(sum(a==reset for a,_,_ in calls),int(frame>=5))
            self.assertEqual(sum(a==0x4a8980 for a,_,_ in calls),5)
            self.assertEqual(sum(a==0x404540 for a,_,_ in calls),1)
            self.assertEqual([(p,k) for a,p,k in calls if a==0x403410],[(obj+0x38c,0xd6b8b4)])
            expected = []
            if chosen is not None:
                slots[chosen] = 16
                expected = [(obj+base+chosen*8,obj+src) for base,src in [(0x288,0x888),(0x2d0,0x898)]]
            self.assertEqual([(p,k) for a,p,k in calls if a==0x404590],expected)
            self.assertEqual([m.read(obj+0x27c+4*i) for i in range(3)],slots)

    def test_shared_images(self):
        """逐图检查圣职者新增的八组包，同一 IMG 只有一个归属，去重后仍能读完 ANI 的图像表。"""
        from reference_ani import parse
        root = ROOT / 'dnf-client'
        pvf = Archive.open(root / 'Script.pvf')
        groups = (GROUP, 'priest_common', 'priest_awakening', 'priest_monk', 'crusader-blessings',
                  'crusader-attacks', 'priest-protection', 'exorcist')
        # 实际挂载的先行组。先行组彼此可能包含历史重复，不能据此删改历史文件。
        providers = ('job', 'initial-skill', 'common-skill', 'throw', 'equipment-apc',
                     'dungeon-monster-objects', 'dungeon-vehicle', 'at_ranger', 'witch', 'career', 'fighter-skill',
                     'dungeon-noirpera-apc', 'bloodcolumn', 'passive-special', 'elementalist',
                     'gunner-skill', 'gunner-launcher', 'at_spitfire', 'at_mechanic',
                     'nen-skill', 'striker-skill', 'grappler', 'grappler-storm')
        available, required = {}, {}
        for group in (*providers, *groups):
            data = json.loads((root / f'{group}-resources.json').read_bytes())
            for row in data['packages']:
                self.assertTrue((root / row['output']).is_file(), row['output'])
                for entry in row['entries']:
                    name = entry['path'].lower()
                    if group in groups:
                        self.assertNotIn(name, available, (name, group, available.get(name)))
                    available[name] = group
            if group not in groups:
                continue
            for script in data['scripts']:
                path = script['path']
                if not path.endswith('.ani'):
                    continue
                raw = pvf.read(path)
                self.assertEqual(hashlib.sha256(raw).hexdigest(), script['sha256'], path)
                for item in parse(raw, image_table_only=True)['image_paths']:
                    name = item['text'].lower().replace(chr(92), '/')
                    if name and '%' not in name:
                        required[name if name.startswith('sprite/') else 'sprite/' + name] = path
        self.assertFalse({k: v for k, v in required.items() if k not in available})
        self.assertEqual([g for p, g in available.items() if p.endswith('/priest_mahoujin.img')],
                         [GROUP])

    def test_local_packs(self):
        """重读原 NPK 与输出包，比较每条正文及目录，再经项目 Rust 只读工具核对条目。"""
        root=ROOT/'dnf-client'
        source=load_sources()['client']
        key=filename_key(ROOT/'raw-exe/DNF.exe')
        sound={p.name.lower():p for p in (source/'SoundPacks').iterdir()}
        binary=ROOT/'target/debug'/('npk-tool.exe' if os.name=='nt' else 'npk-tool')

        def contents(path):
            """独立定位变长目录中实际正文范围，保留全部字节。"""
            with path.open('rb') as fp:
                entries=read_index(fp,path.stat().st_size,key)
                result={}
                for e in entries:
                    fp.seek(e['offset'])
                    result[e['path'].lower()]=fp.read(e['bytes'])
            return result

        images,scripts,sounds=collect(source,root)
        self.assertEqual(len(scripts),17)
        self.assertEqual(len(images),8)
        for suffix in ['resources','audio']:
            manifest=json.loads((root/f'{GROUP}-{suffix}.json').read_bytes())
            if suffix=='resources':
                self.assertEqual(manifest['scripts'],scripts)
                self.assertEqual(set(manifest['image_candidates']),images)
            else:
                self.assertEqual(set(manifest['roots']),sounds)
                self.assertFalse(manifest.get('missing_roots'))
                self.assertFalse(manifest.get('missing_children'))
            for row in manifest['packages']:
                out=root/row.get('output',row.get('path'))
                original=source/row['source'] if 'source' in row else sound[out.name.removeprefix(GROUP+'_').lower()]
                self.assertEqual(hashlib.sha256(out.read_bytes()).hexdigest(),row['sha256'])
                self.assertEqual(hashlib.sha256(original.read_bytes()).hexdigest(),row['source_sha256'])
                actual=contents(out)
                expected=contents(original)
                for name,body in actual.items():
                    self.assertEqual(body,expected[name],name)
                index=subprocess.check_output([binary,'list',out])
                self.assertEqual(list(actual),[entry['path'].lower() for entry in json.loads(index)])


if __name__=='__main__':
    unittest.main()
