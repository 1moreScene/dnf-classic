"""执行完整怪物工厂并读取 MSVC RTTI，生成原生动态转换使用的登记域。"""
import argparse
import hashlib
import json
import struct

from monster_reaction_evidence import Constructors, ROOT, UC_X86_REG_ESP
from test_monster_slot_evidence import dispatch
from audit_death_actions import original_monster_archive, registry
from character_actions_evidence import describe_class
from exe_disasm import load_pe

CLASSES = ('CNSteelMaster', 'CNClayMaster', 'CNMasterDogri')


def collect():
    """对 6BE570 的三种 dynamic_cast 查询完整继承列表，保留每个登记的原虚表与构造器。"""
    machine=Constructors()
    raw,_,_,offset=load_pe(ROOT/'raw-exe/DNF.exe')
    pvf=original_monster_archive()
    rows={}
    members={name:[] for name in CLASSES}
    for index in sorted(registry(pvf,'monster')):
        fields=dispatch(machine,index)
        item=describe_class(raw,offset,int(fields[2],16))
        rows[index]=dict(constructor=fields[1].upper(),vtable=fields[2].upper(),
                         type=item['type'],bases=item['bases'])
        if '.?AVCNGhoul@@' in item['bases']:
            # 7E8564 和 7E88C3 读取构造第三项。工厂在执行 call 之前停止，此时返回地址尚未入栈。
            awake = machine.read(machine.cpu.reg_read(UC_X86_REG_ESP) + 8)
            if awake not in (0, 1):
                raise ValueError((index, awake))
            rows[index].update(factory_site=f'{machine.selected[0]:X}', awake=awake)
        for name in CLASSES:
            if f'.?AV{name}@@' in item['bases']:
                members[name].append(index)
    return dict(exe_sha256=hashlib.sha256(raw).hexdigest(),pvf_sha256=hashlib.sha256(pvf.data).hexdigest(),
                scope='656 个登记工厂及原 MSVC 继承布局；不是完整动态转换器或派生行为实现证明',
                monsters=rows,sunken_rock_parents=members)


def source(report):
    """严格使用继承登记域，保留原 steel、clay、Dogri 的查询优先级。"""
    out=['//! tools/monster_native_types.py 根据原工厂及 MSVC RTTI 生成。','',
         'use super::Class;','', '/// 6BE570 依次检查三种创建者；未命中时保留默认 ATK。',
         '#[rustfmt::skip]','pub(super) fn sunken_rock(index: u32) -> Option<Class> {','    match index {']
    for name,indices in report['sunken_rock_parents'].items():
        if indices:
            out.append('        '+' | '.join(map(str,indices))+f' => Some(Class::{name}),')
    out+=['        _ => None,','    }','}','']
    ai = [int(index) for index, row in report['monsters'].items() if '.?AVCNAIMonster@@' in row['bases']]
    raw, _, _, offset = load_pe(ROOT/'raw-exe/DNF.exe')
    receivers = [int(index) for index, row in report['monsters'].items()
                 if struct.unpack_from('<I', raw, offset(int(row['vtable'], 16)+0x274))[0] == 0x7ACCE0]
    skeleton_hits = [int(index) for index, row in report['monsters'].items()
                     if struct.unpack_from('<I', raw, offset(int(row['vtable'], 16)+0x274))[0] == 0x7D79B0]
    ador2 = [int(index) for index, row in report['monsters'].items() if '.?AVCNAdor2@@' in row['bases']]
    for name, indices, comment in (
        ('ai_monster', ai, '50ECE0 仅在原 RTTI 可转为 CNAIMonster 时读取 +2600。'),
        ('ai_hit_event', receivers, '7ACCE0 在事件树之前记录非 STUCK 的活动攻击归属；只分派真实 +274 方法。'),
        ('skeleton_hit', skeleton_hits, '7D79B0 的直接受击声音按最终 +274 登记，不包含覆盖此方法的派生类。'),
        ('attached_contact', [int(n) for n, row in report['monsters'].items()
                               if struct.unpack_from('<I', raw, offset(int(row['vtable'], 16)+0x268))[0] == 0x7F11C0],
         '7F32D0 将攻击槽零常驻，7F11C0 在成功接触后申请附着。'),
        ('naias', [int(n) for n, row in report['monsters'].items() if '.?AVCNNaias@@' in row['bases']],
         '827450 的冰波创建包含 828250 调用父类更新的派生实现。'),
        ('naias_counter', [int(n) for n, row in report['monsters'].items()
                           if struct.unpack_from('<I', raw, offset(int(row['vtable'], 16)+0x274))[0] == 0x824350],
         '824350 的冰冻气体概率来自 MOB 第一项整数。'),
        ('naias_shisuke', [int(n) for n, row in report['monsters'].items()
                           if struct.unpack_from('<I', raw, offset(int(row['vtable'], 16)+0x274))[0] == 0x824B50
                           and struct.unpack_from('<I', raw, offset(int(row['vtable'], 16)+0x168))[0] == 0x824B90],
         '824B50、824B90 先播放对象声音，再调父类的受击和移除回调。'),
        ('ador2', ador2, '7BBB40 的 CNAdor2 登记域；出生、模式和临时装备共用同一派生实现。'),
    ):
        out += ['/// '+comment, '#[rustfmt::skip]', f'pub(crate) fn {name}(index: u32) -> bool {{' if name.startswith('naias') or name == 'attached_contact' else f'pub(super) fn {name}(index: u32) -> bool {{',
                '    matches!(index, '+ ' | '.join(map(str, sorted(indices))) + ')', '}', '']
    # 只有已追到相应回调的分派才导出。直接读取原槽，不用模板名称或地图摆放范围。
    for name, base, method, comment in (
        ('dark_elf_guard', 'CNDarkElfGuard', None, '7E1120 在父回调前切换模式，7E1240 设置队伍后尾调该入口。'),
        ('spirit_mode', 'CNSpirit', (0x60C, 0x824F40), '824F40 只处理模式 4、13、14、15，随后处理来源或草人。'),
        ('higher_spirit_mode', 'CNSpiritHigher', (0x60C, 0x825200), '825200 的上级精灵模式零先排除状态 13。'),
        ('tau_friendship', 'CNTauFriendShip', None, '83D602 和 83D637 通过 +3008 的次虚表发出和接收 0Eh，7B1350 查类别 22。'),
        ('tau_guard_friendship', 'CNTauFriendShip', (0x274, 0x842010), '84227C 排除防御状态 17。'),
        ('tau_meta_friendship', 'CNTauFriendShip', (0x274, 0x843530), '84359C 在取随机值以前排除无归属。'),
        ('zealot_friendship', 'CNZealotFriendShip', None, '833E20 和 832BB7 共用 +3008，7B12F0 只接受 CNZealot。'),
        ('zealot_father', 'CNZealotFriendShip', (0x164, 0x834180), '8341B2 对自身登记后把 +305C 改为 20。'),
        ('zealot_pope', 'CNZealotFriendShip', (0x164, 0x8331A0), '8331BA 对自身登记后把 +305C 改为 30。'),
        ('skeleton_jump', 'CNSkeleton', None, '7D8A10 的状态 8 原槽 2，九种 +194 均直接使用或转入这条更新。'),
        ('skeleton_mode', 'CNSkeleton', (0x60C, 0x7D78F0), '7D78F0 处理模式 0、4、5、13、14、15。'),
        ('stone_skeleton', 'CNStoneSkeleton', (0x60C, 0x7D7CA0), '7D7CA0 直接转入 7D78F0。'),
        ('szak_skeleton', 'CNSzakSkeleton', (0x60C, 0x7D7CC0), '7D7CC0 的第一步调用 7D78F0。'),
        ('spectress', 'CNWraithSpectress', (0x194, 0x7F90D0), '7F9101 用 +51C 的伪装状态覆盖默认飞行标记开关。'),
        ('rolling_spider', 'CNRollingSpider', (0x194, 0x7F18A0), '7F18A0 和 7F0530 的滚动、起跳和落地。'),
        ('araclotho', 'CNAraclothoSpider', (0x194, 0x7F2EA0), '7EF070、7EF140 发射两组导弹。'),
        ('pope_thunder', 'CNPope', (0x268, 0x833990), '8339E7 的命中落雷。'),
        ('light_thunder', 'CNEvangelistOfLight', (0x268, 0x833B30), '833B87 的命中落雷，暮光传道士使用另一回调。'),
        ('ghoul', 'CNGhoul', None, '7E5440 为公共模式，7E5BA0 和 7E5EB3 均转入此函数。'),
        ('morgan', 'CNGhoulMorgan', (0x6F4, 0x7E58E0), '7E58E0 在公共两层上附加第三层。'),
        ('lightning_kinol', 'CNLightningKinol', (0x194, 0x852260), '852830、852950 的两组落雷和 852D00 状态参数。'),
        ('vinoshu', 'CNVinoshu', (0x194, 0x83CB50), '83C7D0、83CDF0 按原类读取施法动作和召唤槽。'),
        ('tau_beast', 'CNTauBeast', (0x194, 0x83EBB0), '83F293 缩放主体，83EBB0 在砸地和咆哮时各触发一次反馈。'),
        ('hakudo', 'CNThiefHakudo', (0x194, 0x8790C0), '879450 反击瞬移、变犬，879AA0 受击解除。'),
        ('keraha', 'CNKeraha', (0x194, 0x839C10), '8398F0、839A10 的冰针预警沿用同一攻击原槽。'),
        ('dingo', 'CNDingo', (0x194, 0x7E1DD0), '7E1DD0 检查援军与防御，7E26A0 读取各自的恢复量。'),
        ('expeller', 'CNExpeller', (0x194, 0x80AB60), '8149B0 的驱逐者含装备召唤登记，同走 80AB60。'),
        ('guard_block', 'CNGuardBlock', (0x194, 0x811F80), '811F80 和 810780 切换防御属性、计时和受击状态。'),
        ('sacrifice_of_drake', 'CNSacrificeOfDrake', (0x194, 0x7E39F0), '7E39F0 依各自 MOB 计时；7E38A7 龙头统计另限 1011。'),
        ('starfish', 'CNStarFish', None, '6315C0 沼泽排除整个 CNStarFish 派生域。'),
        ('devourer', 'CNStarFishDevourer', (0x194, 0x82FAA0), '82FAA0 的跳跃、吞食和 830BF0 的状态入口。'),
        ('spirit', 'CNSpirit', None, '87DACA 按 CNSpirit 继承关系统计同队精灵。'),
        ('soul_eter', 'CNSoulEter', (0x194, 0x8287F0), '吞灵者的驱散、吞噬和 CNSuperArmor 共用更新入口。'),
        ('evil_eye', 'CNEvilEye', (0x194, 0x7FF7C0), '8000A0 换攻击槽，7FF7C0 推进激光和导弹。'),
        ('atlas', 'CNAtlas', (0x194, 0x7DE060), '7DE060 的蛛网读取当前模板的第二个整数。'),
        ('goliath', 'CNGoliath', (0x194, 0x7DDAF0), '7DDAF0 的两段召唤及低生命霸体。'),
        ('titan', 'CNTitan', (0x194, 0x7DE3F0), '7DE3F0 的驱散创建和低生命霸体。'),
        ('hela', 'CNBurningHela', (0x194, 0x838E80), '838E80 持续灼伤和 8393A0 命中出口。'),
        ('zombie', 'CNZombie', (0x238, 0x8394C0), '8394C0 的撕咬与松开状态。'),
        ('hollow_eye', 'CNZombieHollowEye', (0x194, 0x838310), '838C27 的独立眼球参数和 83832C 的发射。'),
        ('island_gab', 'CNGoblinIslandGab', (0x4, 0x84B720), '84F93A 检查 CNGoblinIslandGab，84B720 处理发给同队的第七号通知。'),
        ('sharedo', 'CNGoblinSharedo', (0x6F0, 0x84E770), '84EE10 在第 2 帧之后交给 84E770 投射 30058，84EED0 另管冰盾周期。'),
        ('goblin_goblin', 'CNGoblinGoblin', None, '849F60 为哥布林及其派生类写入各 AI 模式的移动速度增量。'),
        ('goblin_suicide', 'CNGoblinGoblin', (0x4, 0x848CF0), '848CF0 直接消费通知 15、14。849060 的伊凡另有自己的覆盖。'),
        ('krazy_ivan', 'CNGoblinKrazyIvan', (0x4, 0x849060), '849060 接收自爆通知，848E21 创建爆炸物，848E6C 经 +67C 自行销毁。'),
        ('gero', 'CNGoblinGero', (0x238, 0x847710), '84831C 赋初值，CNPrag 的构造器另覆盖投掷物。'),
        ('alex', 'CNHunterAlex', (0x194, 0x81D3F0), '81D3F0 的跳跃和落地。'),
        ('abom', 'CNAbom', None, '7DD600 及调用它的 7DD780 的公共模式。'),
    ):
        indices = [int(i) for i, row in report['monsters'].items()
                   if f'.?AV{base}@@' in row['bases'] and
                   (method is None or struct.unpack_from('<I', raw, offset(int(row['vtable'],16)+method[0]))[0] == method[1])]
        if not indices:
            raise ValueError(base)
        out += ['/// '+comment, '#[rustfmt::skip]', f'pub(crate) fn {name}(index: u16) -> bool {{',
                '    matches!(index, '+ ' | '.join(map(str, sorted(indices))) + ')', '}', '']
    # 503F6F 先由最终 +578 决定是否显示，+574 的派生入口另有投影修正。
    for name, slot, entry, comment in (
        ('base_facing', 0x6C8, 0x5017A0, '50E00E 经 +6C8 调用 5017A0。站立朝向由目标与 +2D4C 决定。'),
        ('alert_before_hit', 0x274, 0x86EB20, '86EB28 在 50A220 检查领主之前另调一次 +5F0。'),
        ('golem_alert', 0x274, 0x7F93F0, '7F9459 在父受击回调之后检查生命和同伴条件。'),
        ('dogri_alert', 0x274, 0x7FA580, '7FA595 直接调用 7F93F0，继承石巨人操纵师的通知。'),
        ('hide_monster_name', 0x578, 0x5FABD0, '503F6F 读取 +578，返回零时不画通用姓名和精英属性。'),
        ('spider_jump', 0x6B8, 0x7F14D0, '7F14D0 以状态六提交移动，幼蜘蛛的 501C80 不进入此分支。'),
        ('lotus_name', 0x574, 0x81E780, '81E780 调用通用姓名入口之前按朝向平移。'),
    ):
        indices = [int(i) for i, row in report['monsters'].items()
                   if struct.unpack_from('<I', raw, offset(int(row['vtable'], 16) + slot))[0] == entry]
        if not indices:
            raise ValueError(name)
        out += ['/// '+comment, '#[rustfmt::skip]', f'pub(crate) fn {name}(index: u16) -> bool {{',
                '    matches!(index, ' + ' | '.join(map(str, sorted(indices))) + ')', '}', '']
    rising = sorted(int(i) for i, row in report['monsters'].items() if row.get('awake') == 0)
    out += ['/// 7E85CF 的起身分支取决于工厂实参，同一虚表也可能从站立开始。',
            '#[rustfmt::skip]', 'pub(crate) fn ghoul_rise(index: u16) -> bool {',
            '    matches!(index, ' + ' | '.join(map(str, rising)) + ')', '}', '']
    # 同一父类可能保留或覆盖 +60C。按最终入口归组，禁止按编号段推断。
    groups = {}
    for index, row in report['monsters'].items():
        address = struct.unpack_from('<I', raw, offset(int(row['vtable'], 16) + 0x60c))[0]
        groups.setdefault(address, []).append(int(index))
    out += ['/// 501820 调用的 +60C 原生模式入口。仅用于分派，运行时不读取原映像。',
            '#[rustfmt::skip]', 'pub(crate) fn ai_mode_callback(index: u16) -> u32 {', '    match index {']
    for address, members in sorted(groups.items()):
        out.append('        ' + ' | '.join(map(str, sorted(members))) + f' => 0x{address:X},')
    out += ['        _ => 0,', '    }', '}', '']
    return '\n'.join(out)


def main():
    """输出可复核证据和可选的登记表，不修改原客户端。"""
    cli=argparse.ArgumentParser(description=__doc__)
    cli.add_argument('--write',action='store_true')
    args=cli.parse_args()
    report=collect()
    (ROOT/'docs/pvf-script/evidence/monster-native-types.json').write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n')
    if args.write:
        target=ROOT/'crates/game/src/passive_object/native_rtti/factory.rs'
        target.parent.mkdir(parents=True,exist_ok=True)
        target.write_text(source(report))
    print(report['sunken_rock_parents'])


if __name__=='__main__':
    main()
