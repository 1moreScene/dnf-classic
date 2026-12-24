"""保存固定版本CNDarkSteel的原指令输出和明确边界，不以局部证据宣称整类验收。"""
import hashlib
import json
import sys
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]
sys.path.insert(0,str(ROOT/'tests'))
from exe_disasm import load_pe
import reference_darksteel_exe as native


def build():
    """输入及边界来自独立CPU夹具；散列保护正式原版区间，未闭合项保留在报告中。"""
    raw,_,_,offset=load_pe(ROOT/'raw-exe/DNF.exe')
    ranges=[(0x8710E0,0x871740),(0x870AE0,0x870CF0),(0x6C5970,0x6C5B10),(0x6C1DE0,0x6C1E9C),(0x6C60D0,0x6C63C0),(0x6C6C60,0x6C6E00),(0x4AA9E0,0x4AAB61),(0x6C1D00,0x6C1D80),
        (0x4A77D0,0x4A7890),(0xBC3E90,0xBC3F10),(0x521C10,0x521C50),(0x86EA30,0x86EAB0),(0x584930,0x584B50),(0x584CD0,0x584DE0),(0xA9FDC0,0xA9FF10),(0x6C3F80,0x6C3FD0),(0x6C5F60,0x6C60D0),(0x5041D0,0x5042A0)]
    return dict(exe_sha256=hashlib.sha256(raw).hexdigest(),pvf_sha256=hashlib.sha256((ROOT/'dnf-client/Script.pvf').read_bytes()).hexdigest(),
        ranges={f'{a:X}:{b:X}':hashlib.sha256(raw[offset(a):offset(b-1)+1]).hexdigest() for a,b in ranges},
        scope='8710E0完整派生生产分支及单列阶段3玩家槽矩阵；50D200/图形/物理/创建/控制/计时/玩家库存边界为显式输入。6C1DE0完整前层与帧门，两份CNChangeStatus实际+50；ADABE0/AD9230作为绘制边界。6C5970实际期限双池写入，资源缓存和4770B0为记录边界。4AA9E0→6C1D00原先写新HP再比较伤害；数字/世界查询/基类回调为边界。6C60D0完整两计时器、阶段及十四项预警向量。另执行6C5F60原库存与6C3F80新增通知。完整6C6C60通过Dust真实+58→4A77D0→BC3E90/521C10，资源构造/通行/世界登记为显式边界。51F090/51DAA0原新增/移除循环；86EA30/70自身门及CountDown取消写入；584CD0/584D80/584930完整BGM有序容器与选择；A9FDC0/A9FEB0完整期限/过期查询，世界和地图字段为显式输入。没有原GPU、真实网络或真人体验验收。',
        unresolved=['钢片落地+B8/+B4地图查询采用既有公共通行实现；本证据以其返回值为输入，未联合执行原地图物理遍历','原地图/角色完整绘制剔除边界尚未原CPU闭合；当前客户端按实际图形四角与Canvas裁剪控制提交','CNRDCountDown取消位及查询已封装；地图+94对象的+B4默认期限赋值、A9FF10超时调度和原界面绘制未闭合，未引入猜测的Noire计时或超时行为','原全局16个时钟源的更新器未整体还原；当前独立Dust使用世界绝对时钟，已验证不会继承钢片命中停顿或注销','DarkSteel十四项Game/三项Client在artifacts/noirpera/naias/game10.log及client4.log通过；不代表同日志其它怪物整体通过；+5F4公共起身30022见monster-get-up.json'],
        producers=native.producers(),weight_drawing=native.weight_drawing(),weight_configuration=native.weight_configuration(),armor_maintenance=native.armor_maintenance(),steel_damage_state=native.steel_damage_state(),cloud_updates=native.cloud_updates(),teleport_targets=native.teleport_targets(),registered_and_removed=native.registered_and_removed(),object_time_source=native.object_time_source(),scene_callbacks=native.scene_callbacks(),bgm_priority=native.bgm_priority(),countdown_queries=native.countdown_queries(),steel_landing=native.steel_landing(),cloud_added=native.cloud_added(),cloud_targets=native.cloud_targets(),scene_empty_sound=native.scene_empty_sound())


def main():
    """独立保存本类证据，保留整体索引和其他类的结果。"""
    result=build();path=ROOT/'docs/pvf-script/evidence/noirpera-darksteel.json'
    path.write_text(json.dumps(result,ensure_ascii=False,indent=2)+'\n')
    print({name:len(value) for name,value in result.items() if isinstance(value,list) and name!='unresolved'})


if __name__=='__main__':main()
