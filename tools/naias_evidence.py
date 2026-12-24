"""原版 MOB 编排方式与冰奈斯登记、原生回调和资源来源。"""
from collections import Counter
from pathlib import Path
import hashlib
import json
import re
import struct
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tests'))
from audit_death_actions import registry
from exe_disasm import load_pe
from reference_pvf import Archive
from reference_naias_exe import original


def collect():
    """登记数量只统计原标签；逐项比对同版 RTTI，不从工厂名判断 AI 实现。"""
    raw, _, _, offset = load_pe(ROOT/'raw-exe/DNF.exe')
    pvf = Archive.open(ROOT/'dnf-client/Script.pvf')
    registry_rows = registry(pvf,'monster')
    types = json.loads((ROOT/'docs/pvf-script/evidence/monster-native-types.json').read_text())
    assert types['exe_sha256'] == hashlib.sha256(raw).hexdigest()
    assert types['pvf_sha256'] == hashlib.sha256(pvf.data).hexdigest()
    assert set(registry_rows) == set(map(int, types['monsters']))
    residents = json.loads((ROOT/'docs/pvf-script/evidence/noirpera-residents.json').read_text())
    scope = set(map(int,residents['all_monsters']))
    categories = Counter()
    members = {}
    ai = []
    for index, path in sorted(registry_rows.items()):
        mob = pvf.read(path).decode('cp949').lower()
        tags = set(re.findall(r'^\[([^\]]+)\]', mob, re.M))
        row = types['monsters'][str(index)]
        if 'ai pattern' in tags:
            assert '.act`' in mob
            ai.append(index)
        categories['AI/ACT' if 'ai pattern' in tags else 'attack motion' if 'attack motion' in tags else 'other'] += 1
        if '.?AVCNNaias@@' in row['bases']:
            vt = int(row['vtable'],16)
            members[index] = dict(path=path, virtual={f'{n:X}':f'{struct.unpack_from("<I",raw,offset(vt+n))[0]:X}'
                for n in (0x164,0x168,0x194,0x238,0x274,0x2cc,0x60c,0x6ac,0x6f0)})
    assert scope.issubset(ai)
    sounds = []
    for pointer in (0xe78080,0xe7809c,0xe7812c,0xe7814c,0xe7816c,0xe78198,0xe781c4,0xe781e4,0xe78208):
        assert struct.pack('<I',pointer) in raw[offset(0x82a5f0):offset(0x82a810)]
        pos = offset(pointer)
        sounds.append(raw[pos:pos+100].decode('utf-16le',errors='ignore').split('\0')[0])
    sections = [(0x8242e0,0x824316),(0x824350,0x824404),(0x824410,0x824499),(0x827450,0x827690),
                (0x82ba20,0x82ba52),(0x824f40,0x824fd0),(0x82a5f0,0x82a810),(0x8272d0,0x827450),
                (0x4fa8f0,0x4faa40),(0x82a4a0,0x82a568),(0x82c170,0x82c2d0)]
    return dict(exe_sha256=types['exe_sha256'],pvf_sha256=types['pvf_sha256'],
                distribution=categories, ai=ai, resident_derived=sorted(scope), members=members,
                sounds=sounds, ranges={f'{a:X}:{b:X}':hashlib.sha256(raw[offset(a):offset(b)]).hexdigest()
                                      for a,b in sections}, execution=original())


if __name__ == '__main__':
    report = collect()
    (ROOT/'docs/pvf-script/evidence/naias.json').write_text(json.dumps(report,indent=2,ensure_ascii=False)+'\n')
    print(report['distribution'], report['sounds'])
    if '--audio' in sys.argv:
        from audio_resources import build
        from version_manifest import load_sources
        build(load_sources()['client'],ROOT/'dnf-client',False,refresh_manifest=True,content_addressed=True,
              breakables=set(report['sounds']),breakable_group='naias')
