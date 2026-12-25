//! tools/monster_native_types.py 根据原工厂及 MSVC RTTI 生成。

use super::Class;

/// 6BE570 依次检查三种创建者；未命中时保留默认 ATK。
#[rustfmt::skip]
pub(super) fn sunken_rock(index: u32) -> Option<Class> {
    match index {
        38 => Some(Class::CNSteelMaster),
        39 => Some(Class::CNClayMaster),
        40 => Some(Class::CNMasterDogri),
        _ => None,
    }
}

/// 50ECE0 仅在原 RTTI 可转为 CNAIMonster 时读取 +2600。
#[rustfmt::skip]
pub(super) fn ai_monster(index: u32) -> bool {
    matches!(index, 56000 | 56034 | 56035 | 56036 | 56037 | 56038 | 56039 | 56101 | 56102 | 56103 | 56104 | 56105 | 56106 | 56107 | 56108 | 56110 | 56112 | 56113 | 56114 | 56115 | 56116 | 56117 | 56123 | 56301 | 56302 | 56303 | 56401 | 56404 | 56405 | 56406 | 56407 | 56408 | 56409 | 56410 | 56411 | 56412 | 56413 | 56418 | 56419 | 56424 | 56450 | 56452 | 56501 | 56502 | 56503 | 56505 | 56506 | 56507 | 56701 | 56702 | 56703 | 56704 | 56705 | 56706 | 56707 | 56708 | 56709 | 56710 | 56711 | 56712 | 56713 | 56714 | 56801 | 56802 | 56803 | 61000 | 61001 | 61002 | 61003 | 61004 | 61005 | 61006 | 61007 | 61100 | 61101 | 61102 | 61103 | 61104 | 61105 | 61106 | 61108 | 61109 | 61110 | 61111 | 61112 | 61113 | 61114 | 61115 | 61116 | 61118 | 61119 | 61121 | 61122 | 61125 | 61126 | 61127 | 61128 | 61129 | 61130 | 61131 | 61132 | 61133 | 61134 | 61135 | 61136 | 61137 | 61138 | 61139 | 61141 | 61142 | 61143 | 61144 | 61145 | 61146 | 61147 | 61148 | 61149 | 61152 | 61153 | 61154 | 61202 | 61300 | 61301 | 61303 | 61304 | 61305 | 61306 | 61307 | 61320 | 61321 | 61323 | 61325 | 61326 | 61327 | 61328 | 61329 | 61330 | 61331 | 61332 | 61333 | 61334 | 61335 | 61336 | 61337 | 61338 | 61339 | 61340 | 61341 | 61342 | 61343 | 61344 | 61345 | 61346 | 61347 | 61348 | 61349 | 61350 | 61351 | 61352 | 61353 | 61354 | 61355 | 61400 | 61401 | 61402 | 61404 | 61405 | 61407 | 61408 | 61409 | 61410 | 61411 | 61412 | 61413 | 61414 | 61415 | 61416 | 61419 | 61420 | 61421 | 61422 | 61423 | 61424 | 61429 | 61430 | 61431 | 61432 | 61435 | 61450 | 61451 | 61452 | 61453 | 61454 | 61455 | 61456 | 61459 | 61493 | 61494 | 61495 | 61496 | 61508 | 61509 | 61510 | 61511 | 61513 | 61514 | 61515 | 61516 | 61517 | 61518 | 61519 | 61520 | 61521 | 61522 | 61523 | 61524 | 61525 | 61526 | 61527 | 61528 | 61529 | 61530 | 61700 | 61701 | 61702 | 61703 | 61704 | 61705 | 61706 | 61707 | 61708 | 61709 | 61710 | 61711 | 61712 | 61713 | 61714 | 61715 | 61716 | 61717 | 61718 | 61719 | 61720 | 61721 | 61722 | 61723 | 61724 | 61725 | 61726 | 61727 | 61728 | 61729 | 61730 | 61731 | 61732 | 61800 | 61801 | 61802 | 61803 | 61804 | 61805 | 61806 | 61807 | 61808 | 61809 | 61810 | 61811 | 61812 | 61813 | 61814)
}

/// 7ACCE0 在事件树之前记录非 STUCK 的活动攻击归属；只分派真实 +274 方法。
#[rustfmt::skip]
pub(super) fn ai_hit_event(index: u32) -> bool {
    matches!(index, 56000 | 56034 | 56035 | 56036 | 56037 | 56038 | 56039 | 56101 | 56102 | 56103 | 56104 | 56105 | 56106 | 56107 | 56108 | 56110 | 56112 | 56113 | 56114 | 56115 | 56116 | 56117 | 56123 | 56301 | 56302 | 56303 | 56401 | 56404 | 56405 | 56406 | 56407 | 56408 | 56409 | 56410 | 56411 | 56412 | 56413 | 56418 | 56419 | 56424 | 56450 | 56452 | 56501 | 56502 | 56503 | 56505 | 56506 | 56507 | 56701 | 56702 | 56703 | 56704 | 56705 | 56706 | 56707 | 56708 | 56709 | 56710 | 56711 | 56712 | 56713 | 56714 | 56801 | 56802 | 56803 | 61000 | 61001 | 61002 | 61003 | 61004 | 61005 | 61006 | 61007 | 61100 | 61101 | 61102 | 61103 | 61104 | 61105 | 61106 | 61108 | 61109 | 61110 | 61111 | 61112 | 61113 | 61114 | 61115 | 61116 | 61118 | 61119 | 61121 | 61122 | 61125 | 61126 | 61127 | 61128 | 61129 | 61130 | 61131 | 61132 | 61133 | 61134 | 61135 | 61136 | 61137 | 61138 | 61139 | 61141 | 61142 | 61143 | 61144 | 61145 | 61146 | 61147 | 61148 | 61149 | 61152 | 61153 | 61154 | 61202 | 61300 | 61301 | 61303 | 61304 | 61305 | 61306 | 61307 | 61320 | 61321 | 61323 | 61325 | 61326 | 61327 | 61328 | 61329 | 61330 | 61331 | 61332 | 61333 | 61334 | 61335 | 61336 | 61337 | 61338 | 61339 | 61340 | 61341 | 61342 | 61343 | 61344 | 61345 | 61346 | 61347 | 61348 | 61349 | 61350 | 61351 | 61352 | 61353 | 61354 | 61355 | 61400 | 61401 | 61402 | 61404 | 61405 | 61407 | 61408 | 61409 | 61410 | 61411 | 61412 | 61413 | 61414 | 61415 | 61416 | 61419 | 61420 | 61421 | 61422 | 61423 | 61424 | 61429 | 61430 | 61431 | 61432 | 61435 | 61450 | 61451 | 61452 | 61453 | 61454 | 61455 | 61456 | 61459 | 61493 | 61494 | 61495 | 61496 | 61508 | 61509 | 61510 | 61511 | 61513 | 61514 | 61515 | 61516 | 61517 | 61518 | 61519 | 61520 | 61521 | 61522 | 61523 | 61524 | 61525 | 61526 | 61527 | 61528 | 61529 | 61530 | 61700 | 61701 | 61702 | 61703 | 61704 | 61705 | 61706 | 61707 | 61708 | 61709 | 61710 | 61711 | 61712 | 61713 | 61714 | 61715 | 61716 | 61717 | 61718 | 61719 | 61720 | 61721 | 61722 | 61723 | 61724 | 61725 | 61726 | 61727 | 61728 | 61729 | 61730 | 61731 | 61732 | 61800 | 61801 | 61802 | 61803 | 61804 | 61805 | 61806 | 61807 | 61808 | 61809 | 61810 | 61811 | 61812 | 61813 | 61814)
}

/// 7D79B0 的直接受击声音按最终 +274 登记，不包含覆盖此方法的派生类。
#[rustfmt::skip]
pub(super) fn skeleton_hit(index: u32) -> bool {
    matches!(index, 1000 | 1001 | 1006 | 1090 | 1094 | 10003 | 50073 | 50074 | 50075 | 50076 | 55004)
}

/// 7F32D0 将攻击槽零常驻，7F11C0 在成功接触后申请附着。
#[rustfmt::skip]
pub(crate) fn attached_contact(index: u32) -> bool {
    matches!(index, 430)
}

/// 827450 的冰波创建包含 828250 调用父类更新的派生实现。
#[rustfmt::skip]
pub(crate) fn naias(index: u32) -> bool {
    matches!(index, 600 | 1022 | 50078 | 50502 | 55018 | 60006 | 60103)
}

/// 824350 的冰冻气体只在原目标回调仍为该实现时使用。
#[rustfmt::skip]
pub(crate) fn naias_counter(index: u32) -> bool {
    matches!(index, 600 | 1022 | 55018 | 60006 | 60103)
}

/// 7BBB40 的 CNAdor2 登记域；出生、模式和临时装备共用同一派生实现。
#[rustfmt::skip]
pub(super) fn ador2(index: u32) -> bool {
    matches!(index, 601 | 610 | 55020 | 60007 | 60112)
}

/// 7E1120 在父回调前切换模式，7E1240 设置队伍后尾调该入口。
#[rustfmt::skip]
pub(crate) fn dark_elf_guard(index: u16) -> bool {
    matches!(index, 1095 | 1098 | 55013)
}

/// 824F40 只处理模式 4、13、14、15，随后处理来源或草人。
#[rustfmt::skip]
pub(crate) fn spirit_mode(index: u16) -> bool {
    matches!(index, 600 | 602 | 603 | 1022 | 50078 | 50502 | 55017 | 55018 | 55019 | 60006 | 60008 | 60009 | 60103 | 60113 | 60115)
}

/// 825200 的上级精灵模式零先排除状态 13。
#[rustfmt::skip]
pub(crate) fn higher_spirit_mode(index: u16) -> bool {
    matches!(index, 604 | 605 | 606 | 607 | 60020 | 60021 | 60022 | 60023)
}

/// 83D602 和 83D637 通过 +3008 的次虚表发出和接收 0Eh，7B1350 查类别 22。
#[rustfmt::skip]
pub(crate) fn tau_friendship(index: u16) -> bool {
    matches!(index, 11 | 12 | 13 | 14 | 15 | 16 | 17 | 908 | 10001 | 50002 | 50071)
}

/// 84227C 排除防御状态 17。
#[rustfmt::skip]
pub(crate) fn tau_guard_friendship(index: u16) -> bool {
    matches!(index, 14)
}

/// 84359C 在取随机值以前排除无归属。
#[rustfmt::skip]
pub(crate) fn tau_meta_friendship(index: u16) -> bool {
    matches!(index, 17)
}

/// 833E20 和 832BB7 共用 +3008，7B12F0 只接受 CNZealot。
#[rustfmt::skip]
pub(crate) fn zealot_friendship(index: u16) -> bool {
    matches!(index, 260 | 261 | 262 | 263 | 264 | 265 | 266 | 50009 | 50010 | 50011 | 50012 | 55008 | 55024 | 56414 | 56415 | 56416 | 56417 | 60102 | 61433 | 61434)
}

/// 8341B2 对自身登记后把 +305C 改为 20。
#[rustfmt::skip]
pub(crate) fn zealot_father(index: u16) -> bool {
    matches!(index, 261 | 265 | 55024 | 61433)
}

/// 8331BA 对自身登记后把 +305C 改为 30。
#[rustfmt::skip]
pub(crate) fn zealot_pope(index: u16) -> bool {
    matches!(index, 262 | 266 | 61434)
}

/// 7D8A10 的状态 8 原槽 2，九种 +194 均直接使用或转入这条更新。
#[rustfmt::skip]
pub(crate) fn skeleton_jump(index: u16) -> bool {
    matches!(index, 1000 | 1001 | 1006 | 1090 | 1094 | 10003 | 50073 | 50074 | 50075 | 50076 | 55004)
}

/// 7D78F0 处理模式 0、4、5、13、14、15。
#[rustfmt::skip]
pub(crate) fn skeleton_mode(index: u16) -> bool {
    matches!(index, 1000 | 1006 | 1090 | 10003 | 50073 | 50075 | 50076 | 55004)
}

/// 7D7CA0 直接转入 7D78F0。
#[rustfmt::skip]
pub(crate) fn stone_skeleton(index: u16) -> bool {
    matches!(index, 1001)
}

/// 7D7CC0 的第一步调用 7D78F0。
#[rustfmt::skip]
pub(crate) fn szak_skeleton(index: u16) -> bool {
    matches!(index, 50074)
}

/// 7F9101 用 +51C 的伪装状态覆盖默认飞行标记开关。
#[rustfmt::skip]
pub(crate) fn spectress(index: u16) -> bool {
    matches!(index, 411)
}

/// 7F18A0 和 7F0530 的滚动、起跳和落地。
#[rustfmt::skip]
pub(crate) fn rolling_spider(index: u16) -> bool {
    matches!(index, 420 | 3012)
}

/// 7EF070、7EF140 发射两组导弹。
#[rustfmt::skip]
pub(crate) fn araclotho(index: u16) -> bool {
    matches!(index, 422 | 55027)
}

/// 8339E7 的命中落雷。
#[rustfmt::skip]
pub(crate) fn pope_thunder(index: u16) -> bool {
    matches!(index, 262 | 266 | 61434)
}

/// 833B87 的命中落雷，暮光传道士使用另一回调。
#[rustfmt::skip]
pub(crate) fn light_thunder(index: u16) -> bool {
    matches!(index, 50010 | 56416)
}

/// 7E5440 为公共模式，7E5BA0 和 7E5EB3 均转入此函数。
#[rustfmt::skip]
pub(crate) fn ghoul(index: u16) -> bool {
    matches!(index, 400 | 401 | 402 | 403 | 404 | 405 | 406 | 407 | 408 | 409 | 3016 | 3017 | 50034)
}

/// 7E58E0 在公共两层上附加第三层。
#[rustfmt::skip]
pub(crate) fn morgan(index: u16) -> bool {
    matches!(index, 402)
}

/// 852830、852950 的两组落雷和 852D00 状态参数。
#[rustfmt::skip]
pub(crate) fn lightning_kinol(index: u16) -> bool {
    matches!(index, 9 | 43001 | 55022)
}

/// 8398F0、839A10 的冰针预警沿用同一攻击原槽。
#[rustfmt::skip]
pub(crate) fn keraha(index: u16) -> bool {
    matches!(index, 21 | 3014 | 50024 | 60104)
}

/// 7E1DD0 检查援军与防御，7E26A0 读取各自的恢复量。
#[rustfmt::skip]
pub(crate) fn dingo(index: u16) -> bool {
    matches!(index, 50090 | 55026)
}

/// 8149B0 的驱逐者含装备召唤登记，同走 80AB60。
#[rustfmt::skip]
pub(crate) fn expeller(index: u16) -> bool {
    matches!(index, 700 | 60108)
}

/// 811F80 和 810780 切换防御属性、计时和受击状态。
#[rustfmt::skip]
pub(crate) fn guard_block(index: u16) -> bool {
    matches!(index, 50066 | 60109)
}

/// 7E39F0 依各自 MOB 计时；7E38A7 龙头统计另限 1011。
#[rustfmt::skip]
pub(crate) fn sacrifice_of_drake(index: u16) -> bool {
    matches!(index, 1011 | 60116)
}

/// 6315C0 沼泽排除整个 CNStarFish 派生域。
#[rustfmt::skip]
pub(crate) fn starfish(index: u16) -> bool {
    matches!(index, 250 | 251 | 252 | 253 | 60100)
}

/// 82FAA0 的跳跃、吞食和 830BF0 的状态入口。
#[rustfmt::skip]
pub(crate) fn devourer(index: u16) -> bool {
    matches!(index, 253 | 60100)
}

/// 87DACA 按 CNSpirit 继承关系统计同队精灵。
#[rustfmt::skip]
pub(crate) fn spirit(index: u16) -> bool {
    matches!(index, 600 | 601 | 602 | 603 | 610 | 1022 | 50069 | 50078 | 50098 | 50502 | 50507 | 55017 | 55018 | 55019 | 55020 | 60006 | 60007 | 60008 | 60009 | 60103 | 60112 | 60113 | 60115)
}

/// 吞灵者的驱散、吞噬和 CNSuperArmor 共用更新入口。
#[rustfmt::skip]
pub(crate) fn soul_eter(index: u16) -> bool {
    matches!(index, 50069 | 50507)
}

/// 8000A0 换攻击槽，7FF7C0 推进激光和导弹。
#[rustfmt::skip]
pub(crate) fn evil_eye(index: u16) -> bool {
    matches!(index, 750 | 751 | 752 | 55021)
}

/// 7DE060 的蛛网读取当前模板的第二个整数。
#[rustfmt::skip]
pub(crate) fn atlas(index: u16) -> bool {
    matches!(index, 760 | 50030 | 60107)
}

/// 7DDAF0 的两段召唤及低生命霸体。
#[rustfmt::skip]
pub(crate) fn goliath(index: u16) -> bool {
    matches!(index, 761 | 50031 | 60106)
}

/// 7DE3F0 的驱散创建和低生命霸体。
#[rustfmt::skip]
pub(crate) fn titan(index: u16) -> bool {
    matches!(index, 762 | 50032 | 60105)
}

/// 838E80 持续灼伤和 8393A0 命中出口。
#[rustfmt::skip]
pub(crate) fn hela(index: u16) -> bool {
    matches!(index, 50033 | 50501)
}

/// 8394C0 的撕咬与松开状态。
#[rustfmt::skip]
pub(crate) fn zombie(index: u16) -> bool {
    matches!(index, 210 | 211 | 212 | 50001 | 50033 | 50501 | 55003 | 55011 | 60114)
}

/// 838C27 的独立眼球参数和 83832C 的发射。
#[rustfmt::skip]
pub(crate) fn hollow_eye(index: u16) -> bool {
    matches!(index, 211 | 60114)
}

/// 849060 接收自爆通知，848E21 创建爆炸物，848E6C 经 +67C 自行销毁。
#[rustfmt::skip]
pub(crate) fn krazy_ivan(index: u16) -> bool {
    matches!(index, 5006 | 50070 | 60101)
}

/// 84831C 赋初值，CNPrag 的构造器另覆盖投掷物。
#[rustfmt::skip]
pub(crate) fn gero(index: u16) -> bool {
    matches!(index, 6 | 40003 | 41003 | 50004)
}

/// 81D3F0 的跳跃和落地。
#[rustfmt::skip]
pub(crate) fn alex(index: u16) -> bool {
    matches!(index, 201 | 3015 | 10004 | 42003 | 43003)
}

/// 7DD600 及调用它的 7DD780 的公共模式。
#[rustfmt::skip]
pub(crate) fn abom(index: u16) -> bool {
    matches!(index, 413 | 760 | 761 | 762 | 50030 | 50031 | 50032 | 60105 | 60106 | 60107)
}

/// 86EB28 在 50A220 检查领主之前另调一次 +5F0。
#[rustfmt::skip]
pub(crate) fn alert_before_hit(index: u16) -> bool {
    matches!(index, 1050 | 1051 | 1052 | 1053 | 61425 | 61426 | 61427 | 61428)
}

/// 7F9459 在父受击回调之后检查生命和同伴条件。
#[rustfmt::skip]
pub(crate) fn golem_alert(index: u16) -> bool {
    matches!(index, 37 | 38 | 39 | 50006 | 50094 | 56109)
}

/// 7FA595 直接调用 7F93F0，继承石巨人操纵师的通知。
#[rustfmt::skip]
pub(crate) fn dogri_alert(index: u16) -> bool {
    matches!(index, 40)
}

/// 503F6F 读取 +578，返回零时不画通用姓名和精英属性。
#[rustfmt::skip]
pub(crate) fn hide_monster_name(index: u16) -> bool {
    matches!(index, 711 | 50064 | 50065 | 50066 | 50067 | 50068 | 60001 | 60012 | 60025 | 60040 | 60109)
}

/// 81E780 调用通用姓名入口之前按朝向平移。
#[rustfmt::skip]
pub(crate) fn lotus_name(index: u16) -> bool {
    matches!(index, 3002)
}

/// 7E85CF 的起身分支取决于工厂实参，同一虚表也可能从站立开始。
#[rustfmt::skip]
pub(crate) fn ghoul_rise(index: u16) -> bool {
    matches!(index, 400 | 401 | 402 | 405 | 407 | 3016 | 3017)
}
