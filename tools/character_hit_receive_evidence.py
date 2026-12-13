"""固化本轮公共命中接收、HP 请求、防御响应和死亡动作的补充证据。"""
import argparse
import hashlib
import json
from pathlib import Path
import struct
import tempfile
from exe_disasm import ROOT,export,load_pe
from ui_resources import EXE_HASH

RANGES=[(0x944608,0x94483a),(0x4be060,0x4be22a),(0x4bcf50,0x4bcf9d),
    (0x579990,0x579a20),(0x4dab10,0x4dab50),(0x77d030,0x77d0cc),
    (0x4cadcd,0x4caf2c),(0x4cbd70,0x4cc101),(0x4cc5a7,0x4ccc3e),
    (0x784390,0x7843ae),(0xae0aa0,0xae0c9a)]


def produce(destination):
    """按固定映像重建补充指令，复用已有完整接收及数值链，不复制外围系统证据。"""
    exe=ROOT/'raw-exe/DNF.exe';raw,_,_,offset=load_pe(exe)
    if hashlib.sha256(raw).hexdigest()!=EXE_HASH:raise ValueError('EXE version differs')
    export(exe,RANGES,destination);data=json.loads(destination.read_text(encoding='utf-8'))
    data['scope']='Common ordinary initial-character hit receive, controlling-side HP request, defense response, STUCK and death action. No growth/equipment/item/P2P transport or online settlement acceptance.'
    data['pvf_sha256']=hashlib.sha256((ROOT/'dnf-client/Script.pvf').read_bytes()).hexdigest()
    data['integer_constants']={hex(at):struct.unpack_from('<i',raw,offset(at))[0] for at in (0xd26250,0xd26254)}
    data['protection_threshold_f32']=struct.unpack_from('<f',raw,offset(0xd20138))[0]
    data['prior_evidence']=[dict(path=path,sha256=hashlib.sha256((ROOT/path).read_bytes()).hexdigest()) for path in [
        'docs/resources/evidence/hit-feedback-exe.json','docs/resources/evidence/character-attributes-hp-exe.json',
        'docs/resources/evidence/character-runtime-exe.json','docs/resources/evidence/character-hit-receive-rea.json']]
    data['limitations']=['Original x86 comparisons retain the named functions and use explicit external object/callback contexts.',
        'The composed initial-character bridge is verified with actual CHR/ANI/ATK and existing numerical damage; it is not a full original 4C1660/4FD290 execution comparison.',
        'Six receive notifications, HP request/assignment and defense query chains have direct native comparisons. Death entry comparison covers empty appendages and unresolved attacker, body retention, pause, sound/switch order and preserved vertical motion.',
        'Growth/equipment modifiers, active statuses, delayed damage objects (ATK +178 types 2/4), source/effect death callbacks, hit particles, audio device output and complete online settlement are not implemented or accepted by this initial-character bridge.']
    destination.write_text(json.dumps(data,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')


def main():
    """临时重建逐字节核对，不覆盖现有证据后再宣称通过。"""
    parser=argparse.ArgumentParser(description=__doc__);parser.add_argument('--check',action='store_true');args=parser.parse_args()
    destination=ROOT/'docs/resources/evidence/character-hit-receive-exe.json'
    if args.check:
        with tempfile.TemporaryDirectory() as folder:
            candidate=Path(folder)/destination.name;produce(candidate)
            for suffix in ('.json','.txt'):
                if candidate.with_suffix(suffix).read_bytes()!=destination.with_suffix(suffix).read_bytes():raise ValueError('hit receive evidence differs: '+suffix)
    else:produce(destination)
    print(json.dumps(dict(ranges=len(RANGES),checked=args.check,exe_sha256=EXE_HASH)))


if __name__=='__main__':main()
