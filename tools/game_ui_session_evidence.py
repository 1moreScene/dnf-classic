"""记录角色入场 HUD 接入所复用的原代码、PVF 和本地参考服务端身份。"""
import argparse
import hashlib
import json
from pathlib import Path
from exe_disasm import ROOT,export,load_pe
from ui_resources import EXE_HASH,native_strings
from client_language import produce
from version_manifest import load_sources


def main():
    """固定原指令区间，并记录完整参考文件摘要，不把其自定义扩展混作原协议。"""
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--server',type=Path,required=True)
    args=parser.parse_args()
    exe=ROOT/'raw-exe/DNF.exe'
    assert hashlib.sha256(exe.read_bytes()).hexdigest()==EXE_HASH
    output=ROOT/'docs/resources/evidence/game-ui-session-exe.json'
    export(exe,[(0x423320,0x4233BD),(0x42C484,0x42C5F5),(0x42C708,0x42C743),
                (0x42C76A,0x42C886),(0x42C950,0x42C9D9),
                (0x4DD440,0x4DD480),(0x43F720,0x43F749),
                (0xA07430,0xA07910),(0xA53B29,0xA53C01),
                (0x976DE0,0x977040),(0x977408,0x977653)],output)
    document=json.loads(output.read_text(encoding='utf-8'))
    document['scope']='Static packet/attribute/render consumer evidence. The integration tests use the Rust TCP server and the real CharacterFlow; original instructions validate ordinary no-equipment, stamina-100 attribute conversion. Full HUD parity, all equipment/status modifiers, and a running native-window acceptance are not claimed.'
    names=['Models/CoreModels.cs','Handlers/Core/CharacterHandlers.cs','Data/CharacterStore.Core.cs',
           'Rules/World/CharacterGrowthAndSkills.cs','Rules/World/WorldAndPvpPackets.cs',
           'Rules/Items/ItemAndEconomyPackets.cs','Proto/Core/CitrisCompat.cs','Proto/Core/RequestPackets.cs']
    document['reference_server']=[dict(path=name,sha256=hashlib.sha256((args.server/name).read_bytes()).hexdigest()) for name in names]
    document['prior_evidence']=[dict(path=name,sha256=hashlib.sha256((ROOT/name).read_bytes()).hexdigest()) for name in [
        'docs/resources/evidence/character-common-attributes-exe.json',
        'docs/resources/evidence/character-attributes-hp-exe.json',
        'docs/resources/evidence/game-window-management-exe.json']]
    document['pvf_sha256']=hashlib.sha256((ROOT/'dnf-client/Script.pvf').read_bytes()).hexdigest()
    numbered=native_strings(exe)
    document['native_numbered_strings_source_sha256']=hashlib.sha256(numbered).hexdigest()
    language,manifest=produce(load_sources()['client'])
    assert language==(ROOT/'dnf-client/native/ui-numbered-zh.str').read_bytes()
    document['localization']=manifest
    strings={}
    for body,encoding in [(numbered,'cp949'),(language,'gbk')]:
        for line in body.decode(encoding).splitlines():
            if '>' in line:
                key,value=line.split('>',1)
                if key.isascii() and key.isdigit():strings[int(key)]=value
    document['native_numbered_strings']={str(key):strings[key] for key in [0xA4C8,0xA4C9,0xA4CA,0xA4CB,0x5266,0x5267,0x5268,0x5269]}
    raw,_,_,offset=load_pe(exe)
    formats=[]
    for address in [0xD19300,0xEAE2F8]:
        start=end=offset(address)
        while raw[end:end+2]!=b'\0\0':end+=2
        formats.append(dict(va=f'0x{address:08X}',value=raw[start:end].decode('utf-16le')))
    document['currency_formats']=formats
    output.write_text(json.dumps(document,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')
    print(json.dumps(dict(ranges=len(document['ranges']),reference_files=len(names))))


if __name__=='__main__':
    main()
