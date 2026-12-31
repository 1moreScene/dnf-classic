//! D5D154 CNEnergyBall 和 D5D4EC CNThrowSand 的数据、碰撞、运动及销毁回调。
/// 64EA69 念气波、接触爆炸和蓄念炮沿用各自动作。
pub(super) const ENERGY_FLYING: u8 = crate::passive_object::state::FIRST_CUSTOM;
const ENERGY_BURST: u8 = 3;
const ENERGY_CHARGED: u8 = 4;

use crate::global::animation::{
    GetAniFrameNumber, GetAnimationFrameIndex, GetFrameStartTime, IsEnd,
    SetAnimationCurrentTimeByFrame, SetfRotateAngle,
};
use crate::global::attack::{SetCurrentAttackBonusRate, SetCurrentAttackPower};
use crate::global::skill::{GetAttackBonusRate, GetLevelData, GetPower};
use super::*;
use crate::interval_timer::IntervalTimer;
use crate::{
    attack::AttackActiveStatus,
    character::active_status::ActiveStatus,
    skill::{CNRDSkill, SkillModifierChain},
};
use factory::Class;

/// 653720 和 64F3B0 将不同 OBJ 的结果交回同一批技能。各 OBJ 自身仍保留独立的碰撞历史。
#[derive(Clone, Default)]
pub(crate) struct HitGroup(Arc<std::sync::Mutex<GroupState>>);

#[derive(Default)]
struct GroupState {
    targets: std::collections::BTreeMap<Identity, (i32, i32)>,
    limit: Option<i32>,
    initial: Option<AttackActiveStatus>,
}

/// 6F8A1A 清理角色持有的 +38D8。只观察一份共享表，不延长最后一枚爆炸的寿命。
#[derive(Default)]
pub(super) struct OwnerHitTable(std::sync::Weak<std::sync::Mutex<GroupState>>);

impl OwnerHitTable {
    /// 目标离场只移除该项。范围和最后一个持有表的物件均已注销时解除观察。
    pub(super) fn retire(&mut self, old: &[Candidate], next: &[Candidate]) {
        if let Some(group) = self.0.upgrade() {
            group
                .lock()
                .unwrap()
                .targets
                .retain(|&id, _| !additional::target_departed(old, next, id));
        } else {
            self.0 = Default::default();
        }
    }
}

impl HitGroup {
    /// 6F89A0 将受体注销通知送到角色。原表在引爆时重置，后续子物件共享这次登记。
    pub(crate) fn observe_departures(&self, world: &mut ObjectWorld) {
        world.owner_hit_table = OwnerHitTable(Arc::downgrade(&self.0));
    }

    /// 6F1C48 在引爆开始时创建空表，命中上限按受击者分别统计。
    pub(crate) fn limited(limit: i32) -> Self {
        Self(Arc::new(std::sync::Mutex::new(GroupState {
            limit: Some(limit),
            ..Default::default()
        })))
    }

    /// 6DEAA0 记录首个投掷物编号，状态结束后飞行中的物体不能追加眩晕。
    pub(crate) fn initial(status: AttackActiveStatus) -> Self {
        Self(Arc::new(std::sync::Mutex::new(GroupState {
            initial: Some(status),
            ..Default::default()
        })))
    }

    /// 6ECD9C 将目标表交还角色，销毁或切房时可直接丢弃。
    pub(crate) fn finish(&self) -> Vec<(Identity, i32)> {
        let mut state = self.0.lock().unwrap();
        state.initial = None;
        std::mem::take(&mut state.targets)
            .into_iter()
            .map(|(target, (_, kind))| (target, kind))
            .collect()
    }

    /// 653720 和 697180 按目标限制伤害。13h 仍须分派，+268 单独计次。
    pub(super) fn at_damage_limit(&self, id: Identity) -> bool {
        let state = self.0.lock().unwrap();
        state
            .limit
            .is_some_and(|n| state.targets.get(&id).is_some_and(|&(count, _)| count >= n))
    }
}

impl PassiveObject {
    /// 缩放和替换主体动作后才绑定本次施放的结果表。
    pub(crate) fn bind_group(&mut self, group: &HitGroup) {
        self.additional.fighter_hits = Some(group.clone());
    }

    /// 653780 在 13 通知被接受后累计。64F3B0 对 STUCK 不添加控制状态。
    pub(crate) fn record_group_hit(
        &mut self,
        id: Identity,
        stuck: bool,
    ) -> Option<AttackActiveStatus> {
        if !stuck {
            self.fluore_success(id);
        }
        let group = self.additional.fighter_hits.as_ref()?;
        let mut state = group.0.lock().unwrap();
        if state.limit.is_none() && (stuck || state.initial.is_none()) {
            return None;
        }
        let hit = state.targets.entry(id).or_insert((0, self.level));
        hit.0 += 1;
        // 64F4B2 每次命中都请求 +428，去重只影响收招表。
        state.initial.clone()
    }
}

pub(super) struct EnergyField {
    hits: IntervalTimer,
    status: AttackActiveStatus,
    shaken: bool,
}

pub(super) struct EnergyBall {
    burst: AttachedClip,
    attack: AttackInfo,
    charged: AttachedClip,
    charged_attack: AttackInfo,
    hit: EffectClip,
}

impl EnergyBall {
    /// 64E432 使用原 OBJ 的额外动作及额外 ATK 的第零项，不替换飞行段基础攻击。
    pub(super) fn load(a: &Archive, owner: &str, d: &PassiveObjectDocument) -> Result<Box<Self>> {
        let burst = AttachedClip::load(
            a,
            owner,
            d.motions.first().context("missing EnergyBall animation")?,
            0,
            0,
        )?;
        let attack = ResourceCheck::default()
            .attack(
                a,
                &relative(owner, d.attacks.first().context("missing EnergyBall ATK")?)?,
            )?
            .context("invalid EnergyBall attack")?;
        let charged = AttachedClip::load(
            a,
            owner,
            d.motions
                .get(1)
                .context("missing charged EnergyBall animation")?,
            0,
            0,
        )?;
        let charged_attack = ResourceCheck::default()
            .attack(
                a,
                &relative(
                    owner,
                    d.attacks.get(1).context("missing charged EnergyBall ATK")?,
                )?,
            )?
            .context("invalid charged EnergyBall attack")?;
        let hit = EffectClip::load(
            a,
            "passiveobject/character/fighter/animation/energyballchargehit.ani",
        )?;
        Ok(Box::new(Self {
            burst,
            attack,
            charged,
            charged_attack,
            hit,
        }))
    }
}

pub(super) struct EnergyParameters {
    pub(super) amount: u8,
    pub(super) scale: f32,
    fixed: f32,
    status: AttackActiveStatus,
}
impl EnergyParameters {
    /// 64E5F0 的附加数据按 BYTE、WORD、float、WORD、两个 DWORD 和 float 排列。
    pub(super) fn read(r: &mut dnf_protocol::Reader<'_>) -> Result<Box<Self>> {
        let amount = r.u8()?;
        ensure!(amount <= 100, "invalid EnergyBall charge");
        let scale = f32::from(r.u16()?) * 0.01;
        let probability = f32::from_bits(r.u32()?);
        let level = i32::from(r.u16()?);
        let duration = r.u32()? as i32;
        let parameters = vec![r.u32()? as i32];
        let fixed = f32::from_bits(r.u32()?);
        ensure!(
            probability.is_finite() && fixed.is_finite(),
            "invalid EnergyBall arguments"
        );
        Ok(Box::new(Self {
            amount,
            scale,
            fixed,
            status: AttackActiveStatus {
                status: ActiveStatus::Lightning as i32,
                probability,
                level,
                duration,
                parameters,
            },
        }))
    }
}

impl ObjectDefinition {
    /// 64EF45 和 6500C0 按 OBJ 扩展动作下标缓存 ANI，主体和附层使用同一资源解析器。
    pub(crate) fn fighter_motion(
        &self,
        a: &Archive,
        index: usize,
        layer: i32,
    ) -> Result<AttachedClip> {
        AttachedClip::load(
            a,
            &self.owner,
            self.document
                .motions
                .get(index)
                .context("missing Fighter OBJ motion")?,
            0,
            layer,
        )
    }
    /// 656DB0..6570AD 的原第一槽是失明，两项附加值沿用 ATK 数据声明的次序。
    pub(crate) fn sand_attack(
        &self,
        skill: &CNRDSkill,
        modifier: &mut SkillModifierChain,
    ) -> Result<AttackInfo> {
        let mut attack = self.attack.clone().context("missing ThrowSand ATK")?;
        let rank = skill.level;
        let status = &mut attack.active_status[0];
        ensure!(
            status.status == ActiveStatus::Blind as i32,
            "invalid ThrowSand status"
        );
        status.probability =
            (f64::from(GetLevelData(skill, 0, rank, Some(modifier))) * f64::from(0.1f32)) as f32;
        status.level = GetLevelData(skill, 1, rank, Some(modifier));
        status.duration = GetLevelData(skill, 3, rank, Some(modifier));
        status.parameters = vec![
            GetLevelData(skill, 4, rank, Some(modifier)),
            GetLevelData(skill, 5, rank, Some(modifier)),
        ];
        let percent = GetAttackBonusRate(skill, 2, Some(modifier));
        SetCurrentAttackBonusRate(&mut attack, percent.wrapping_sub(100));
        SetCurrentAttackPower(
            &mut attack,
            crate::skill::normalized_power(percent, GetPower(skill, 6, Some(modifier)))
                .context("invalid ThrowSand damage divisor")? as f32,
        );
        Ok(attack)
    }
}

impl PassiveObject {
    /// 64ECC0 读取附加块，64EE8C 按第 2 到第 13 帧间的时长配置 B2FA40。
    pub(crate) fn install_energy_field(&mut self, data: &[u8], count: i32) -> Result<()> {
        ensure!(count > 0, "invalid EnergyField attack count");
        let clock = self
            .animation
            .as_ref()
            .context("missing EnergyField motion")?;
        let start = GetFrameStartTime(clock, 2);
        let mut hits = IntervalTimer::new(
            (GetFrameStartTime(clock, 13) - start) / count,
            count - 1,
            false,
            false,
        );
        hits.resetInstant(start);
        let mut reader = dnf_protocol::Reader::new(data);
        let probability = f32::from_bits(reader.u32()?);
        let _level = reader.u16()?;
        let duration = i32::from(reader.u16()?);
        let value = i32::from(reader.u16()?);
        self.additional.field = Some(Box::new(EnergyField {
            hits,
            shaken: false,
            status: AttackActiveStatus {
                status: ActiveStatus::Lightning as i32,
                probability,
                level: value,
                duration,
                parameters: vec![value],
            },
        }));
        Ok(())
    }

    /// 5F2CCD 写入 +7C8 的音效由首次更新播放。64F050 在动作推进后检查末击与震动。
    pub(super) fn advance_energy_field(
        &mut self,
        now: i32,
        finished: bool,
        frame: Option<usize>,
    ) -> Result<()> {
        if !self.class_emitted {
            self.class_emitted = true;
            self.class_sound("ENERGY_EXPLOTION");
        }
        if let Some(f) = &mut self.additional.field {
            if f.hits.isOnEvent(self.motion.elapsed_ms(now)) {
                self.history.reset_for_attack();
                if f.hits.count() == f.hits.getEventMaxCount()
                    && let Some(attack) = &mut self.attack
                {
                    attack.active_status[0] = f.status.clone();
                }
            }
            if !f.shaken && frame.is_some_and(|n| n >= 10) {
                f.shaken = true;
                self.outputs.push((
                    self.id,
                    self.position(),
                    self.motion.right,
                    Command::Shake([5, 200]),
                ));
            }
        }
        if finished && self.native_controls() {
            self.destroy()?;
        }
        Ok(())
    }
    /// 雷龙出海的龙头转向状态号，参数为新的朝向。
    const DRAGON_TURN: u8 = 2;

    /// 64F850 仅认领龙头状态二，其他状态仍可交给 4AA9E0 的通用入口。
    pub(crate) fn accepts_dragon_turn(&self, state: u8, args: &[i32]) -> Option<bool> {
        (self.definition.index == 21041 && state == Self::DRAGON_TURN)
            .then_some(matches!(args, [0..=9]))
    }
    /// 6508B3 发送龙头自身身份，身体、尾部沿相同历史轨迹运动。
    pub(crate) fn dragon_turn(&mut self, heading: u8) -> Result<()> {
        if self.native_controls() {
            if let Some([network_id, object_id]) = self.peer_id {
                self.messages.push(
                    dnf_protocol::peer::ObjectMessage::State(SetStatePacket {
                        network_id,
                        object_id,
                        state: Self::DRAGON_TURN,
                        arguments: vec![i32::from(heading)],
                    })
                    .message()?,
                );
            }
        } else {
            self.additional.dragon_heading = Some(heading);
        }
        Ok(())
    }
    /// 取出已校验的对端转向，远端从不读取本地控制器。
    pub(crate) fn take_dragon_turn(&mut self) -> Option<u8> {
        self.additional.dragon_heading.take()
    }
    /// 650191、6501D9 和 650249 随机起帧、附层及每帧的四分之一圈旋转。
    pub(crate) fn dragon_thunder(
        &mut self,
        layers: &[AttachedClip],
        now: i32,
        quality: usize,
    ) -> Result<Vec<f32>> {
        if let Some(a) = &mut self.animation {
            let frame = self.random.next_value() as usize % GetAniFrameNumber(a);
            SetAnimationCurrentTimeByFrame(a, frame as i32, now)?;
        }
        if quality == 0 {
            return Ok(Vec::new());
        }
        let index = self.random.next_value() as usize % layers.len();
        let mut clip = layers[index].start(now, 0.)?;
        let rotations: Vec<_> = (0..GetAniFrameNumber(&clip.clock))
            .map(|_| [1.57, 3.14, 4.71, 6.28][(self.random.next_value() % 4) as usize])
            .collect();
        if let Some(&v) = rotations.first() {
            SetfRotateAngle(&mut clip.clock, v);
        }
        self.attached.push(clip);
        Ok(rotations)
    }

    /// 650030 通过 +FC 换龙头或龙尾当前动作，之后按当前技能倍率重设碰撞框。
    pub(crate) fn fighter_heading(&mut self, clip: &AttachedClip, now: i32) -> Result<()> {
        if self.motion_path.as_deref() == Some(&clip.path) {
            return Ok(());
        }
        self.install_motion(clip.path.clone(), Some(clip.clip.clone()), now)?;
        self.scale_motion(self.body_scale())
    }
    /// 64E3CC 和 64EA06 在接收完整附加数据后选择动作，只有满蓄使用贯穿命中和扩展攻击一。
    pub(super) fn start_charged_ball(&mut self, data: &EnergyParameters) -> Result<()> {
        let definition = self.definition.clone();
        let Class::CNEnergyBall(template) = &definition.class else {
            anyhow::bail!("invalid charged EnergyBall class")
        };
        let mut atk = template.charged_attack.clone();
        SetCurrentAttackBonusRate(&mut atk, self.level);
        SetCurrentAttackPower(&mut atk, data.fixed * self.fixed_damage_scale);
        if let Some(slot) = atk.first_empty_status() {
            *slot = data.status.clone();
        }
        self.attack = Some(atk);
        self.received_state = Some(ENERGY_CHARGED);
        self.piercing_power = Some(100);
        self.install_motion(
            template.charged.path.clone(),
            Some(template.charged.clip.clone()),
            self.motion.spawn.at,
        )
    }

    /// 64EA69..64EB00 仅由原控制者把真实接触框的中点写入状态三。STUCK 不进此回调。
    pub(super) fn energy_contact(
        &mut self,
        contact: crate::collision::CollisionBox,
        target_y: i32,
        now: i32,
    ) -> Result<()> {
        if self.received_state == Some(ENERGY_CHARGED)
            && let Class::CNEnergyBall(template) = &self.definition.class
        {
            let [x, _, z] = contact.center();
            let mut hit = template
                .hit
                .CreateDrawOnlyObject(now, [x, target_y, z], self.motion.right)?;
            SetfRotateAngle(
                &mut hit.animation,
                crate::random::interpolate_range(
                    -0.8,
                    0.8,
                    (self.random.next_value() % 100) as i32,
                    100,
                ) as f32,
            );
            self.contact_effects.push(hit);
            return Ok(());
        }
        if self.received_state != Some(ENERGY_FLYING) || !self.native_controls() {
            return Ok(());
        }
        let point = contact.center();
        if let Some([network_id, object_id]) = self.peer_id {
            self.messages.push(
                dnf_protocol::peer::ObjectMessage::State(SetStatePacket {
                    network_id,
                    object_id,
                    state: ENERGY_BURST,
                    arguments: point.to_vec(),
                })
                .message()?,
            );
        }
        self.energy_burst(point, now)
    }

    /// 只接受从飞行状态切换一次，状态参数必须是原三维坐标。
    pub(crate) fn accepts_energy_burst(&self, state: u8, args: &[i32]) -> bool {
        matches!(self.definition.class, Class::CNEnergyBall(_))
            && self.received_state == Some(ENERGY_FLYING)
            && state == ENERGY_BURST
            && args.len() == 3
    }

    /// 64E432..64E490 仍使用同一对象。停止 PTL 后更换碰撞和 ANI，重新登记命中历史。
    pub(super) fn energy_burst(&mut self, point: [i32; 3], now: i32) -> Result<()> {
        let definition = self.definition.clone();
        let Class::CNEnergyBall(ref template) = definition.class else {
            anyhow::bail!("unexpected EnergyBall transition")
        };
        let mut attack = template.attack.clone();
        SetCurrentAttackBonusRate(&mut attack, self.level);
        if let Some(data) = &self.additional.energy {
            SetCurrentAttackPower(&mut attack, data.fixed * self.fixed_damage_scale);
            if let Some(slot) = attack.first_empty_status() {
                *slot = data.status.clone();
            }
        }
        self.awaiting_removal = false;
        self.particle = None;
        self.motion.position = point.map(|n| n as f32);
        self.motion.velocity = [0.; 3];
        self.attack = Some(attack);
        self.history.reset_for_attack();
        self.received_state = Some(ENERGY_BURST);
        self.install_motion(
            template.burst.path.clone(),
            Some(template.burst.clip.clone()),
            now,
        )?;
        let scale = self.body_scale();
        if scale != 1.
            && let Some(clock) = &mut self.animation
        {
            Arc::make_mut(&mut clock.clip).scale_boxes(scale);
        }
        Ok(())
    }

    /// 656C60..656D70 两个场景粒子组只发射一次；64E2A0 仅在念气波爆炸动画结束后注销。
    pub(super) fn advance_fighter_projectile(&mut self, finished: bool, now: i32) -> Result<()> {
        if self.received_state == Some(ENERGY_CHARGED)
            && !self.class_emitted
            && let Some(clock) = &mut self.animation
            && let Some(life) = self.particle.as_ref().and_then(|p| p.life)
        {
            // 64E2EB 只在最后一段寿命进入第十帧，飞行中重复第 4..9 帧。
            if life - self.motion.elapsed_ms(now)
                <= clock.clip.duration_ms() - GetFrameStartTime(clock, 10)
            {
                SetAnimationCurrentTimeByFrame(clock, 10, now)?;
                self.class_emitted = true;
            } else if IsEnd(clock) || GetAnimationFrameIndex(clock).is_some_and(|f| f >= 10) {
                SetAnimationCurrentTimeByFrame(clock, 4, now)?;
            }
        }
        if matches!(self.definition.class, Class::CNThrowSand) && !self.class_emitted {
            self.class_emitted = true;
            for path in [
                "passiveobject/character/fighter/particle/throwsandparticle1.ptl",
                "passiveobject/character/fighter/particle/throwsandparticle2.ptl",
            ] {
                self.outputs.push((
                    self.id,
                    self.position(),
                    self.motion.right,
                    Command::ParticleAt(path.into()),
                ));
            }
        }
        if finished
            && self.native_controls()
            && (self.received_state == Some(ENERGY_BURST)
                || matches!(self.definition.class, Class::CNThrowSand))
        {
            self.destroy()?;
        }
        Ok(())
    }
}
