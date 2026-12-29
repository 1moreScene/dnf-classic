"""逐脚本核对 Citris-60 原始与安装 PVF，记录女枪漫游 10、26、35、51 的原版数据入口。"""
import json
import re
import struct
from pathlib import Path
from zipfile import ZipFile
from gunner_common_evidence import Archive, ROOT, OriginalGameWindows, original_pvf, registry, sha
from gunner_skill_resources import load_sources
from common_skill_resources import character_paths


def mode(raw, kind):
    """原样记录每个模式的列声明、首末行和冷却，空段不从其他模式补值。"""
    data = re.search(rf'\[{kind}\](.*?)\[/{kind}\]', raw.decode('cp949'), re.S)
    record = {}
    if data:
        for key in ('static data', 'cool time', 'level info'):
            found = re.search(rf'\[{key}\]([0-9\s-]+)', data[1])
            if not found:
                continue
            values = list(map(int, found[1].split()))
            if key == 'level info':
                n = values.pop(0)
                assert len(values) % n == 0
                record[key] = dict(columns=n, rows=len(values)//n, first=values[:n], last=values[-n:])
            else:
                record[key] = values
    return record


def evidence():
    """固定版本与服务器中继代码，逐字节比较技能索引、CHR、动画和攻击数据。"""
    client = load_sources()['client']
    pvf = original_pvf()
    installed = Archive.open(ROOT / 'dnf-client/Script.pvf')
    server = Path.home()/'Downloads/源码/Citris60-Server-src-20261206.zip'
    with ZipFile(server) as archive:
        relay, = [p for p in archive.namelist() if p.endswith('/Net/PeerRelayServer.cs')]
        relay_hash = sha(archive.read(relay))
    result = dict(exe=sha((ROOT/'raw-exe/DNF.exe').read_bytes()), pvf=sha((client/'Script.pvf').read_bytes()),
                  installed_pvf=sha((ROOT/'dnf-client/Script.pvf').read_bytes()),
                  relay=relay, relay_sha256=relay_hash, classes={}, addresses={})
    assert result['pvf'] == '5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230'
    for job, name in [(5, 'atgunner'), (2, 'gunner')]:
        listing = f'skill/{name}skill.lst'
        actor = f'character/gunner/{name}.chr'
        paths = {listing, actor}
        skills = {}
        for row in registry(pvf, listing):
            if row['id'] in [3, 10, 26, 35, 51]:
                raw = pvf.read(row['path'])
                paths.add(row['path'])
                skills[str(row['id'])] = dict(path=row['path'], dungeon=mode(raw,'dungeon'), pvp=mode(raw,'pvp'))
        assert len(skills) == 5
        for section, slots in [('etc motion', [9,10,16,46,49,50,51,52]), ('etc attack info', [0,5,7])]:
            paths.update(character_paths(pvf, actor, section, slots))
        hashes = {}
        for path in sorted(paths):
            raw = pvf.read(path)
            assert raw == installed.read(path), path
            hashes[path] = sha(raw)
        result['classes'][str(job)] = dict(skills=skills, scripts=hashes)
    data = OriginalGameWindows()
    for addr, fmt in [(0xdd4a74, '8i2f3i4i'), (0xdd476c, '8i2f3i4i')]:
        result['addresses'][f'{addr:X}'] = struct.unpack('<'+fmt, data.cpu.mem_read(addr,struct.calcsize('<'+fmt)))
    for addr in (0xdd877c,0xdd8740,0xdd86f8,0xdd86d0,0xdda080,0xdda038,0xdd8568,0xdd8524,0xdd84e0):
        result['addresses'][f'{addr:X}'] = bytes(data.cpu.mem_read(addr,160)).decode('utf-16-le',errors='ignore').split(chr(0))[0]
    return result


if __name__ == '__main__':
    path = ROOT / 'docs/pvf-script/evidence/at_ranger_sonic.json'
    path.write_text(json.dumps(evidence(), indent=2, ensure_ascii=False)+'\n')
