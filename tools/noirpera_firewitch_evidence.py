"""从实际原工厂、RTTI和原KEY追踪火焰魔女四种物件，不按资源名称推测原生类。"""
import hashlib
import json
import sys
from exe_disasm import ROOT,load_pe
sys.path.insert(0,str(ROOT/'tests'))
from monster_reaction_evidence import Constructors
from noirpera_native_evidence import passive_profiles
from reference_pvf import Archive
from reference_firewitch_exe import pooled_registration


def collect():
    """复用完整610710登记域，保留明确的三种通用ACT物件与CNFireExplosion差异。"""
    raw,_,_,offset=load_pe(ROOT/'raw-exe/DNF.exe');pvf=Archive.open(ROOT/'dnf-client/Script.pvf')
    profiles=passive_profiles(Constructors(),pvf,[8090,8089,8094,40002])
    for row in profiles.values():
        aliases=row.pop('registered_aliases')
        row['registered_alias_count']=len(aliases)
        row['registered_alias_sha256']=hashlib.sha256(json.dumps(aliases,separators=(',',':')).encode()).hexdigest()
    aic='aicharacter/_weresist/magician/firewitch/body.aic'
    paths=[aic]+[f'aicharacter/_weresist/magician/firewitch/key/{name}' for name in ('a.key','s.key','d.key','strike.key','dummy.ptl','drop.ptl')]
    ranges=dict(homing_source=(0x4AAF80,0x4AB160),apc_current_target=(0x7AB3F0,0x7AB450),
        pooled_remove=(0x4ADA00,0x4ADB66),pooled_create=(0x4B0D20,0x4B0E86),
        behavior_receive=(0x946928,0x946A72),key_creation=(0x543F23,0x544474),
        fireexplosion=(0x6B91E8,0x6B92A0))
    return dict(exe_sha256=hashlib.sha256(raw).hexdigest(),pvf_sha256=hashlib.sha256(pvf.data).hexdigest(),
        scope='原KEY创建及四类工厂。三类CNRDPooledPassiveObject通过OBJ/ACT/PTL编排，40002复用既有CNFireExplosion；不把原生类确认当作完整命中或网络执行证明。',
        profiles=profiles,pooled_registration=pooled_registration(),scripts={path:hashlib.sha256(pvf.read(path)).hexdigest() for path in paths},
        ranges={name:dict(start=f'{lo:X}',end=f'{hi:X}',sha256=hashlib.sha256(raw[offset(lo):offset(hi)]).hexdigest()) for name,(lo,hi) in ranges.items()})


def main():
    """写入固定原映像与归档的可复核声明及工厂来源。"""
    report=collect();(ROOT/'docs/pvf-script/evidence/noirpera-firewitch.json').write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n')
    print({index:row['class'] for index,row in report['profiles'].items()})


if __name__=='__main__':main()
