"""复核本版本 USERINFO、PROGRESS、角色资料虚表及成长和面板消费者。"""
import hashlib
import json
import struct
from exe_disasm import ROOT, export, load_pe
from ui_resources import EXE_HASH


def main():
    """导出本轮补查的指令、虚表槽及本地参考文件摘要，原有成长算术证据按哈希复用。"""
    exe = ROOT / 'raw-exe/DNF.exe'
    raw, _, _, offset = load_pe(exe)
    assert hashlib.sha256(raw).hexdigest() == EXE_HASH
    output = ROOT / 'docs/resources/evidence/character-growth-session-exe.json'
    export(exe, [(0x423C7C, 0x423D05), (0x423DF9, 0x423E9B),
                 (0x424861, 0x424997), (0x424EED, 0x424F56),
                 (0x424F56, 0x42506E), (0x42C950, 0x42C969),
                 (0x4DF050, 0x4DF13E), (0x4E4EA0, 0x4E4F98),
                 (0x4E4BE0, 0x4E4D3C)], output)
    evidence = json.loads(output.read_text(encoding='utf-8'))
    assert all(i['mnemonic'] != '.byte' for r in evidence['ranges'] for i in r['instructions'])
    evidence['tables'] = []
    for field in (0xDF0E60, 0xDF1628, 0xDF1E28, 0xDF2628, 0xDF2E28, 0xDF3630, 0xDF3E80):
        base = field - 0x5E4
        slots = {hex(n): hex(struct.unpack_from('<I', raw, offset(base+n))[0])
                 for n in (0x5D4, 0x5D8, 0x5E0, 0x5E4, 0x5EC)}
        assert slots['0x5e4'] == '0x4dd440'
        evidence['tables'].append(dict(base=hex(base), slots=slots))
    server = 'references/Citris60-Server/src/Citris60.Server/'
    sources = [server+name for name in ['Handlers/Core/CharacterHandlers.cs',
               'Proto/Core/CitrisCompat.cs', 'Rules/World/WorldAndPvpPackets.cs', 'Net/ChannelCodec.cs']]
    sources += ['dnf-client/Script.pvf', 'dnf-client/Strings/character.txt',
                'docs/resources/evidence/character-common-attributes-rea.json',
                'docs/resources/evidence/character-common-attributes-exe.json',
                'docs/resources/evidence/game-ui-session-exe.json',
                'docs/resources/evidence/game-ui-presentation-exe.json',
                'docs/pvf-script/evidence/chr-exe.txt']
    evidence['source_sha256'] = {name: hashlib.sha256((ROOT/name).read_bytes()).hexdigest() for name in sources}
    output.write_text(json.dumps(evidence, indent=2)+'\n', encoding='utf-8')


if __name__ == '__main__':
    main()
