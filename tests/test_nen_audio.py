"""独立复查原版四个声音事件、全部原包索引和当前气功师音频。仅直接运行时写报告。"""
import hashlib
import json
from pathlib import Path
import sys
import unittest
import xml.etree.ElementTree as ET

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_EDI,
    UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP,
)

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
from npk_img_probe import filename_key, read_index
from version_manifest import load_sources, sha256
from reference_game_windows_exe import OriginalGameWindows

EXE = ROOT / 'raw-exe/DNF.exe'
PACKED = ROOT / 'dnf-client'
SITES = {
    'BUFF_FASTFIST': [(0x6F7815, 0x6F781D, 0x6F7824)],
    'BUFF_SUNCURTAIN': [(0x6F753A, 0x6F7548, 0x6F754D), (0x6F95C3, 0x6F95CB, 0x6F95D2)],
    'BUFF_SPIRAL_NEN': [(0x6F7393, 0x6F7399, 0x6F879B)],
    'NEN_RIGERATK_FIN': [(0x6F60C2, 0x6F60E0, 0x6F60E5)],
}
XML_FIN = 'NEN_TIGERATK_FIN'
CONTROLS = ['FT_FAST_FIST_BUFF', 'FT_SUN_CURTAIN', 'FT_SPIRAL_NEN', 'FT_NEN_TIGER',
            'NEN_TIGERATK_01', 'NEN_TIGERATK_02']


def tiger_phases():
    """按 0 至 4 连击序号走原判断，分别与冲刺、跳攻对照到角色 +118 入参。"""
    m = OriginalGameWindows()
    m.write(m.manager, 0xDF2044)
    choices = {}
    for label, start, index in [
        *((f'combo_{i}', 0x6F60C2, i) for i in range(5)),
        ('dash', 0x6F6204, 0), ('jump', 0x6F647D, 0),
    ]:
        m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
        m.cpu.reg_write(UC_X86_REG_ESI, m.manager)
        m.cpu.reg_write(UC_X86_REG_EAX, index)
        m.cpu.emu_start(start, 0x4A5F60, count=50)
        assert m.cpu.reg_read(UC_X86_REG_EIP) == 0x4A5F60
        assert m.cpu.reg_read(UC_X86_REG_ECX) == m.manager
        ptr = m.read(m.cpu.reg_read(UC_X86_REG_ESP) + 4)
        raw = bytes(m.cpu.mem_read(ptr, 96))
        choices[label] = raw.decode('utf-16le', 'replace').split('\0')[0]
    return choices


def native_event(xml_id, filename, found, site=None):
    """从原 push 经角色 +118 和 BEA420 走到播放或销毁；对照项直接调用角色声音入口。"""
    m = OriginalGameWindows()
    table, tag, manager, cache, actor, node, record, key, field = (
        m.manager + n for n in (0, 0x1000, 0x4000, 0x6000, 0x7000, 0x9000,
                                0x9100, 0x9200, 0x9300))
    # BEA420 的单节点树，末尾 NUL 参与哈希。错拼的调用仅提供 XML 中真实存在的 T 项。
    h = 0x1505
    for char in xml_id + '\0':
        h = (h * 33 + ord(char)) & 0xFFFFFFFF
    m.cpu.mem_write(key, (xml_id + '\0').encode('utf-16le'))
    m.cpu.mem_write(field, (filename + '\0').encode('utf-16le'))
    m.write(tag, table)
    m.write(table + 8, 0xBEBE50)
    m.write(tag + 0x2C, field)
    m.write(tag + 0x3C, len(filename), len(filename))
    m.write(0x12C4934, manager)
    m.write(manager + 0x1A9C, 1)
    m.write(manager + 0x1A88, node)
    m.write(node, 0, 0, 0, 0, record)
    m.write(record, tag, h, key)
    m.write(actor, 0xDF2044)
    m.write(actor + 0x168, 1)
    m.write(actor + 0x2D28, actor)
    m.write(0xDF2044 + 0x48, m.stop + 0x200)
    m.cpu.mem_write(m.stop + 0x200, bytes.fromhex('b801000000c3'))
    # 与 reference_ador_exe.sound_sample_failure 相同的缓存和播放边界，句柄由真实索引决定。
    m.cpu.mem_write(0xBEAE30, bytes.fromhex('8bc1c20400'))
    m.cpu.mem_write(0xBE8200, b'\xb8' + cache.to_bytes(4, 'little') + bytes.fromhex('c20800'))
    m.cpu.mem_write(0xBEB050, bytes.fromhex('8b8100050000c3'))
    m.cpu.mem_write(0xB8D0D0, bytes.fromhex('c20400'))
    m.cpu.mem_write(0xBE8A90, bytes.fromhex('c21400'))
    m.write(0xEF17A4, m.stop + 0x100)
    m.cpu.mem_write(m.stop + 0x100, bytes.fromhex('c20400'))
    m.write(cache + 0x500, int(found))
    path = []
    trace = dict(push=f'{site[1]:06X}' if site else None, xml_node=xml_id, path=path)
    labels = {0x4A5F60: '4A5F60', 0xBEA100: 'BEA100', 0xBEA420: 'BEA420',
              0xBEA000: 'BEA000', 0xBEBE50: 'BEBE50', 0xBEAD70: 'BEAD70',
              0xBEB050: 'sample', m.stop + 0x100: 'destroy', 0xBE8A90: 'play'}

    def observe(cpu, address, size, data):
        """记录原 C++ 调用传递的标签和观测到的播放链路。"""
        if address == 0x4A5F60:
            ptr = m.read(cpu.reg_read(UC_X86_REG_ESP) + 4)
            raw = bytes(cpu.mem_read(ptr, 96))
            trace['event'] = raw.decode('utf-16le', 'replace').split('\0')[0]
        path.append(labels[address])

    for address in labels:
        m.cpu.hook_add(UC_HOOK_CODE, observe, begin=address, end=address)
    if site:
        m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
        m.cpu.reg_write(UC_X86_REG_ESI, actor)
        m.cpu.reg_write(UC_X86_REG_EDI, actor)
        m.cpu.reg_write(UC_X86_REG_EAX, 4)
        end = site[2] + 6
        m.cpu.emu_start(site[0], end, count=5000)
        assert m.cpu.reg_read(UC_X86_REG_EIP) == end
    else:
        m.call(0x4A5F60, actor, key, -1, 0, 0)
    return trace


def normalized(path):
    """统一 NPK 与 XML 路径的斜线和大小写。"""
    return path.replace('\\', '/').lower()


def scan(root, packages, key, basenames):
    """不按 sounds_ 前缀过滤原包，检查所有同名条目，另记完整音频包清单。"""
    found = {basename: [] for basename in basenames}
    report = dict(archives=0, entries=0, audio_archives=[], same_basename=found)
    for path in sorted(packages):
        relative = path.relative_to(root).as_posix()
        with path.open('rb') as stream:
            entries = read_index(stream, path.stat().st_size, key)
            report['archives'] += 1
            report['entries'] += len(entries)
            if relative.startswith('SoundPacks/'):
                report['audio_archives'].append(dict(path=relative, entries=len(entries)))
            for entry in entries:
                name = normalized(entry['path'])
                basename = name.split('/')[-1]
                if basename not in found:
                    continue
                stream.seek(entry['offset'])
                body = stream.read(entry['bytes'])
                assert body.startswith(b'RIFF') and body[8:12] == b'WAVE', name
                found[basename].append(dict(package=relative, path=name, bytes=len(body),
                                            sha256=hashlib.sha256(body).hexdigest()))
    return report


def matching(scan_result, path):
    """从同名检索结果中取 XML 指向的完整路径，防止跨目录误报。"""
    name = normalized(path)
    return [row for row in scan_result['same_basename'][name.split('/')[-1]] if row['path'] == name]


class NenAudio(unittest.TestCase):
    """验证技能音效、角色语音和龙虎啸普通段落三个独立来源。"""

    def test_audio_sources_and_native_consumers(self):
        """先核验纸面索引和真实样本，再核验引擎查表、空样本回收、可用样本播放三个分支。"""
        client = load_sources()['client']
        key = filename_key(EXE)
        xml = (client / 'audio.xml').read_bytes()
        self.assertEqual(xml, (PACKED / 'audio.xml').read_bytes())
        xml_sha = hashlib.sha256(xml).hexdigest()
        self.assertEqual(xml_sha, 'bbdb4aa8f37593ed597f2752840f2a298dcbb0309852abec98fc2f08b2e202fb')
        manifest = json.loads((PACKED / 'nen-skill-audio.json').read_text(encoding='utf-8'))
        self.assertEqual(manifest['database']['sha256'], xml_sha)
        self.assertEqual(set(manifest['missing_roots']), set(SITES))
        self.assertFalse(set(SITES).intersection(manifest['tags']))
        self.assertFalse(manifest['sample_overrides'])
        self.assertTrue(set(CONTROLS + ['R_NEN_TIGERATK']).issubset(manifest['tags']))
        for package in manifest['packages']:
            self.assertEqual(sha256(PACKED / package['path']), package['sha256'])

        database = ET.fromstring(xml)
        events = [*SITES, XML_FIN, *CONTROLS]
        files = {}
        for event in events:
            nodes = [n for n in database if n.get('ID', '').upper() == event]
            if event == 'NEN_RIGERATK_FIN':
                self.assertEqual(nodes, [])
                continue
            self.assertEqual(len(nodes), 1, event)
            self.assertEqual(nodes[0].tag, 'EFFECT')
            files[event] = nodes[0].attrib['FILE']
        random = database.find("./RANDOM[@ID='R_NEN_TIGERATK']")
        self.assertEqual([(item.get('TAG'), item.get('PROB')) for item in random],
                         [('NEN_TIGERATK_01', '50'), ('NEN_TIGERATK_02', '50')])
        self.assertNotIn((XML_FIN + '\0').encode('utf-16le'), EXE.read_bytes())
        basenames = sorted({normalized(path).split('/')[-1] for path in files.values()})
        loose = [p.relative_to(client).as_posix() for p in client.rglob('*.wav')
                 if p.name.lower() in basenames]
        self.assertFalse(loose)
        original = scan(client, client.rglob('*.npk'), key, basenames)
        packed = scan(PACKED, (PACKED / 'SoundPacks').rglob('*.npk'), key, basenames)
        self.assertEqual(original['archives'], 749)
        self.assertEqual(len(original['audio_archives']), 46)
        self.assertEqual(sum(row['entries'] for row in original['audio_archives']), 5634)
        for name in CONTROLS:
            originals = matching(original, files[name])
            self.assertTrue(originals, name)
            hashes = {row['sha256'] for row in originals}
            self.assertEqual({row['sha256'] for row in matching(packed, files[name])}, hashes, name)
        for name in SITES:
            if name in files:
                basename = normalized(files[name]).split('/')[-1]
                self.assertFalse(original['same_basename'][basename])
                self.assertFalse(packed['same_basename'][basename])
        self.assertTrue(matching(original, files[XML_FIN]))

        phases = tiger_phases()
        self.assertEqual(phases, {
            **{f'combo_{i}': 'R_NEN_TIGERATK' for i in range(4)},
            'combo_4': 'NEN_RIGERATK_FIN', 'dash': 'R_NEN_TIGERATK', 'jump': 'R_NEN_TIGERATK',
        })
        traces = []
        lookup = ['4A5F60', 'BEA100', 'BEA420']
        sample = lookup + ['BEA000', 'BEBE50', 'BEAD70', 'sample']
        for name, sites in SITES.items():
            registered = name if name in files else XML_FIN
            path = files[registered]
            found = bool(matching(original, path))
            for site in sites:
                trace = native_event(registered, path, found, site)
                self.assertEqual(trace['event'], name)
                self.assertEqual(trace['path'], sample + ['destroy'] if name in files else lookup)
                traces.append(trace)
        control = native_event(XML_FIN, files[XML_FIN], True)
        self.assertEqual(control['event'], XML_FIN)
        self.assertEqual(control['path'], sample + ['play'])
        if __name__ == '__main__':
            # 全量检索范围只需记录原客户端；当前项目仅列出实际气功师清单和相关样本。
            out = ROOT / 'artifacts/nen-master/audio/verification.json'
            out.parent.mkdir(parents=True, exist_ok=True)
            report = dict(
                command='.venv/Scripts/python tests/test_nen_audio.py -v',
                exe_sha256=sha256(EXE), audio_xml_sha256=xml_sha, xml_files=files,
                tiger_phases=phases, random_children=[item.attrib for item in random],
                original=original, loose=loose, packaged=packed['same_basename'],
                missing_roots=manifest['missing_roots'], native=traces, control_only=control,
                scope='原角色标签调用至查表、空句柄回收或播放入口。单节点查表，角色标识、样本缓存及播放设备为夹具。'
                      '句柄是否存在取自原包索引。T 项仅作正对照，未作替换。未执行真实声卡播放。',
            )
            out.write_text(json.dumps(report, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')


if __name__ == '__main__':
    unittest.main()
