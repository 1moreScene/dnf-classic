"""只读取 Citris-60 实表，执行神的恩赐、天堂谐音和圣愈之风的原版运算片段。"""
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

from reference_game_windows_exe import ROOT, OriginalGameWindows
from mage_evidence import Archive, decode, registry
from priest_crusader_blessings import dependencies
from npk_img_probe import filename_key, read_index
from version_manifest import load_sources

NAMES = {
    19: '天籁之音', 20: '守护徽章', 21: '生命源泉', 22: '圣光守护', 23: '光之复仇',
    24: '天堂谐音', 25: '灵魂牺牲', 26: '圣愈之风', 27: '圣光沁盾', 28: '圣光球',
    34: '圣骑士板甲专精', 43: '纯白之刃', 44: '强制 - 纯白之刃', 45: '荣誉祝福',
    54: '神的恩赐', 55: '快速愈合', 73: '胜利之矛', 74: '忏悔之锤', 81: '正义审判',
    84: '天启之珠', 86: '信念光环', 97: '勇气恩赐', 98: '守护恩赐',
}


def vector(text, key):
    """读取地下城首段，后置的决斗场覆盖不参与这个对照。"""
    return list(map(int, text.split('[' + key + ']', 1)[1].split('[', 1)[0].split()))


def rows(text):
    """首项为表宽，检查每个等级的数据完整性。"""
    n, *values = vector(text, 'level info')
    assert n > 0 and len(values) % n == 0
    return [values[i:i+n] for i in range(0, len(values), n)]


def execute(m, start, end):
    """执行至本次验证所需的原调用点，确保未进入意外分支。"""
    m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
    m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x200)
    m.cpu.emu_start(start, end, count=1000)
    assert m.cpu.reg_read(UC_X86_REG_EIP) == end


class Crusader(unittest.TestCase):
    """原有 Rust 动作回放另行执行，以下只断言本地来源和 x86 指令。"""

    @classmethod
    def setUpClass(cls):
        """同一职业清单按实际编号解析，不能按路径猜测所属技能。"""
        cls.a = Archive.open(ROOT / 'dnf-client/Script.pvf')
        cls.skills = {e['id']: decode(cls.a.read(e['path']))[1]
                      for e in registry(cls.a, 'skill/priestskill.lst') if e['id'] in NAMES}

    def test_sources(self):
        """核对原名、武器类型修正与必要图层，绝不把施放用的手持十字架贴图当装备门槛。"""
        names = dict(s.split('>', 1) for s in
                     (ROOT / 'dnf-client/Strings/skill.txt').read_bytes().decode('gbk').splitlines() if '>' in s)
        self.assertEqual(set(NAMES), set(self.skills))
        for key, text in self.skills.items():
            self.assertEqual(names[re.search(r'\[name\]\s+<12::([^>]+)>', text)[1]], NAMES[key])
            effect = re.findall(r'\[weapon effect type\]\s+`([^\x60]+)`', text)
            self.assertEqual(effect, ['[magical]'] if key in (43, 73) else [], key)
        paths = dependencies(self.a)
        self.assertTrue(any(p.endswith('sacrificeofsoulparticle.ptl') for p in paths))
        for path in paths:
            self.assertTrue(self.a.read(path), path)

    def test_soul_audio(self):
        """核实死亡回调传给 +118 的原标签，禁止用文件名相近的其他声音代替缺失映射。"""
        m = OriginalGameWindows()
        self.assertEqual(bytes(m.cpu.mem_read(0x7603B9, 1)), b'\x68')
        tag = bytes(m.cpu.mem_read(m.read(0x7603BA), 16)).decode("utf-16-le").encode("ascii").split(b'\0', 1)[0]
        self.assertEqual(tag, b'PR_SACR')
        client = load_sources()['client']
        for root in [client, ROOT / 'dnf-client']:
            xml = (root / 'audio.xml').read_bytes().upper()
            self.assertNotIn(b'ID="' + tag + b'"', xml)
        mapping = (client / 'audio.xml').read_bytes().upper()
        self.assertIn(rb'ID="SACRIFICE_BEGIN" FILE="SOUNDS\EFFECT\MAGIC\SACRI.WAV"', mapping)
        sounds = json.loads((ROOT / 'dnf-client/crusader-blessings-audio.json').read_bytes())
        self.assertEqual(sounds['missing_roots'], [tag.decode('ascii')])

    def test_media(self):
        """按清单抽查本线每一份原始脚本和重打的 IMG、WAV 正文，不能遗漏或多带原包的其他资源。"""
        client = load_sources()['client']
        original = Archive.open(client / 'Script.pvf')
        output = ROOT / 'dnf-client'
        key = filename_key(ROOT / 'raw-exe/DNF.exe')

        def entries(path, digest):
            """先核对整包 SHA-256，再按目录逐个比较正文。"""
            self.assertEqual(hashlib.sha256(path.read_bytes()).hexdigest(), digest, path)
            with path.open('rb') as source:
                result = {}
                for row in read_index(source, path.stat().st_size, key):
                    source.seek(row['offset'])
                    name = row['path'].replace(chr(92), '/').lower()
                    result[name] = hashlib.sha256(source.read(row['bytes'])).digest()
                return result

        for name in ['crusader-blessings', 'priest-protection', 'crusader-attacks', 'priest_awakening']:
            resources = json.loads((output / (name+'-resources.json')).read_bytes())
            sounds = json.loads((output / (name+'-audio.json')).read_bytes())
            for script in resources['scripts']:
                path = script['path']
                self.assertEqual(original.read(path), self.a.read(path), path)
            self.assertEqual(sounds.get('missing_roots', []), ['PR_SACR'] if name == 'crusader-blessings' else [])
            for pack in resources['packages'] + sounds['packages']:
                if 'source' in pack:
                    src = client / pack['source']
                    dst = output / pack['output']
                    names = {e['path'].lower() for e in pack['entries']}
                else:
                    dst = output / pack['path']
                    src = client / 'SoundPacks' / dst.name.removeprefix(name+'_')
                    names = set(pack['entries'])
                data = entries(src, pack['source_sha256'])
                self.assertEqual(entries(dst, pack['sha256']), {n: data[n] for n in names}, dst)

    def test_resistance(self):
        """75E652 经 75E72C 实际执行。原表中的 15 落到第 17 项，不能误作定身。"""
        m = OriginalGameWindows()
        amount, count, *ids = vector(self.skills[54], 'static data')
        self.assertEqual(count, len(ids))
        self.assertGreater(amount, 0)
        for index in ids:
            m.cpu.reg_write(UC_X86_REG_EAX, index)
            m.cpu.reg_write(UC_X86_REG_ESI, 17)
            execute(m, 0x75e652, 0x75e6ad)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_ESI), {15: 17, 16: 15}.get(index, index))

    def test_resistance_consumer(self):
        """5ACBDB 的第 17 项与 4BD22B 的首个抗性倍率使用同一地址，按整数加法后作为单精度读取。"""
        m = OriginalGameWindows()
        amount = vector(self.skills[54], 'static data')[0]
        self.assertEqual(m.call(0x523c10, m.manager, 15), 14)
        self.assertEqual(m.call(0x523c10, m.manager, 16), 15)
        m.cpu.reg_write(UC_X86_REG_ECX, m.manager)
        m.cpu.reg_write(UC_X86_REG_EAX, 17)
        execute(m, 0x5acbdb, 0x5acbe2)
        destination = m.cpu.reg_read(UC_X86_REG_EDI)
        m.cpu.reg_write(UC_X86_REG_EDI, m.manager)
        m.cpu.reg_write(UC_X86_REG_ESI, 0)
        execute(m, 0x4bd22b, 0x4bd232)
        self.assertEqual(m.cpu.reg_read(UC_X86_REG_ECX), destination)
        one = struct.unpack('<I', struct.pack('<f', 1.))[0]
        m.cpu.reg_write(UC_X86_REG_EDI, one)
        m.cpu.reg_write(UC_X86_REG_EBX, amount)
        execute(m, 0x5acc0a, 0x5acc0c)
        self.assertEqual(m.cpu.reg_read(UC_X86_REG_EDI), one + amount)

    def test_melody_current_values(self):
        """执行 D34AFC 的启动和解除回调，替换控制权、属性存储、重算和请求边界。"""
        m = OriginalGameWindows()
        cpu = m.cpu
        effect, actor, table = m.manager, m.manager + 0x200, m.manager + 0x400
        m.write(effect, 0xd34afc, actor)
        m.write(actor, table)
        m.write(0x108d90c, 1)
        m.write(0x108d904, 0x3f000000)
        cpu.mem_write(0x438b60, bytes.fromhex('d901c3'))
        cpu.mem_write(0x4a8e70, bytes.fromhex('8b4104c3'))
        for offset, field in [(0x240, 8), (0x244, 12), (0x41c, 16), (0x420, 20)]:
            stub = m.stop + offset
            m.write(table + offset, stub)
            cpu.mem_write(stub, bytes([0x8b, 0x41, field, 0xc3]))
        events = []

        def record(uc, address, size, context):
            """重算返回新上限，记录真实回调发给 +40C 和 +414 的完整参数。"""
            slot = address - m.stop
            self.assertEqual(uc.reg_read(UC_X86_REG_ECX), actor)
            args = uc.reg_read(UC_X86_REG_ESP) + 4
            if slot == 0x36c:
                self.assertEqual(m.read(args), 2)
                m.write(actor + 12, new[0])
                m.write(actor + 20, new[1])
            elif slot != 0x118:
                events.append((slot, m.read(args), m.read(args + 4)))
                if slot == 0x40c:
                    self.assertEqual(m.read(args + 8), 0)

        for slot, count in [(0x36c, 1), (0x40c, 3), (0x414, 2), (0x118, 4)]:
            stub = m.stop + slot
            m.write(table + slot, stub)
            cpu.mem_write(stub, bytes([0xc2, 4 * count, 0]))
            cpu.hook_add(UC_HOOK_CODE, record, begin=stub, end=stub)

        def storage(uc, address, size, context):
            """跳过解除时临时清空、还原附加字段的存储操作，保留前后两段浮点计算。"""
            uc.reg_write(UC_X86_REG_EIP, 0x5df927 if address == 0x5df8a8 else 0x5df9ae)

        for at in (0x5df8a8, 0x5df934):
            cpu.hook_add(UC_HOOK_CODE, storage, begin=at, end=at)
        for slot, old, new, current, expected in [
                (0x1c, (100, 80), (151, 127), (100, 80), (151, 127)),
                (0x1c, (100, 80), (151, 127), (50, 40), (76, 64)),
                (0x20, (151, 127), (100, 80), (150, 42), (99, 26)),
                (0x20, (500, 300), (100, 80), (1, 0), (1, 0))]:
            for controlled in [0, 1]:
                events.clear()
                m.write(actor + 4, controlled, current[0], old[0], current[1], old[1])
                m.call(m.read(0xd34afc + slot), effect, 0)
                self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), m.stop)
                self.assertEqual(events, [(0x40c, expected[0], 1), (0x414, expected[1], 1)]
                                 if controlled else [])

    def test_party_harmony(self):
        """替换 SKL 查询，仅执行 24 对 19 的三次整数百分比运算。"""
        m = OriginalGameWindows()
        m.cpu.mem_write(0x562690, b'\xc2\x20\x00')
        selected = []

        def column(cpu, address, size, context):
            """保留调用点参数，按列返回本次等级的原值。"""
            index = m.read(cpu.reg_read(UC_X86_REG_ESP) + 4)
            selected.append(index)
            cpu.reg_write(UC_X86_REG_EAX, row[index])

        m.cpu.hook_add(UC_HOOK_CODE, column, begin=0x562690, end=0x562690)
        for row in rows(self.skills[24]):
            for melody in rows(self.skills[19])[::5]:
                selected.clear()
                for k, v in enumerate(melody):
                    m.write(m.stack - 16 - 4*k, v)
                execute(m, 0x75bfeb, 0x75c07f)
                self.assertEqual(selected, [0, 1, 2])
                result = [m.read(m.stack - 16 - 4*k) for k in range(3)]
                self.assertEqual(result, [v*r//100 for v, r in zip(melody, row)])

    def test_wind(self):
        """7606BA 完整执行两次 4E1900，防止将分次截断变为一次。"""
        m = OriginalGameWindows()
        a, vt = m.manager, m.manager + 0x1000
        m.write(a, vt)
        m.write(vt+0x368, m.stop+0x100)
        m.cpu.mem_write(m.stop+0x100, b'\x8b\xc1\xc2\x04\x00')
        factor = vector(self.skills[26], 'static data')[4]
        m.cpu.mem_write(0x562570, b'\xb8'+struct.pack('<i', factor)+b'\xc2\x08\x00')
        for index, getter in enumerate([0x4f3110, 0x4f3180]):
            m.cpu.mem_write(getter, b'\xa1'+struct.pack('<I', a+4+index*4)+b'\xc3')
        for vitality, spirit in [(0, 0), (173, 229), (250, 501)]:
            m.write(a+4, vitality, spirit)
            for skill in rows(self.skills[26]):
                value = skill[3]
                m.cpu.reg_write(UC_X86_REG_EAX, value)
                m.cpu.reg_write(UC_X86_REG_EBX, 0)
                m.cpu.reg_write(UC_X86_REG_ESI, a)
                m.cpu.reg_write(UC_X86_REG_EDI, vt)
                execute(m, 0x7606ba, 0x76070d)
                hp, mp = [struct.unpack('<f', struct.pack('<f', 1+stat/(2*factor)))[0] for stat in [vitality, spirit]]
                self.assertEqual(m.read(m.stack+12), int(int(value*hp)+value*mp-value))


if __name__ == '__main__':
    unittest.main()
