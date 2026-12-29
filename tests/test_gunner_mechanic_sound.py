"""复查原房间同模板查询、枪手 SD 和原有音效的增量包。"""
import json
from pathlib import Path
import struct
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'tools'))
from gunner_mechanic_resources import CLIENT, ROOT, OUTPUT, Archive, filename_key, read_index, sha
from gunner_mechanic_awakening import OriginalGameWindows


class MechanicSound(unittest.TestCase):
    """原客户端注册判定与当前游戏音效资源对应检查。"""

    def test_siblings(self):
        """只替换 +2C 的类型查询，执行 7CC8E0 的对象表、身份和模板比较。"""
        m = OriginalGameWindows()
        table, a, b, room, items = [m.manager + i * 4096 for i in range(5)]
        m.write(a, table)
        m.write(b, table)
        m.write(a + 0xD4, room)
        m.write(a + 0x1D8, 60019)
        m.write(items, a, b)
        for count, match_type, model, expected in (
                (0, True, 60019, False), (1, True, 60019, False),
                (2, False, 60019, False), (2, True, 60018, False),
                (2, True, 60019, True)):
            m.write(room + 0x90, items, items + 4*count)
            m.write(b + 0x1D8, model)
            stub = m.stop + (0x100 if match_type else 0x200)
            m.write(table + 0x2C, stub)
            m.cpu.mem_write(stub, b'\xb8'+struct.pack('<I', match_type)+b'\xc2\x04\x00')
            self.assertEqual(bool(m.call(0x7CC8E0, a) & 255), expected, (count, match_type, model))

    def test_effect_lookup(self):
        """执行 XML 属性解析及真实的声音登记、查找，保留原 KEY 尾空格。"""
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EIP, UC_X86_REG_ESP

        xml = (CLIENT / 'audio.xml').read_bytes().splitlines()
        for label, query, found in [(b'POWER_UP ', 0xD45AF8, False), (b'FINALSPIRIT', 0xE62B68, True)]:
            m = OriginalGameWindows()
            doc, text, wide, table, tag = [m.manager + i * 4096 for i in range(5)]

            def system_call(address, function):
                """替代依赖 Windows TLS 的 CRT 和初始化时的大块内存分配。"""
                def invoke(cpu, entry, size, data):
                    """把本样本的 ASCII 字符或字节数交给对应的系统调用。"""
                    argument = m.read(cpu.reg_read(UC_X86_REG_ESP) + 4)
                    cpu.reg_write(UC_X86_REG_EAX, int(function(argument)))
                m.cpu.mem_write(address, b'\xc3')
                m.cpu.hook_add(UC_HOOK_CODE, invoke, begin=address, end=address)

            system_call(0xC602D2, lambda c: chr(c).isspace())
            system_call(0xC5C239, lambda c: ord(chr(c).lower()))
            system_call(0xC601A6, lambda c: chr(c).isalpha())
            system_call(0xC6030C, lambda c: chr(c).isalnum())
            buffers = {0x40000: 0x2020000, 2 * (len(label) + 1): 0x2061000}
            system_call(0x401E80, buffers.__getitem__)
            row, = [line for line in xml if b'<EFFECT ID="' + label + b'"' in line]
            m.cpu.mem_write(text, row + b'\0')
            m.call(0xBEE440, doc)
            parser = m.read(m.read(doc) + 8)
            self.assertEqual(parser, 0xBF02C0)
            m.call(parser, doc, text, 0, 0)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), m.stop)
            value = m.call(0xBEDF30, m.read(doc + 0x18), 0xEF18E8)
            name = bytes(m.cpu.mem_read(value, 32)).split(b'\0')[0]
            self.assertEqual(name, label)
            # 两个 ID 都是 ASCII。BSTR 和系统代码页转换不在此次隔离执行范围内。
            m.cpu.mem_write(wide, (name.decode('ascii') + '\0').encode('utf-16le'))
            m.call(0xBEA640, table, wide, tag)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), m.stop)
            registered = m.call(0xBEA420, table, wide)
            self.assertTrue(registered)
            self.assertEqual(m.read(m.read(registered + 0x10)), tag)
            self.assertEqual(m.call(0xBEA420, table, query), registered if found else 0)

    def test_effect(self):
        """按原始 XML 键、音频包中的条目和 SD 原文验证。EFFECT 的 Ogg 仍使用音效组。"""
        doc = (CLIENT / 'audio.xml').read_bytes()
        self.assertIn(b'<EFFECT ID="FINALSPIRIT" FILE="sounds\\char\\gunner\\effect\\gn_finalspirit.ogg"', doc)
        self.assertIn(b'ID="POWER_UP "', doc)
        self.assertNotIn(b'ID="POWER_UP"', doc)
        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        report = json.loads((OUTPUT / 'gunner-mechanic-spirit-audio.json').read_text())
        self.assertEqual(report['roots'], ['FINALSPIRIT'])
        self.assertFalse(report['music'])
        record, = report['packages']
        name, = record['entries']
        packed = OUTPUT / record['path']
        original = CLIENT / 'SoundPacks/sounds_char_gunner_effect.npk'
        data = []
        for path, digest in [(packed, record['sha256']), (original, record['source_sha256'])]:
            self.assertEqual(sha(path.read_bytes()), digest)
            with path.open('rb') as fp:
                entry, = [e for e in read_index(fp, path.stat().st_size, key) if e['path'].lower()==name]
                fp.seek(entry['offset'])
                data.append(fp.read(entry['bytes']))
        self.assertEqual(*data)
        blob = data[0]
        self.assertEqual(blob[:4], b'OggS')
        self.assertEqual(struct.unpack_from('<BI', blob, blob.index(b'vorbis') + 10), (2,44100))
        self.assertEqual(struct.unpack_from('<Q', blob, blob.rindex(b'OggS') + 6)[0], 875965)
        for base in [CLIENT, OUTPUT]:
            sd = Archive.open(base / 'Script.pvf').read('data/skill/gunner.sd')
            self.assertRegex(sd, rb'(?i)`lfs volume rate`\s+0\b')


if __name__ == '__main__':
    unittest.main()
