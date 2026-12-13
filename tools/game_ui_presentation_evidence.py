"""导出 HUD 等级、原窗口预览及职业词条显示的原地址、字节与来源摘要。"""
import hashlib
import json
from exe_disasm import ROOT,export,load_pe
from ui_resources import EXE_HASH


def main():
    """仅导出这四处呈现修正的原链路，不把受控绘图边界当作完整原客户端验收。"""
    exe=ROOT/'raw-exe/DNF.exe'
    assert hashlib.sha256(exe.read_bytes()).hexdigest()==EXE_HASH
    output=ROOT/'docs/resources/evidence/game-ui-presentation-exe.json'
    export(exe,[(0xA54781,0xA54815),(0xA0A913,0xA0A964),(0x4B13E0,0x4B1486),
                (0x907B59,0x907B82),(0x4B3EC1,0x4B3F3E),(0x4B420C,0x4B42A3),
                (0xA0AB98,0xA0AC0D),(0x9072F7,0x90731B),(0x9766E0,0x977040),
                (0xAD89C0,0xAD8A9E)],output)
    record=json.loads(output.read_text(encoding='utf-8'))
    raw,_,_,offset=load_pe(exe)
    strings=[]
    for address in [0xD245E0,0xD0AB0C,0xE967D8]:
        start=end=offset(address)
        while raw[end:end+2]!=b'\0\0':end+=2
        strings.append(dict(va=f'0x{address:08X}',value=raw[start:end].decode('utf-16le')))
    record['strings']=strings
    record['source_hashes']={path:hashlib.sha256((ROOT/path).read_bytes()).hexdigest() for path in [
        'references/Citris60-Server/client_mod/citris_dll/citris_clean.c',
        'dnf-client/Strings/character.txt','dnf-client/Script.pvf']}
    record['scope']='Static native HUD, preview, tab constructor and job-label consumers. Python also executes native coordinates and preview ABI with a recording graphics boundary. UI input/pixels are checked through the real Rust TCP/CharacterFlow; full original-client parity is not claimed.'
    output.write_text(json.dumps(record,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')
    print(json.dumps(dict(ranges=len(record['ranges']),strings=strings),ensure_ascii=False))


if __name__=='__main__':
    main()
