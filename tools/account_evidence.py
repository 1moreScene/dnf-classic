"""复核账号输入、按钮提交、状态切换与本地参考服务端的证据。"""
import hashlib
import json
from exe_disasm import ROOT, load_pe, export
from ui_resources import EXE_HASH


def main():
    """导出固定客户端的相关指令；注册是项目扩展，不推断为原生指令。"""
    exe = ROOT / 'raw-exe/DNF.exe'
    raw, _, _, offset = load_pe(exe)
    assert hashlib.sha256(raw).hexdigest() == EXE_HASH
    assert raw[offset(0xec151c):offset(0xec151c)+20] == 'login.img\0'.encode('utf-16le')
    dest = ROOT / 'docs/resources/evidence/account-exe.json'
    export(exe, [(0x959593, 0x9595b9), (0xac2860, 0xac297c), (0xac2980, 0xac29ca),
                 (0xac29d0, 0xac2ce0), (0xac2ce0, 0xac2e60), (0xac3260, 0xac33de),
                 (0xac3620, 0xac36ac)], dest)
    sources = [
        'references/Citris60-Server/src/Citris60.Server/Handlers/Core/AccountHandlers.cs',
        'references/Citris60-Server/src/Citris60.Server/Proto/PacketIds.cs',
        'references/Citris60-Server/src/Citris60.Server/Proto/Core/RequestPackets.cs',
        'references/Citris60-Server/tests/test_citris60_e2e.py',
        'docs/resources/evidence/character-session-nudp-exe.json',
    ]
    evidence = json.loads(dest.read_text(encoding='utf8'))
    evidence['sha256'] = {path: hashlib.sha256((ROOT / path).read_bytes()).hexdigest() for path in sources}
    dest.write_text(json.dumps(evidence, indent=2) + '\n', encoding='utf8')


if __name__ == '__main__':
    main()
