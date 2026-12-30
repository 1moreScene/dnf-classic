"""以本地 Citris-60 原脚本、x86 数表、插值及计时指令对照蓝拳动作。"""
import json
import re
import struct
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
from gunner_common_evidence import Archive, OriginalGameWindows, decode, load_pe, registry, sha
from monk_resources import IDS, SKILLS


class Monk(unittest.TestCase):
    """只隔离原版客户端调用，所有数据来自同版 SKL、CHR 及 EXE。"""

    @classmethod
    def setUpClass(cls):
        """读取交付的 PVF 和原映像。"""
        cls.source = json.loads((ROOT / 'docs/pvf-script/evidence/monk.json').read_text())
        cls.archive = Archive.open(ROOT / 'dnf-client/Script.pvf')
        cls.scripts = {r['id']: decode(cls.archive.read(r['path']))[1]
                       for r in registry(cls.archive, 'skill/priestskill.lst') if r['id'] in SKILLS}
        cls.chr = decode(cls.archive.read('character/priest/priest.chr'))[1]

    def test_tables(self):
        """核查状态表、圣拳连击与神圣组合拳的换 ATK 帧、急速闪避的动作表。"""
        raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
        self.assertEqual(sha(raw), self.source['exe'])
        self.assertEqual(sha(self.archive.data), self.source['local'])
        for span, digest in self.source['ranges'].items():
            a, b = (offset(int(x, 16)) for x in span.split('..'))
            self.assertEqual(sha(raw[a:b]), digest, span)
        for pos, values in [(0xDE5E60, (4, 9)), (0xDE5B8C, (6, 12)),
                            (0xDE3D04, (15, 10, 17, 20, 18, 19, 21, 50, 48, 40, 39))]:
            self.assertEqual(struct.unpack_from('<' + 'I'*len(values), raw, offset(pos)), values)
        self.assertEqual({r['id'] for r in registry(self.archive, 'passiveobject/passiveobject.lst')
                          if r['id'] in IDS}, set(IDS))

    def test_packaged_effects(self):
        """逐个对照 PVF 脚本与共用 IMG 入口，验证图像和音频增量包的实际文件。"""
        client = ROOT / 'dnf-client'
        resources = json.loads((client / 'priest_monk-resources.json').read_bytes())
        audio = json.loads((client / 'priest_monk-audio.json').read_bytes())
        self.assertEqual(resources['exe_sha256'], self.source['exe'])
        for row in resources['scripts']:
            self.assertEqual(sha(self.archive.read(row['path'])), row['sha256'], row['path'])
        for pack in resources['packages'] + audio['packages']:
            path = pack.get('output') or pack['path']
            self.assertEqual(sha((client / path).read_bytes()), pack['sha256'], path)
        needed = set(self.source['images'])
        for file in client.glob('*-resources.json'):
            index = json.loads(file.read_bytes())
            if isinstance(index,dict):
                needed.difference_update(index.get('image_candidates', {}))
        self.assertFalse(needed)
        self.assertEqual(set(audio['roots']) | set(audio['missing_roots']), set(self.source['sounds']))
        self.assertEqual(audio['missing_roots'], ['BIGPUNCH3_HIT'])

    @staticmethod
    def section(text, tag):
        """截取本技能或成长分支的整数列。"""
        return list(map(int, re.search(r'\['+tag+r'\]([\d\s-]+)', text)[1].split()))

    def test_growth(self):
        """核查三项专属赠送、觉醒被动、五种武器及六个强制前置。"""
        self.assertEqual(set(self.scripts), set(SKILLS))
        grow = self.chr.split('[growtype 3]')[1].split('[growtype 4]')[0]
        row = self.section(grow, 'skill')
        self.assertEqual(dict(zip(row[::2], row[1::2])), {29:1, 13:1, 91:1, 7:1, 61:1, 11:1, 64:1})
        self.assertEqual(self.section(grow, 'awakening skill'), [87,1])
        for i, text in self.scripts.items():
            if i in (87, 90):
                self.assertEqual(self.section(text, 'skill fitness second growtype'), [1])
                self.assertGreater(self.section(text,'second growtype maximum level')[4], 0)
            else:
                self.assertEqual(self.section(text,'skill fitness growtype'), [2])
                self.assertGreater(self.section(text,'growtype maximum level')[2], 0)
        for i, target in [(32,31), (46,4), (59,2), (60,3), (79,77), (80,78)]:
            self.assertEqual(self.section(self.scripts[i],'pre required skill')[0], target)
        self.assertEqual(self.section(self.scripts[90],'pre required skill'), [33,5,75,5])
        self.assertEqual(self.section(self.scripts[37],'pre required skill'), [58,1,63,1])
        self.assertEqual(self.section(self.scripts[31],'pre required skill'), [2,1,61,5])
        self.assertEqual(self.section(self.scripts[77],'pre required skill'), [8,5])
        self.assertEqual(len(self.chr.split('[weapon skill info]')[1].split('[/')[0].split()), 6*4)

    def test_native_landing(self):
        """执行 756E50 与 77D4A0，遍历状态、反弹、阶段及动作种类，确认两条命中链可共用。"""
        m = OriginalGameWindows()
        target, vt = m.manager+0x200, m.manager+0x800
        m.write(target, vt)
        for n, offset in enumerate((0x23C, 0x538, 0x530, 0x534)):
            fn = m.stop+0x100+0x10*n
            m.write(vt+offset, fn)
            m.cpu.mem_write(fn, bytes([0x8B,0x41,4*(n+1),0xC3]))
        for state in (0,3,4,5,9):
            for bounce in (0,1):
                for phase in (0,1,2):
                    for kind in range(5):
                        m.write(target+4,state,bounce,phase,kind)
                        expected = state == 4 and bounce and not phase and kind not in (2,3)
                        self.assertEqual(m.call(0x756E50,m.manager,target)&255, int(expected))
                        self.assertEqual(m.call(0x77D4A0,m.manager,target)&255, int(expected))

    def test_native_pull_direction(self):
        """在原 5ABE00 上核对朝向、世界坐标、两轴分开取值和空中心的目标点。"""
        m = OriginalGameWindows()
        center, vt, fn = m.manager+0x200, m.manager+0x800, m.stop+0x100
        m.write(center,vt,403,238)
        m.write(vt+0x94,fn)
        m.write(vt+0xCC,fn+0x20)
        m.cpu.mem_write(fn, bytes.fromhex('8b442404 8b448104 c20400'))
        m.cpu.mem_write(fn+0x20, bytes.fromhex('8b410c c3'))
        out, offset = m.manager+0x400, m.manager+0x500
        sd = decode(self.archive.read('data/skill/priest.sd'))[1]
        center_offset = int(sd.split('`hrl attraction pos`')[1].split()[0])
        for right in (0,1):
            m.write(center+12,right)
            for front in (0,1):
                for x,y in ((95,0),(center_offset,0),(0,238)):
                    m.write(offset,x,y)
                    source = center if x else 0
                    m.call(0x5ABE00,0,out,out+4,source,front,offset)
                    self.assertEqual(m.read(out), (403 if x else 0)+(-x if front and not right else x))
                    self.assertEqual(m.read(out+4), (238 if x else 0)+y)

    def test_native_jab_timer(self):
        """执行 7614C8 用的 43F720 和 B2FA40，动态改间隔不重置计时或命中次数。"""
        m = OriginalGameWindows()
        for text in self.scripts[78].split('[pvp]'):
            f, low, high, slow, fast, rate, *_ = self.section(text,'static data')
            limit = f*1000
            for sample in (0, 1, limit//3, limit, limit+1):
                for a, b in ((low, high), (slow, fast), (100, rate)):
                    self.assertEqual(m.call(0x43F720,0,a,b,sample,limit),
                                     int(a+(b-a)*min(sample,limit)/limit))
            t = m.manager
            m.call(0xB2FA40,t,slow,low,0,0)
            m.call(0xB2FA60,t)
            for now in (0, slow-1, slow):
                m.call(0xB2FAA0,t,now)
                self.assertEqual(m.read(t+16),int(now>=slow))
            m.call(0xB2FA40,t,fast,high,0,0)
            self.assertEqual((m.read(t+12),m.read(t+16)),(slow,1))
            m.call(0xB2FAA0,t,slow+fast)
            self.assertEqual(m.read(t+16),2)


if __name__ == '__main__':
    unittest.main()
