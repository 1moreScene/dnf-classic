"""固定Citris-60原1006及30504入口执行记录，不覆盖并行原生总审计。"""
import hashlib
import json
import sys
from exe_disasm import ROOT,load_pe
from version_manifest import load_sources
sys.path.insert(0,str(ROOT/'tests'))
from reference_fallen_guardian_exe import target_hit_sounds,constructor_and_damage,sleep_producer,burrow_targets,stick_damage_callback,stick_parameters,zero_level_status_gate,ai_modes


def collect():
    """保留真入口范围、固定双哈希和各原调用边界，参数输出独立于当前Rust实现。"""
    raw,_,_,offset=load_pe(ROOT/'raw-exe/DNF.exe')
    # 保留原函数区间，不要求测试环境预先导出本地分析工程。
    entries={f'{a:08x}':dict(start=f'{a:08x}',end=f'{b:08x}') for a,b in (
        (0x7D7F80,0x7D7FA5),(0x7D7FC0,0x7D8030),(0x7D9750,0x7D9834),
        (0x7D85A0,0x7D8692),(0x61F0E0,0x61F11C),(0x61F6A0,0x61F84A),
        (0x7DB7F0,0x7DBBB4),(0x61E060,0x61E069),(0x4BA9B0,0x4BAA5D),
        (0x4C0150,0x4C0475),(0xADAF80,0xADAFF5),(0x7D78F0,0x7D797C),
        (0x7D79B0,0x7D79E1),
    )}
    # 证据文件锁定的是原包。安装包的相关条目由 test_reachable_resources 另行逐份核对。
    with (load_sources()['client'] / 'Script.pvf').open('rb') as pvf:
        pvf_sha256 = hashlib.file_digest(pvf, 'sha256').hexdigest()
    return dict(exe_sha256=hashlib.sha256(raw).hexdigest(),pvf_sha256=pvf_sha256,
        hit_sounds=target_hit_sounds(),constructor_and_damage=constructor_and_damage(),sleep_producer=sleep_producer(),burrow_targets=burrow_targets(),
        stick_damage_callback=stick_damage_callback(),stick_parameters=stick_parameters(),zero_level_status_gate=zero_level_status_gate(),ai_modes=ai_modes(),
        ranges={name:dict(start=v['start'],end=v['end'],sha256=hashlib.sha256(raw[offset(int(v['start'],16)):offset(int(v['end'],16))]).hexdigest()) for name,v in entries.items()},
        scope='只确认Noire普通工厂1006初值、原伤害门、Magic4生产、CNSkeleton角色选敌及30504的原基类参数/目标回调。伤害基类、通用矩形、创建及容器边界在各原CPU函数中逐项明示；实际碰撞/联机/Canvas由正式运行时另验。')


def main():
    """重建正式证据并打印原入口样本数，不修改素材和游戏配置。"""
    result=collect();path=ROOT/'docs/pvf-script/evidence/noirpera-fallen-guardian.json'
    temporary=path.with_suffix('.json.tmp');temporary.write_text(json.dumps(result,ensure_ascii=False,indent=2)+'\n');temporary.replace(path)
    print({name:len(value) for name,value in result.items() if isinstance(value,list)})


if __name__=='__main__':main()
