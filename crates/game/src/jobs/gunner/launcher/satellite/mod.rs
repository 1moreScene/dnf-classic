//! 70B1DD、718FFF 和 723D02。狂暴者两项觉醒的状态入口、目标和物件所有权。
use crate::global::animation::AnimationProc;
use crate::global::object::{GetDirection, IsMyControlObject};
use crate::global::skill::{GetIntData, GetLevelData, GetPower, GetSkill, GetSkillLevel};
use crate::global::state::AddSetStatePacketActiveObject;
use crate::{animation::CNRDAnimation, jobs::player::PlayerCharacter};
use crate::{
    character::{
        StateRequestQueue,
        action_entry::ActionEntryRequest,
        actions::CommonActionControl,
        casting::Casting,
        equipment_effects::{AuraActor, AuraChanges, AuraSource, scan_due},
        movement::MovementDirection,
        player_skill_environment::PlayerSkillEnvironment,
        runtime::CharacterRuntime,
        skill_control::{PlayerSkillControl, PlayerSkillInput},
        skill_use::SkillUseOptions,
        state::{CastingPhase, CharacterState},
    },
    jobs::player::{EffectAnimation, PlayerEffects},
    passive_object::{
        EffectClip, ObjectDefinition, ObjectWorld,
        launcher_satellite::{CNSateLaserManager, Parameters, Resources},
    },
    skill::CNRDSkill,
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::{ObjectDirection, StationaryObjectPacket, passive_network};
use dnf_pvf::{Archive, equipment::ChangeStatus};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

pub(super) const LASER: i32 = 54;
pub(super) const RADAR: i32 = 65;
const MANAGER: u16 = 22211;

#[derive(Default)]
struct CNRadarStuckDown {
    last: Option<i32>,
    members: BTreeSet<[u16; 2]>,
    contacts: Vec<([u16; 2], bool)>,
    clocks: BTreeMap<[u16; 2], CNRDAnimation>,
    team: u16,
    reduction: f32,
}

pub(in crate::jobs) struct Satellite {
    cast: usize,
    definition: Arc<ObjectDefinition>,
    resources: Arc<Resources>,
    pending: Option<Parameters>,
    radar: CNRadarStuckDown,
    mark: EffectClip,
}

/// 723D5C…723E21 两段原始时间留给公共 4E8AED 按速度来源三换算。
fn arguments(s: &CNRDSkill, env: &mut PlayerSkillEnvironment) -> Vec<i32> {
    vec![
        0,
        0,
        LASER,
        GetIntData(s, 0, Some(env)),
        GetIntData(s, 1, Some(env)),
        1,
        3,
        3,
    ]
}

/// 723CE7 只在站立和奔跑时匹配；MP、物品、指令优惠和冷却交给公共使用路径。
pub(in crate::jobs) fn process(
    control: &CommonActionControl,
    input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
    queue: &mut StateRequestQueue,
) -> Result<bool> {
    if !matches!(
        control.state,
        CharacterState::Standing | CharacterState::Running
    ) || input.match_skill(LASER)?.is_none()
        || !input.use_skill(LASER, SkillUseOptions::STANDARD)?
    {
        return Ok(false);
    }
    let args = arguments(&input.skills.skills[&LASER], input.environment);
    Ok(AddSetStatePacketActiveObject(
        queue,
        CharacterState::Casting,
        args,
        1,
        true,
    ))
}

/// 两次 05 共享技能标识，后段不允许从另一项投掷切入。
pub(in crate::jobs) fn handles(r: &CharacterRuntime, e: &ActionEntryRequest) -> bool {
    e.state == CharacterState::Casting
        && (matches!(e.arguments.as_slice(), [0, 0, LASER, ..]) || e.arguments == [1] && casting(r))
}

/// +2CF8 为零才按普通技能号解释 +2CFC。
fn casting(r: &CharacterRuntime) -> bool {
    r.casting
        .is_some_and(|c| c.item_style == 0 && c.skill == LASER)
}

impl Satellite {
    /// 719021 的两层按首次装配顺序保存，武器切换不会丢失已创建的物件。
    pub(in crate::jobs) fn load(
        a: &Archive,
        r: &mut CharacterRuntime,
        effects: &mut PlayerEffects,
    ) -> Result<Self> {
        Casting::load_pair(a, r, 1)?;
        r.load_gunner_target_cursor(a)?;
        let cast = effects.animations.len();
        for path in [
            "character/gunner/effect/animation/satelaser/cast1.ani",
            "character/gunner/effect/animation/satelaser/cast2.ani",
        ] {
            effects.animations.push(EffectAnimation::cached(a, path, 1, r.resources.now_ms)?);
        }
        let definition = Arc::new(ObjectDefinition::load(a, MANAGER.into())?);
        let resources = Resources::load(a, &definition)?;
        Ok(Self {
            cast,
            definition,
            resources,
            pending: None,
            radar: Default::default(),
            mark: EffectClip::load(a, "character/gunner/effect/animation/radarstuckdown.ani")?,
        })
    }

    /// 70C423 在旧状态退出时撤层；准备期间未能出手时也要注销准星。
    pub(in crate::jobs) fn leave(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        releasing: bool,
    ) {
        if casting(r) {
            for f in &mut fx.animations[self.cast..self.cast + 2] {
                f.attached = false;
            }
            if !releasing {
                r.RemoveAimPointMark();
                self.pending = None;
            }
        }
    }

    /// 地图切换后失去旧对象的接收资格和扫描结果。
    pub(in crate::jobs) fn reset(&mut self, r: &mut CharacterRuntime) {
        r.drop_target_cursor();
        self.pending = None;
        self.radar = Default::default();
    }

    /// 7191D4 从准星或 APC 当前敌人取点，先取点再撤旧准星。
    pub(in crate::jobs) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        env: &mut PlayerSkillEnvironment,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        let s = GetSkill(&r.skills, LASER)
            .filter(|s| s.level > 0 && !r.hp.dead)
            .context("卫星射线不可用")?;
        ensure!(
            entry.arguments == [1] || entry.arguments == arguments(s, env),
            "卫星射线施法参数错误"
        );
        let phase = Casting::enter_with_rate(r, entry, 3, 1)?.phase;
        let layer = self.cast + phase.native_code() as usize;
        PlayerEffects::start(&mut fx.animations[layer..=layer], r, 1., 0, [0; 2])?;
        let apc = w
            .action_scene()
            .iter()
            .find(|c| c.kind == crate::action::Kind::Apc && c.network == r.network_identity);
        let [x, y, _] = r.position();
        if phase == CastingPhase::Preparing {
            self.pending = None;
            if IsMyControlObject(r) && apc.is_none() {
                let s = &r.skills.skills[&LASER];
                let [sx, sy] = [7, 8].map(|i| {
                    GetIntData(s, i, Some(env)).wrapping_mul(r.movement.animation_rate) / 1000
                });
                r.AddAimPointMark(x, y, sx, sy, 0)?;
            }
            r.resources.play("GN_SBEAM");
            r.resources.play("SATELLITE_CALL");
        } else {
            let p = Parameters::read(r, env)?;
            if !IsMyControlObject(r) {
                self.pending = Some(p);
                return Ok(());
            }
            let [x, y] = r.aim_point(w.action_scene(), apc, [x, y]);
            r.RemoveAimPointMark();
            self.spawn(r, w, p, [x, y, 0], None)?;
        }
        Ok(())
    }

    /// 本机和远端共用 4FA3A0 的入口；参数 L2 是寿命，方向四不采用施法者的朝向。
    fn spawn(
        &self,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        p: Parameters,
        position: [i32; 3],
        peer: Option<[u16; 2]>,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        let packet = StationaryObjectPacket {
            owner: r.network_identity,
            identity: peer.unwrap_or([u16::MAX; 2]),
            index: MANAGER,
            parameter: p.life,
            direction: ObjectDirection::Neutral,
            position: position.map(|n| n as i16),
            data: [],
        };
        crate::global::projectile::SendCreatePassiveObjectPacket(
            world,             self.definition.clone(),
            packet,
            p.encode(),
            now,
            peer.is_none(),
            |o, _| CNSateLaserManager::install(o, self.resources.clone(), &p, now),
        )?;
        Ok(())
    }

    /// 94500B 一次出手只接收一次 15；错误身份和附加参数不消耗本次资格。
    pub(in crate::jobs) fn receive(
        &mut self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        packet: StationaryObjectPacket<0>,
        data: &[u8],
        seat: u8,
    ) -> Result<bool> {
        let Some(p) = self.pending.as_ref() else {
            return Ok(false);
        };
        if IsMyControlObject(r)
            || packet.index != MANAGER
            || packet.owner.is_none()
            || packet.owner != r.network_identity
            || packet.direction != ObjectDirection::Neutral
            || packet.parameter != p.life
            || packet.position[2] != 0
            || packet.identity[0] != passive_network(seat)
            || packet.identity[1] == u16::MAX
            || w.instances
                .iter()
                .any(|o| o.network_identity() == Some(packet.identity))
            || data != p.encode()
        {
            return Ok(false);
        }
        self.spawn(
            r,
            w,
            *p,
            packet.position.map(i32::from),
            Some(packet.identity),
        )?;
        self.pending = None;
        Ok(true)
    }

    /// 577F10、5D3E40 对前方矩形取闭区间；5D4090 在受体的回避率上按原单位写入。
    pub(in crate::jobs) fn scan(
        &mut self,
        r: &CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        now: i32,
        owner: AuraActor,
        actors: &[AuraActor],
        changes: &mut AuraChanges,
    ) {
        let Some(s) =
            GetSkill(&r.skills, RADAR).filter(|s| s.level > 0 && !owner.excluded && !r.hp.dead)
        else {
            self.radar = Default::default();
            return;
        };
        let radar = &mut self.radar;
        let source = AuraSource {
            actor: owner.identity,
            object: None,
        };
        let scanned = scan_due(&mut radar.last, now, 250);
        if scanned {
            let old = std::mem::take(&mut radar.members);
            let [near, far, width, rate] =
                [1, 2, 3, 0].map(|i| GetLevelData(s, i, s.level, Some(env)));
            radar.reduction = -(rate as f32) * 0.1;
            let right = GetDirection(&r.resources) == MovementDirection::Right;
            for &target in actors {
                let dx = target.position[0] - owner.position[0];
                let dy = target.position[1] - owner.position[1];
                if (near..=far).contains(&(if right { dx } else { -dx }))
                    && dy.abs() <= width / 2
                    && changes.enemy(owner, target)
                {
                    radar.members.insert(target.identity);
                }
            }
            for &id in old.difference(&radar.members) {
                changes.leave(source, id, 0x1f);
            }
        }
        // 5D406B 以已安装的值比较 +18；5D40DE 在写入受体时才乘 10。
        changes.maintain_single_field(
            source,
            0x1f,
            &radar.members,
            scanned,
            ChangeStatus::from_parts("stuck resistance", false, false, radar.reduction * 10.),
            |old| old <= radar.reduction,
        );

        // 7053F6 每次显示重新检查前方距离，独立于 578430 光环的扫描计时。
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        let distance = GetIntData(s, 0, Some(env));
        radar.team = owner.team;
        radar.contacts.clear();
        for &target in actors {
            let dx = target.position[0] - owner.position[0];
            let label = (0..=distance).contains(&(if right { dx } else { -dx }));
            if (label || radar.members.contains(&target.identity)) && changes.enemy(owner, target) {
                radar.contacts.push((target.identity, label));
            }
        }
    }
}

impl Satellite {
    /// 5B440C 的每个受体各有一份播放时钟；重复扫描保留旧时刻，退出时撤销。
    pub(in crate::jobs) fn advance_marks(&mut self, now: i32) -> Result<()> {
        let radar = &mut self.radar;
        radar.clocks.retain(|id, _| radar.members.contains(id));
        for &id in &radar.members {
            match radar.clocks.entry(id) {
                std::collections::btree_map::Entry::Vacant(e) => {
                    e.insert(self.mark.start(now)?);
                }
                std::collections::btree_map::Entry::Occupied(mut e) => {
                    AnimationProc(e.get_mut(), now)?
                }
            }
        }
        Ok(())
    }
}

/// 显示名和头顶 ANI 按不同条件独立提交，受体坐标由绘制时的活动对象解析。
pub struct RadarContact<'a> {
    pub id: [u16; 2],
    pub label: bool,
    pub affected: bool,
    pub mark: Option<(&'static str, &'a CNRDAnimation)>,
}

impl super::Actions {
    /// 死亡或降级仍要让卫星雷达清空上一次的受体列表。
    pub(in crate::jobs) fn advance_auras(&mut self,r:&CharacterRuntime,env:&mut PlayerSkillEnvironment,
        now:i32,owner:AuraActor,actors:&[AuraActor],changes:&mut AuraChanges) {
        if let Some(s)=&mut self.satellite {
            s.scan(r,env,now,owner,actors,changes);
        }
    }

    /// 光环预筛与绘制共用已装载且有等级的雷达。死亡、阵营与目标资格仍由各自的消费者判定。
    pub(in crate::jobs) fn active_radar(
        &self,
        skills: &crate::skill::SkillCollection,
    ) -> Option<&Satellite> {
        self.satellite.as_ref().filter(|_| GetSkillLevel(skills, RADAR) > 0)
    }
}

impl PlayerCharacter {
    /// 5B2129 比较本地玩家和附加来源的队伍，敌方不显示本队的锁定动画。
    pub fn radar_contacts(&self, local_team: u16) -> impl Iterator<Item = RadarContact<'_>> {
        self.gunner_actions
            .active_radar(&self.runtime.skills)
            .filter(|s| s.radar.team == local_team && !self.runtime.hp.dead)
            .into_iter()
            .flat_map(|s| {
                s.radar.contacts.iter().map(move |&(id, label)| {
                    let affected = s.radar.members.contains(&id);
                    RadarContact {
                        id,
                        label,
                        affected,
                        mark: s
                            .radar
                            .clocks
                            .get(&id)
                            .filter(|_| affected)
                            .map(|clock| (s.mark.path, clock)),
                    }
                })
            })
    }
}

impl Parameters {
    /// 7191D9…719339 出手时读取已应用场景、装备与潜能爆发修正的数值。
    fn read(r: &CharacterRuntime, env: &mut PlayerSkillEnvironment) -> Result<Self> {
        let s = &r.skills.skills[&LASER];
        let [initial, sustained] =
            [0, 1].map(|i| super::launcher::power(r, GetPower(s, i, Some(env))));
        let [interval, count, warning, sx, sy] =
            [2, 3, 4, 5, 6].map(|i| GetIntData(s, i, Some(env)));
        let life = GetLevelData(s, 2, s.level, Some(env));
        ensure!(
            life > 0 && interval > 0 && count > 0 && warning > 0,
            "卫星射线时间或数量无效"
        );
        Ok(Self {
            life,
            initial,
            sustained,
            interval: interval.try_into()?,
            count: count.try_into()?,
            warning: warning.try_into()?,
            speed: [sx.try_into()?, sy.try_into()?],
            accuracy: super::launcher::accuracy(r),
            shake: s.shake_screen(-1),
        })
    }
}

#[cfg(test)]
#[path = "satellite_test.rs"]
mod tests;
