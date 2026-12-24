"""重新执行原 CNMage 的局部 x86 调用，保存固定来源摘要、证据范围及尚未闭合项。"""
import hashlib
import json
from pathlib import Path
import sys

ROOT=Path(__file__).resolve().parents[1]
sys.path.insert(0,str(ROOT/'tests'))
from reference_mage_exe import casting_arguments,charge_update,powder_buff,powder_attack,repeat_input,thrust_parameters,thrust_extent,enhanced_producer,experiment_grade,fluorescent_producer,jol_producer,halloween_producer,pierce_loop,pierce_effect,flame_producer,doll_landing,doll_monster_init,doll_aura_priority,doll_feedback,doll_target_enter,doll_aura_defense,warp_use,warp_cooldown,skill_local_queue,decoy_init,decoy_contact,graphic_depth,parameter_damage,broom_velocity,broom_input,broom_interval,change_hp_progress,change_mp_progress,broom_landing,broom_crash_graphics


def build():
    """每条期待值来自原机器码执行，边界替代范围保留在各原执行函数说明中。"""
    return dict(exe_sha256=hashlib.sha256((ROOT/'raw-exe/DNF.exe').read_bytes()).hexdigest(),
        pvf_sha256=hashlib.sha256((ROOT/'dnf-client/Script.pvf').read_bytes()).hexdigest(),
        scope='isolated x86 execution; no original renderer, live process or live network acceptance',
        casting_arguments=casting_arguments(),charge_update=charge_update(),powder_buff=powder_buff(),powder_attack=powder_attack(),repeat_input=repeat_input(),thrust_parameters=thrust_parameters(),thrust_extent=thrust_extent(),enhanced_producer=enhanced_producer(),experiment_grade=experiment_grade(),fluorescent_producer=fluorescent_producer(),jol_producer=jol_producer(),halloween_producer=halloween_producer(),pierce_loop=pierce_loop(),pierce_effect=pierce_effect(),flame_producer=flame_producer(),doll_landing=doll_landing(),doll_monster_init=doll_monster_init(),doll_aura_priority=doll_aura_priority(),doll_feedback=doll_feedback(),doll_target_enter=doll_target_enter(),doll_aura_defense=doll_aura_defense(),warp_use=warp_use(),warp_cooldown=warp_cooldown(),skill_local_queue=skill_local_queue(),decoy_init=decoy_init(),decoy_contact=decoy_contact(),graphic_depth=graphic_depth(),parameter_damage=parameter_damage(),broom_velocity=broom_velocity(),broom_input=broom_input(),broom_interval=broom_interval(),change_hp_progress=change_hp_progress(),change_mp_progress=change_mp_progress(),broom_landing=broom_landing(),broom_crash_graphics=broom_crash_graphics())


def main():
    """只写本次法师证据，不覆盖整体诺伊佩拉索引或其他代理记录。"""
    output=ROOT/'docs/pvf-script/evidence/noirpera-mage-native.json'
    output.write_text(json.dumps(build(),ensure_ascii=False,indent=2)+'\n')
    print(output)


if __name__=='__main__':main()
