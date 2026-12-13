"""固定同版本角色自身成长、公共四维 getter、面板攻击和属性消费者证据。"""
from __future__ import annotations
import argparse
import hashlib
import json
from pathlib import Path
import tempfile
from exe_disasm import ROOT, export
from ui_resources import EXE_HASH

RANGES=[(0x912094,0x91216d),(0x4d4205,0x4d4f8f),(0x4bccc0,0x4bce16),(0x4bbfe0,0x4bc10d),
        (0x4c43d0,0x4c47a0),(0x4f30b0,0x4f31f0),(0x7a6c30,0x7a6df0),
        (0xcf6c70,0xcf6c9b),(0x4bdf40,0x4be05d),(0x4cf6d0,0x4cf891),
        (0xa07430,0xa095fe),(0x4e10a0,0x4e12e5),(0x4e12f0,0x4e17bf)]


def produce(destination):
    """重建来源摘要和逐指令记录，保留已有伤害及初始属性证据的确切身份。"""
    source=ROOT/'raw-exe/DNF.exe'
    if hashlib.sha256(source.read_bytes()).hexdigest()!=EXE_HASH:raise ValueError('EXE version differs')
    export(source,RANGES,destination)
    data=json.loads(destination.read_text(encoding='utf-8'))
    data['scope']='Intrinsic CHR growth and ordinary no-equipment/no-status consumers. Selected original growth block and full getter/attack-power/damage functions run in isolated x86. Account rewards and correction multipliers are recorded boundaries; no running original client or online settlement acceptance.'
    paths=['docs/pvf-script/evidence/chr-exe.json','docs/resources/evidence/character-attributes-hp-exe.json','docs/resources/evidence/character-runtime-exe.json']
    data['prior_evidence']=[dict(path=p,sha256=hashlib.sha256((ROOT/p).read_bytes()).hexdigest()) for p in paths]
    data['pvf_sha256']=hashlib.sha256((ROOT/'dnf-client/Script.pvf').read_bytes()).hexdigest()
    data['growth']={'initial':'CHR+20','unadvanced':'CHR+77','advanced':'CHR+77+growType*57',
                    'unadvanced_levels':'min(level,18)-1','advanced_levels':'level>18 ? level-18 : 0',
                    'arithmetic':'wrapping multiply/add in each original u16/u32 storage field before runtime unit conversion',
                    'excluded_inputs':['CharacterInfo+238 additional record','CharacterInfo+9A0..AF0 correction multipliers','awakening-specific lifecycle and skills']}
    data['dependencies']=[
        {'from':'strength/intelligence','to':'physical/magical attack power','consumer':'4BCCC0','rules':'114F074/114F024 from EtcParameter [damage fomula constant]'},
        {'from':'strength/intelligence','to':'physical/magical base damage multiplier','consumer':'9366A0 -> 9373F0'},
        {'from':'strength/intelligence','to':'physical/magical flat damage addition','consumer':'9373F0','rules':'114EFEC/114F01C'},
        {'from':'vitality/spirit','to':'physical/magical flat damage subtraction','consumer':'9373F0','rules':'114F014/114F054'},
        {'from':'elemental resistance','to':'elemental damage factor','consumer':'4FD290 -> 9373F0'},
        {'from':'speed/weight/jump/recovery/HP/MP/STUCK','to':'existing public runtime consumers','prior':'character-runtime-exe.json and character-attributes-hp-exe.json'}]
    data['limitations']=['The growth CPU comparison executes 4D429E..4D4456, not the full object constructor 4D3DC0. Initial conversion executes 4DD440 and 4DE3C0 with mode 3, percentage 100 and no extra sources.',
        '4BCCC0 comparisons retain its full arithmetic and actual integer property getters; only mode rule scaling is supplied externally.',
        'No automatic HP/MP recovery, status container, encumbrance, account progression/rewards, awakening skills, equipment additions, PvP scaling or user-interface acceptance is inferred.']
    destination.write_text(json.dumps(data,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')


def main():
    """生成或逐字节核对证据；来源漂移必须明确失败。"""
    parser=argparse.ArgumentParser(description=__doc__);parser.add_argument('--check',action='store_true');args=parser.parse_args()
    destination=ROOT/'docs/resources/evidence/character-common-attributes-exe.json'
    if args.check:
        with tempfile.TemporaryDirectory() as temporary:
            output=Path(temporary)/destination.name;produce(output)
            for suffix in ['.json','.txt']:
                if output.with_suffix(suffix).read_bytes()!=destination.with_suffix(suffix).read_bytes():raise ValueError(f'evidence differs: {suffix}')
        print('common character attribute evidence matches')
    else:produce(destination)


if __name__=='__main__':main()
