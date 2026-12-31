//! 逐项核对全局入口的边界与原有消费者；样例数据只用于测试。
use super::{
    animation::*, attack::*, input::*, motion::*, network::*, object::*, skill::*, state::*,
};
use crate::{
    animation::{AnimationClip, AnimationFrame},
    attack::{AttackActiveStatus, AttackInfo},
    character::{StateRequestQueue, state::CharacterState},
    collision::CollisionBox,
    command::CNCommandChecker,
    input::KeyboardState,
    skill::{CNRDSkill, SkillCollection, SkillDataSource, SkillValueModifier},
};
use anyhow::Result;
use std::sync::Arc;

struct Modifier(Vec<(SkillDataSource, i32, i32)>);
impl SkillValueModifier for Modifier {
    /// 记录实际被修正的表、列和技能，区分值为零与根本没有该列。
    fn modify(&mut self, value: i32, column: i32, source: SkillDataSource, id: i32) -> i32 {
        self.0.push((source, column, id));
        value + 1
    }
}

/// 静态列与等级列保持原索引，开场冷却按实际等级选取。
#[test]
fn skill_columns_and_owner() -> Result<()> {
    let mut skills = SkillCollection::default();
    assert!(GetSkill(&skills, 9).is_none());
    assert_eq!(GetSkillLevel(&skills, 9), 0);
    let data = serde_json::from_value(serde_json::json!({
        "static_data":[0], "level_info":[[7,12],[3,6]], "consume_mp":[], "cool_time":[],
        "consume_items":[], "linked_cooltime_skills":[], "weapon_effect_type":"None",
        "command_cool_time_reduction":0, "command_mp_reduction":0, "start_cool_time":[11,17]
    }))?;
    let mut s = CNRDSkill::new(9, data);
    s.set_learned_level(1);
    s.level = 2;
    skills.skills.insert(9, s);
    let s = GetSkill(&skills, 9).unwrap();
    assert_eq!(GetSkillLevel(&skills, 9), 2);
    let mut owner = Modifier(Vec::new());
    assert_eq!(GetCustomIntDataSize(s), 1);
    assert_eq!(GetIntData(s, 0, Some(&mut owner)), 1);
    assert_eq!(GetIntData(s, -1, Some(&mut owner)), 0);
    assert_eq!(GetLevelData(s, 1, 2, Some(&mut owner)), 7);
    assert_eq!(GetLevelData(s, 1, 0, Some(&mut owner)), 0);
    assert_eq!(GetLevelData(s, 2, 1, Some(&mut owner)), 0);
    assert_eq!(
        owner.0,
        [
            (SkillDataSource::StaticData, 0, 9),
            (SkillDataSource::LevelInfo, 1, 9)
        ]
    );
    SetStartCoolTime(&mut skills, 50)?;
    assert_eq!(GetSkill(&skills, 9).unwrap().remaining_cool_time(55), 12);
    Ok(())
}

/// 强制位只替代控制检查，死亡保护和已发送标记仍在实际队列中生效。
#[test]
fn request_ownership_and_death() {
    use CharacterState::{Dead, Standing};
    let mut q = StateRequestQueue::new(0x211);
    assert!(!AddSetStatePacketActiveObject(
        &mut q,
        Standing,
        vec![],
        1,
        false
    ));
    assert!(AddSetStatePacketCollisionObject(
        &mut q,
        Dead,
        vec![3],
        1,
        false,
        true
    ));
    assert!(!AddSetStatePacketCollisionObject(
        &mut q,
        Standing,
        vec![],
        2,
        true,
        true
    ));
    assert_eq!(q.unsent().unwrap().arguments, [3]);
    q.mark_sent();
    assert!(q.unsent().is_none());
    q.acknowledge(Dead);
    assert!(AddSetStatePacketActiveObject(
        &mut q,
        Standing,
        vec![],
        1,
        true
    ));
}

/// 两个域内的同号对象必须独立占用命中记录，半字均按无符号解释。
#[test]
fn identity_and_hit_history() {
    let mut history = crate::combat::hit_history::HitHistory::default();
    assert_eq!(GetObjectId([0xfffe, 0xfedc]), 0xfffefedc);
    for id in [[1, 9], [2, 9]] {
        assert_eq!([GetGroup(id), GetUniqueId(id)], id);
        assert!(AddHitObject(&mut history, GetObjectId(id)));
        assert!(!AddHitObject(&mut history, GetObjectId(id)));
    }
}

/// 异常附加参数不会泄漏到下一次普通异常，伤害和倍率独立。
#[test]
fn attack_slot_reuse() {
    let mut atk = AttackInfo::default();
    SetCurrentAttackPower(&mut atk, 21.5);
    SetCurrentAttackBonusRate(&mut atk, -10);
    SetChangeStatusIntoAttackInfoWithEtc(
        &mut atk,
        1,
        AttackActiveStatus {
            parameters: vec![2, 3],
            ..Default::default()
        },
    );
    SetChangeStatusIntoAttackInfo(&mut atk, 1, 6, 0.5, 3, 17);
    assert!(atk.active_status[1].parameters.is_empty());
    assert_eq!(atk.active_status[0].status, 18);
    assert_eq!(atk.damage, 21.5);
    assert_eq!(GetCurrentAttackBonusRate(&atk), -10);
    assert_eq!(GetBonusRateWithPassive(-10, Some(10)), -1);
    assert_eq!(GetPowerWithPassive(25, Some(10)), 27);
    assert_eq!(GetPowerWithPassive(-25, None), -25);
}

/// 设备按下沿和逻辑键松开沿分别消费各自历史。
#[test]
fn keyboard_edges() -> Result<()> {
    let mut keys = KeyboardState::default();
    keys.set_key(1, true);
    assert!(IsKeyDown(&keys, 1));
    keys.finish_frame();
    assert!(IsKey(&keys, 1) && !IsKeyDown(&keys, 1));
    let mut checker = CNCommandChecker::new([1]);
    checker.update(1, &[1].into())?;
    assert!(IsDownKey(&checker, 1, true));
    checker.update(2, &Default::default())?;
    assert!(IsKeyUp(&checker, 1));
    checker.update(3, &Default::default())?;
    assert!(!IsKeyUp(&checker, 1));
    Ok(())
}

/// 暂停不计入经过时间，回绕保留实例翻转并继续拒绝倒退时钟。
#[test]
fn animation_clock_and_instance_boxes() -> Result<()> {
    let mut frame: AnimationFrame = serde_json::from_value(serde_json::json!({
        "delay_ms":10,"loop_repetitions":0,"attack_boxes":[],"damage_boxes":[[1,2,3,4,5,6]]
    }))?;
    assert!(GetAttackBoundRect(&mut frame).is_none());
    AddAttackBox(&mut frame, [1; 6]);
    assert_eq!(GetAttackBoundRect(&mut frame).copied(), Some([1; 6]));
    assert_eq!(frame.attack_boxes, [[1; 6]]);
    ClearAttackBox(&mut frame);
    assert!(frame.attack_boxes.is_empty());
    assert_eq!(frame.damage_boxes.len(), 1);
    let mut a = CreateAnimation(
        Arc::new(AnimationClip {
            frames: vec![frame.clone(), frame],
            looping: false,
        }),
        10,
    )?;
    assert_eq!(GetAnimationFrameIndex(&a), None);
    assert_eq!(ProcAnimation(&mut a, 10)?, [0]);
    assert_eq!(GetFrameStartTime(&a, 1), 10);
    AnimationSetPause(&mut a, true, 12)?;
    AnimationProc(&mut a, 22)?;
    assert!(IsPause(&a));
    assert_eq!(GetCurrentTime(&a), 2);
    AnimationSetPause(&mut a, false, 22)?;
    assert_eq!(ProcAnimation(&mut a, 30)?, [1]);
    SetfRotateAngle(&mut a, 0.5);
    AddfRotateAngle(&mut a, -0.25);
    assert_eq!(GetAnifRotateAngle(&a), 0.25);
    a.set_flip_type(3);
    Rewind(&mut a, 40)?;
    assert!(ProcAnimation(&mut a, 39).is_err());
    assert_eq!(ProcAnimation(&mut a, 40)?, [0]);
    assert_eq!(a.current_flip_type(), Some(3));
    Ok(())
}

/// 三轴中心保留负数向零截断和单精度半宽，往复插值在端点回转。
#[test]
fn contact_and_motion() -> Result<()> {
    let bounds = CollisionBox::from_bounds([-6, 1, -7, 3, 2, 5]);
    assert_eq!(GetCenterXPos(&bounds), -4);
    assert_eq!(GetCenterZPos(&bounds), -4);
    assert_eq!(GetBoundingBoxXSize(&bounds), 3.);
    assert_eq!(GetDistancePos(i32::MAX, true, 1), i32::MIN);
    assert_eq!(GetShuttleValue(10, 30, 5, 5)?, 30);
    assert_eq!(GetShuttleValue(10, 30, 10, 5)?, 10);
    assert!(GetShuttleValue(10, 30, 1, 0).is_err());
    assert_eq!(GetDistanceObject([2, 3, -10], [5, 7, 100], true), 5);
    assert_eq!(GetDistance([0, 0], [0, 29], false), 100);
    assert_eq!(GetDistance([0, 0], [0, -29], false), 100);
    assert!(IsFixture(&[7, 24]));
    assert!(!IsFixture(&[7]));
    Ok(())
}

/// 边界无须消耗随机流，取值顺序及三角函数精度沿用调用者类型。
#[test]
fn math_stream_and_sign() {
    use super::math::*;
    assert_eq!(Abs(i32::MIN), i32::MIN);
    assert_eq!(GetAngleDistanceXPos(17, 0, 7, false), 10);
    assert_eq!(GetAngleDistanceXPos(17, 0, 7, true), 24);
    assert_eq!(SinTable(90), 1.);
    assert_eq!(getRandom(3, 3, || panic!()), 3);
    assert_eq!(getRandom(-2, 2, || 4), 2);
    assert_eq!(getRandomFloat(-3, 0, 1., || panic!()), 0.);
    assert_eq!(getRandomFloat(1, 4, 0.5, || 3), 0.5);
    assert_eq!(ToDegree(Atan2(1_f32, 0.)), 90.);
    assert_eq!(Cos(ToRadian(0_f64)), 1.);
}

/// 物理与魔法可以互换，其他攻击类型保持原值，属性数值和百分号独立保存。
#[test]
fn attack_change_and_ability() {
    let mut info = AttackInfo::default();
    for (before, after) in [(0, 1), (1, 0), (-1, -1), (2, 2)] {
        setAttackInfoType(&mut info, before);
        ChangeAttackTypeToOpposite(&mut info);
        assert_eq!(GetAttackType(&info), after);
    }
    let change = super::status::CreateChangeStatus(8, true, -40.);
    assert_eq!((change.kind, change.percent, change.value), (8, true, -40.));
    let mut values = [1.; 13];
    values[12] = 0.25;
    assert_eq!(super::stage::GetAbilityConvertRate(Some(&values), 12), 0.25);
    assert_eq!(super::stage::GetAbilityConvertRate(None, 12), 1.);
}

/// 受击短暂停顿继续计时。完全暂停冻结到恢复时，时钟倒退仍须报错。
#[test]
fn object_time_pause_boundaries() -> Result<()> {
    use crate::character::{regeneration::RegenerationClock, state::PauseKind};
    let mut clock = RegenerationClock::new(100);
    SetPause(&mut clock, PauseKind::Partial, 110)?;
    SetPause(&mut clock, PauseKind::Full, 120)?;
    assert_eq!(GetObjectWorldTime(&mut clock, 180)?, 20);
    SetPause(&mut clock, PauseKind::None, 200)?;
    assert_eq!(GetObjectWorldTime(&mut clock, 205)?, 25);
    assert!(GetObjectWorldTime(&mut clock, 204).is_err());
    Ok(())
}

/// [hit info] 两列独立继承武器默认值，显式零时长和倍率不可被下一次补值覆盖。
#[test]
fn hit_info_columns() {
    use crate::combat::hit_reaction::CharacterHitInfo;
    let mut info = AttackInfo::default();
    let weapon = CharacterHitInfo {
        attack_type: 0,
        blood: false,
        pause_ms: 70,
        scale: 0.75,
    };
    SetCurrentAttackeHitStunTime(&mut info, 0);
    weapon.install(&mut info);
    assert_eq!(info.hit_integer, 0);
    assert_eq!(GetAttackInfoHitDelayRateDamager(&info), 0.75);
    SetCurrentAttackeHitStunTime(&mut info, -1);
    SetAttackInfoHitDelayRateDamager(&mut info, 0.);
    weapon.install(&mut info);
    assert_eq!(info.hit_integer, 70);
    assert_eq!(GetAttackInfoHitDelayRateDamager(&info), 0.);
}

/// 设置运动速度仅覆盖选中轴第一组的两个端点，保留变速目标与共享声明。
#[test]
fn particle_speed_range() {
    let mut doc = dnf_pvf::particle::ParticleDocument::default();
    doc.axes[1].second = [30, 80];
    let source = Arc::new(doc);
    let mut instance = source.clone();
    super::particle::SetSpeedToMoveParticle(Arc::make_mut(&mut instance), 1, -21);
    assert_eq!(instance.axes[1].first, [-21, -21]);
    assert_eq!(instance.axes[1].second, [30, 80]);
    assert_eq!(source.axes[1].first, [0; 2]);
    assert_eq!(instance.axes[0].first, [0; 2]);
}

/// 弹跳与设置轴速度不同。只允许改动 09h 的起点和 +22，保留 Z 的另一速度端点和其余运动参数。
#[test]
fn particle_rebound_packet() -> anyhow::Result<()> {
    use crate::passive_object::moving::movement;
    use dnf_protocol::peer::SetParticlePacket;
    let mut doc = dnf_pvf::particle::ParticleDocument::default();
    doc.axes[0].first = [24, 56];
    doc.axes[2].first = [64, 82];
    doc.axes[2].second = [33, -45];
    let mut expected = movement(&doc, [112, -8, 1], false)?.raw_block();
    expected[0x22..0x26].copy_from_slice(&32i32.to_le_bytes());
    let position = super::particle::SetObjectBounding(&mut doc, [112, -8], 32);
    let bytes = movement(&doc, position, false)?.raw_block();
    assert_eq!(bytes, expected);
    let packet = SetParticlePacket {
        identity: [4, 17],
        motion: Some((bytes, 0)),
    };
    let message = packet.message();
    assert_eq!(
        (message.kind, message.opcode, message.body.len()),
        (2, 9, 4 + 1 + 103 + 4)
    );
    assert_eq!(SetParticlePacket::decode_body(&message.body)?, packet);
    Ok(())
}

/// 68CEC0 左右朝向均含左上、排除右下，目标平面距离相同则保留活动表首项。
#[test]
fn find_target_order_and_bounds() {
    let here = [100, 80, 25];
    let region = [10, 40, 5, 20];
    let targets = [
        (1, [110, 80, 21]),
        (2, [140, 80, 0]),
        (3, [110, 85, 0]),
        (4, [110, 75, 20]),
        (5, [60, 75, 20]),
        (6, [90, 80, 0]),
    ];
    assert_eq!(FindTarget(here, true, region, targets), Some(4));
    assert_eq!(FindTarget(here, false, region, targets), Some(5));
    let same = [(7, [115, 80, 20]), (8, [115, 80, 0])];
    assert_eq!(FindTarget(here, true, region, same), Some(7));
    assert_eq!(
        FindTarget(here, true, region, same.into_iter().rev()),
        Some(8)
    );
    assert_eq!(FindTarget(here, true, [10, 10, 5, 20], targets), None);
}

/// 单轴距离保持有符号 32 位回绕。另一个轴和离地高度不会进入计算。
#[test]
fn member_axis_distance() {
    struct Position([i32; 3]);
    impl ObjectPosition for Position {
        /// 单独构造极值，不借用角色浮点物理坐标。
        fn axis_position(&self, axis: usize) -> i32 {
            self.0[axis]
        }
    }
    let from = Position([i32::MAX, -6, 300]);
    let to = Position([i32::MIN, 11, -300]);
    assert_eq!(from.getXDistance(&to), 1);
    assert_eq!(to.getYDistance(&from), 17);
    assert_eq!(to.getXDistance(&Position([0; 3])), i32::MIN);
}
