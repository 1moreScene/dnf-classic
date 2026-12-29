"""本机同版原表、610710 工厂、重打资源及女漫游真实战斗测试入口。"""
import json
import os
from pathlib import Path
import subprocess
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT/'tools'))
from at_ranger_resources import (Archive, EVIDENCE, audit, collect, filename_key,
                                 load_sources, original_pvf, read_index, sha)


class AtRanger(unittest.TestCase):
    """同时检查原客户端证据和项目中的运行文件。"""

    @classmethod
    def setUpClass(cls):
        """两个归档各自打开，避免误将项目的宽屏版当作原包。"""
        cls.output = ROOT / 'dnf-client'
        cls.local = Archive.open(cls.output / 'Script.pvf')
        cls.source = original_pvf()

    def test_tables(self):
        """执行原物件工厂并核对原表、觉醒列、适用职业、技能名与地址散列。"""
        result = audit(self.source, self.local)
        self.assertEqual(result, json.loads(EVIDENCE.read_bytes()))
        skills = {row['id']:row for row in result['skills']}
        self.assertTrue({5,9,10,11,15,20,22,23,24,26,32,35,51,55,60,72} <= skills.keys())
        self.assertEqual({i for i,row in skills.items() if not row['grow'][1]}, {94,100})
        for i,limit in [(94,10),(100,20)]:
            self.assertEqual(skills[i]['grow'], [0]*5)
            self.assertEqual(skills[i]['second'][2], limit)
            self.assertEqual(skills[i]['awakening'], [1])
        self.assertEqual(result['factory'], {'0x602af0':[22273], '0x602bd0':[22274],
                                             '0x602a80':[22275,22276,22277]})

    def test_objects(self):
        """保留原工厂的分支和栈写入，同时验证实际三级入参和刀刃绘制分派。"""
        from reference_passive_action import PassiveActionMachine
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EIP, UC_X86_REG_ESP
        m = PassiveActionMachine()
        self.assertEqual(m.read(0xd83114 + 0x14), 0x684d60)
        self.assertEqual(m.read(0xd834ac + 0x18c), 0x684f10)
        self.assertEqual(m.read(0xd22d94 + 0x2c), 0x4a23d0)
        results = []

        def dispatch(cpu, pc, size, data):
            """隔离资源检查和内存申请，在 602A80 的实际入口保留三项参数。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            if pc in (0x439ea0, 0x401e80):
                cpu.reg_write(UC_X86_REG_EAX, 1 if pc == 0x439ea0 else m.obj + 0x15000)
                if pc == 0x439ea0:
                    cpu.reg_write(UC_X86_REG_ESP, sp + 8)
                cpu.reg_write(UC_X86_REG_EIP, m.read(sp))
            elif not 0x610710 <= pc < 0x61a050:
                results.append((pc, m.read(sp + 4), m.read(sp + 8), m.read(sp + 12)))
                cpu.emu_stop()

        m.cpu.hook_add(UC_HOOK_CODE, dispatch)
        for index in range(22275, 22278):
            m.write(m.stack, m.stop, index, 3142)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
            m.cpu.emu_start(0x610710, m.stop, count=200)
        self.assertEqual(results, [(0x602a80, 22275 + i, 3142, i) for i in range(3)])

    def test_effect_rotation(self):
        """执行 D248F4 的两个虚函数及绘制入口，检查正负角、附层和重复绘制。"""
        import struct
        from reference_passive_action import PassiveActionMachine
        m = PassiveActionMachine()
        set_angle = m.read(0xd248f4 + 0x14c)
        enabled = m.read(0xd248f4 + 0x150)
        self.assertEqual((set_angle, enabled), (0x4a5ec0, 0x408850))
        graph, body, child = [m.obj + i for i in (0x6000, 0x6800, 0x7000)]
        sentinel, node = m.obj + 0x7800, m.obj + 0x7900
        m.write(graph, 0xd248f4)
        m.write(body + 0x134, sentinel, 1)
        m.write(sentinel, node)
        m.write(node, sentinel)
        m.write(node + 0x10, child)
        for v in (0.0, -0.8, 0.8, -0.31):
            bits = struct.unpack('<I',struct.pack('<f',v))[0]
            m.call(set_angle,graph,1,bits)
            self.assertEqual(m.read(graph + 0x1a8),bits)
            self.assertEqual(m.call(enabled,graph) & 255, int(v != 0.))
            for _ in range(2):
                m.call(0xad7aa0,body,m.read(graph + 0x1a8))
                for animation in (body,child):
                    self.assertEqual(m.read(animation + 0x108),bits)
                    self.assertAlmostEqual(struct.unpack('<f',m.cpu.mem_read(animation + 0x84,4))[0],v,places=6)

    def test_motion_protection(self):
        """女枪觉醒的保护来自真实 ANI 的每一帧，起手和跑步没有额外保护标签。"""
        from gunner_skill_resources import parse
        root = 'character/gunner/atanimation/'
        names = sorted(name for name in self.source.by_path if name.startswith(root)
                       and 'twingun' in name and name.endswith('.ani'))
        self.assertEqual(len(names), 28)
        unprotected = set()
        for path in names:
            self.assertEqual(self.source.read(path), self.local.read(path))
            frames = parse(self.source.read(path))['frames']
            protection = [[p['value']['value'] for p in frame['parameters']
                           if 'DAMAGE TYPE' in p['tag']] for frame in frames]
            if not any(protection):
                unprotected.add(path.split('/')[-1].replace('twingunblade', ''))
            else:
                self.assertEqual(protection, [[1]] * len(frames), path)
        self.assertEqual(unprotected, {'start.ani', 'dash.ani'})

    def test_resources(self):
        """逐项核对原图字节、脚本及声音登记，已由别包提供的 IMG 不能重复。"""
        images,scripts,tags = collect(self.source,self.local,self.output)
        sheet = json.loads((self.output/'at_ranger-resources.json').read_bytes())
        self.assertEqual(sheet['scripts'], scripts)
        key = filename_key(ROOT/'raw-exe/DNF.exe')
        seen = set()
        for pack in sheet['packages']:
            out,src = self.output/pack['output'],load_sources()['client']/pack['source']
            self.assertEqual(sha(out.read_bytes()),pack['sha256'])
            self.assertEqual(sha(src.read_bytes()),pack['source_sha256'])
            with out.open('rb') as f,src.open('rb') as g:
                orig={r['path'].lower():r for r in read_index(g,src.stat().st_size,key)}
                for entry in read_index(f,out.stat().st_size,key):
                    name = entry['path'].lower()
                    self.assertNotIn(name,seen)
                    seen.add(name)
                    old=orig[name]
                    f.seek(entry['offset'])
                    g.seek(old['offset'])
                    self.assertEqual(sha(f.read(entry['bytes'])),sha(g.read(old['bytes'])),name)
        self.assertEqual(images,seen)
        audio=json.loads((self.output/'at_ranger-audio.json').read_bytes())
        self.assertEqual(tags,set(audio['roots']))
        for entry in audio['packages']:
            self.assertEqual(sha((self.output/entry['path']).read_bytes()),entry['sha256'])

    def test_runtime(self):
        """控制席和接收席均由角色本体运行。测试过滤器空匹配不计作通过。"""
        env=dict(os.environ,RUST_MIN_STACK='16777216')
        binary=env.get('DNF_AT_RANGER_GAME_TEST_BIN')
        cmd=[binary, 'at_ranger_twin', '--test-threads=1'] if binary else ['cargo','test','--locked','--offline','-p','dnf-game','--lib','at_ranger_twin','--','--test-threads=1']
        result=subprocess.run(cmd,cwd=ROOT,check=True,text=True,stdout=subprocess.PIPE,env=env)
        print(result.stdout)
        self.assertGreaterEqual(sum(row.endswith(' ... ok') for row in result.stdout.splitlines()),12)


if __name__=='__main__':
    unittest.main()
