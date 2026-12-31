//! 物品投掷的准备、频道回执和物件加成。技能投掷与放置式物品沿用原来的准入条件。
use crate::jobs::constants::job;
use crate::character::state::CastingStyle;
use crate::jobs::constants::common::{CANCEL_THROW, THROW_MASTERY};

use super::*;
use crate::global::{
    attack::GetCurrentAttackBonusRate, object::GetCastSpeed, skill::GetAttackBonusRate,
};
use crate::{
    character::skill_use::{SkillUseOptions, SkillUseState},
    passive_object::ObjectWorld,
};
use dnf_protocol::avatar::Cell;
use dnf_pvf::equipment::ThrowItem;

#[derive(Default)]
pub(crate) struct Throw {
    pub(crate) preparing_item: Option<Cell>,
    /// 4E8D69 限制未决次数。4891BE 的类型 8 只在频道收到结果后依次出队。
    pub(super) throw_limit: usize,
    pub(super) pending_throws: std::collections::VecDeque<(Cell, i32)>,
    pub(crate) released_item: Option<ThrowItem>,
    pub(crate) mastery_target: Option<[u16; 2]>,
}
impl Throw {
    /// 离房先解除动作和 15h/11h 的许可，不提前核销背包回复。
    pub(crate) fn cancel(&mut self) {
        self.preparing_item = None;
        self.released_item = None;
        self.mastery_target = None;
    }

    /// 角色正式离开房间才清空本房间待确认的频道指令。
    pub(super) fn leave_room(&mut self) {
        self.cancel();
        self.pending_throws.clear();
    }
}
/// 58B5DD…58B766 两次进入都重新取速。默认 +4C8(3) 扣除武器攻速，STK 第五项为一才走 4C9520 施放速度。
pub(super) fn request_throw(r: &mut CharacterRuntime, cell: Cell, item: &ThrowItem) -> bool {
    let [_, _, prepare, release, casting, percent] = item.values;
    let stats = &r.resources.attributes;
    let speed = if casting == 1 {
        GetCastSpeed(stats)
    } else {
        stats.jump_attack_speed
    };
    let rate = speed.wrapping_mul(percent) / 100;
    let args = crate::character::casting::Casting::item_arguments(
        item.style, cell.id, prepare, release, rate,
    );
    if rate <= 0
        || !AddSetStatePacketActiveObject(&mut r.queue, CharacterState::Casting, args, 0, true)
    {
        return false;
    }
    r.common_skills.throwing.preparing_item = Some(cell);
    r.common_skills.throwing.throw_limit =
        1 + usize::from(GetState(&r.action) == CharacterState::Casting);
    true
}

/// 944F0D 用本地 STK 校验编号、等级、轨迹和所属者后才实例化。
pub(super) fn receive_throw(
    r: &mut CharacterRuntime,
    objects: &mut ObjectWorld,
    pvf: &Archive,
    body: &[u8],
    seat: u8,
    now: i32,
) -> Result<bool> {
    use dnf_protocol::peer::{
        ParticleMovement, PassiveObjectPacket, StationaryObjectPacket, passive_network,
    };
    let Some(item) = &r.common_skills.throwing.released_item else {
        return Ok(false);
    };
    let owner = r.network_identity.context("missing throw owner")?;
    let [index, level, ..] = item.values;
    let valid = |id: [u16; 2], n: u16, l: i32| {
        id[0] == passive_network(seat) && index == i32::from(n) && l == level
    };
    let target = if item.particle.is_empty() {
        let Ok(p) = StationaryObjectPacket::<0>::decode_body(body) else {
            return Ok(false);
        };
        if p.owner != Some(owner)
            || !p.direction.horizontal()
            || !valid(p.identity, p.index, p.parameter)
            || objects
                .instances
                .iter()
                .any(|o| o.local_identity() == p.identity)
        {
            return Ok(false);
        }
        objects.create_stationary(
            crate::passive_object::ObjectDefinition::load(pvf, index.try_into()?)?.into(),
            p.position.map(i32::from),
            p.direction.initial_right(),
            level,
            now,
            (p.identity[0], Some(p.identity[1])),
        )?;
        p.identity
    } else {
        let Ok(p) = PassiveObjectPacket::<ParticleMovement>::decode_particle(body) else {
            return Ok(false);
        };
        if p.owner != owner
            || !p.data.is_empty()
            || p.secondary != [u16::MAX, 0]
            || !valid(p.identity, p.index, p.parameter)
            || !objects.accept_moving(
                pvf,
                &p,
                &item.particle,
                Some(crate::action::Key::Character(owner)),
                now,
            )?
        {
            return Ok(false);
        }
        p.identity
    };
    r.common_skills.throwing.mastery_target = (CastingStyle::from_native(item.style) != CastingStyle::Normal).then_some(target);
    r.common_skills.throwing.released_item = None;
    Ok(true)
}

impl CharacterRuntime {
    /// 4DC7D0 的状态门。普攻中必须同时开放取消且持有 171。
    pub fn can_throw_item(&self) -> bool {
        let r = self;
        matches!(
            GetState(&r.action),
            CharacterState::Standing | CharacterState::Running
        ) || (GetState(&r.action) == CharacterState::NormalAttack
            && r.common_skills.cancel_requested
            && GetSkillLevel(&r.skills, CANCEL_THROW) > 0)
    }
}
/// 4E238A..4E23F6 对本次生成的实例使用投掷精通，远端只核对等级列，不再扣费。
pub(super) fn throw_mastery(
    r: &CharacterRuntime,
    usage: &mut SkillUseState,
    env: &mut PlayerSkillEnvironment,
    objects: &mut ObjectWorld,
    identity: [u16; 2],
    received: Option<i16>,
) -> Result<Option<dnf_protocol::peer::ThrowMasteryPacket>> {
    let Some(attack) = objects
        .instances
        .iter_mut()
        .find(|o| o.local_identity() == identity && !o.dead)
        .and_then(|o| o.attack.as_mut())
    else {
        return Ok(None);
    };
    let Some(skill) = GetSkill(&r.skills, THROW_MASTERY).filter(|s| s.level > 0) else {
        return Ok(None);
    };
    if received.is_none()
        && !usage.try_use_skill(THROW_MASTERY, Some(skill), SkillUseOptions::STANDARD, env)?
    {
        return Ok(None);
    }
    let bonus = GetAttackBonusRate(skill, 0, None) as i16;
    if received.is_some_and(|v| v != bonus) {
        return Ok(None);
    }
    attack.damage_bonus = GetCurrentAttackBonusRate(attack).wrapping_add(i32::from(bonus));
    Ok(Some(dnf_protocol::peer::ThrowMasteryPacket {
        identity,
        bonus,
    }))
}

/// 784317、6DD00A、707E66、735D85、75D898 依次写 +2D40、+2D44、+2D48。
pub(crate) fn throw_origin(job: i32) -> (i32, i32, usize) {
    match job {
        job::FIGHTER => (65, 50, 1),
        job::GUNNER => (44, 65, 2),
        job::AT_GUNNER => (60, 50, 2),
        job::MAGE | job::PRIEST => (43, 60, 1),
        _ => (44, 65, 1),
    }
}

impl PlayerCharacter {
    /// 58B66A 请求准备动作。缺失 OBJ 或 PTL 的物品不扣库存。
    pub fn prepare_throw(
        &mut self,
        pvf: &Archive,
        cell: dnf_protocol::avatar::Cell,
        item: &dnf_pvf::equipment::ThrowItem,
    ) -> Result<bool> {
        if !self.can_throw_item()
            || !IsMyControlObject(&self.runtime)
            || self.runtime.hp.dead
            || self.runtime.common_skills.throwing.preparing_item.is_some()
            || self.throw_pending()
        {
            return Ok(false);
        }
        let index = item.values[0];
        if index != 0
            && crate::passive_object::ObjectDefinition::load(pvf, index.try_into()?).is_err()
            || (!item.particle.is_empty()
                && crate::passive_object::load_motion(pvf, &item.particle).is_err())
        {
            return Ok(false);
        }
        if !throwing::request_throw(&mut self.runtime, cell, item) {
            return Ok(false);
        }
        if let Some(f) = self.profession.fighter_mut() {
            f.double_throw.prepare(&self.runtime, cell.id, item);
        }
        Ok(true)
    }

    /// 频道拒绝首投后该次动作没有交付物品，清掉与本次确认关联的复投。
    fn reject_throw(&mut self, id: u32) {
        if let Some(f) = self.profession.fighter_mut() {
            f.double_throw.reject(id);
        }
    }

    /// 背包在途的类型 8 允许同一动作复投，其他手动背包命令须等待余量。
    pub fn throw_pending(&self) -> bool {
        !self.runtime.common_skills.throwing.pending_throws.is_empty()
    }

    /// 4891BE 只在命令交给频道后登记。保留出手时刻，防止两条回复同帧返回时第二条 18 被误判重放。
    pub fn sent_throw(&mut self, cell: dnf_protocol::avatar::Cell, at: i32) {
        self.runtime.common_skills.throwing.pending_throws.push_back((cell, at));
    }

    /// 417AA0 后按顺序核销。换房前的回复仍更新背包，不能在新房补发物件。
    pub fn finish_throw(&mut self, cell: dnf_protocol::avatar::Cell, at: i32, ok: bool) -> bool {
        let pending = &mut self.runtime.common_skills.throwing.pending_throws;
        if pending.front() != Some(&(cell, at)) {
            return false;
        }
        pending.pop_front();
        if !ok {
            self.reject_throw(cell.id);
        }
        ok
    }

    /// 6F65F1 仅格斗家样式一的物品允许重复，技能和放置式投掷不参与。
    pub fn double_throw_active(&self, item: &dnf_pvf::equipment::ThrowItem) -> bool {
        self.profession.fighter().is_some_and(|f| f.double_throw.active(&self.runtime, CastingStyle::from_native(item.style)))
    }

    /// 6E2E2F 清旧冷却，4E8D23 由下一次准备动作重启本机背包时钟。
    pub fn take_repeated_cooldown(&mut self) -> Option<u32> {
        self.profession.fighter_mut()?.double_throw.cooldown.take()
    }

    /// 6E2D45..6E2E44 出手阶段结束时再次使用同一投掷物，下一次出手仍须通过频道库存检查。
    pub(in crate::jobs) fn repeat_throw(&mut self) {
        let Some(f) = self.profession.fighter_mut() else { return };
        if let Some((id, item)) = f.double_throw.release(&self.runtime)
            && let Some((cell, _)) = self.skill_environment.inventory.throw_slot(id)
            && throwing::request_throw(&mut self.runtime, cell, &item)
        {
            f.double_throw.cooldown = Some(id);
        }
    }

    /// 4E231B 出手帧只允许一次频道使用，受击取消时撤销等待。
    pub fn release_throw(&mut self) -> Option<dnf_protocol::avatar::Cell> {
        use crate::character::state::CastingPhase;
        let r = &mut self.runtime;
        let cell = r.common_skills.throwing.preparing_item?;
        if let Some(cast) = r.casting.filter(|cast| {
            GetState(&r.action) == CharacterState::Casting
                && cast.skill == cell.id as i32
                && !r.hp.dead
        }) {
            let (_, _, threshold) = throw_origin(getJob(&self.skill_environment));
            if cast.phase == CastingPhase::Preparing
                || (cast.item_style == CastingStyle::Throw
                    && GetCurrentAnimation(&r.resources.motions)
                        .and_then(|(_, a)| GetAnimationFrameIndex(a))
                        .is_none_or(|i| i < threshold))
            {
                return None;
            }
            r.common_skills.throwing.preparing_item = None;
            // 4ED61E 对已找到的第一堆比较未决数，不跳到另一堆。4890BD 还检查本次动作上限。
            let count = r.common_skills.throwing.pending_throws.len();
            if let Some((slot, amount)) = self.skill_environment.inventory.throw_slot(cell.id)
                && amount as usize > count && count < r.common_skills.throwing.throw_limit {
                return Some(slot);
            }
            if let Some(f) = self.profession.fighter_mut() {
                f.double_throw.cancel();
            }
            AddSetStatePacketActiveObject(&mut r.queue, CharacterState::Standing, vec![], 0, true);
            return None;
        }
        r.common_skills.throwing.preparing_item = None;
        None
    }

    /// 4E2382 频道确认后按创建顺序提交 18h、15h、11h。远端仅登记一次 STK 许可。
    pub fn use_throw(
        &mut self,
        pvf: &Archive,
        item: &dnf_pvf::equipment::ThrowItem,
        seat: u8,
        now: i32,
        remote: bool,
    ) -> Result<()> {
        use crate::passive_object::{ObjectDefinition, ObjectSpawn, load_motion};
        if item.values[0] == 0 {
            return Ok(());
        }
        if remote {
            self.runtime.common_skills.throwing.released_item = Some(item.clone());
            return Ok(());
        }
        let owner = self
            .runtime
            .network_identity
            .context("missing throw owner")?;
        let net = dnf_protocol::peer::passive_network(seat);
        let [index, level, ..] = item.values;
        let (dx, dz, _) = if CastingStyle::from_native(item.style) == CastingStyle::Normal {
            (0, 0, 0)
        } else {
            throw_origin(getJob(&self.skill_environment))
        };
        let right = GetDirection(&self.runtime.resources) == MovementDirection::Right;
        let [x, y, z] = self.runtime.position();
        let pos = [
            x + if right { dx } else { -dx },
            y,
            z + if CastingStyle::from_native(item.style) == CastingStyle::Set { 0 } else { dz },
        ];
        let spawn = ObjectSpawn {
            definition: ObjectDefinition::load(pvf, index.try_into()?)?.into(),
            level,
            master: Some(crate::action::Key::Character(owner)),
        };
        let id = if item.particle.is_empty() {
            self.objects
                .send_child(owner, net, spawn, pos, right.into(), now)?
        } else {
            self.objects.create_moving(
                spawn,
                load_motion(pvf, &item.particle)?,
                pos,
                right,
                now,
                Some((owner, net)),
            )?
        };
        let identity = [net, id as u16];
        self.objects.published.insert(identity);
        if CastingStyle::from_native(item.style) != CastingStyle::Normal && let Some(p) = self.throw_mastery(identity, None)? {
            self.objects.queue_throw_mastery(p);
        }
        Ok(())
    }

    /// 944F0D 只向投掷接收入口借出运行时与本房物件。
    pub fn receive_throw(&mut self,pvf:&Archive,body:&[u8],seat:u8,now:i32)->Result<bool>{
        throwing::receive_throw(&mut self.runtime,&mut self.objects,pvf,body,seat,now)
    }

    /// 只允许刚收到的本人投掷物叠加一次 11h。
    pub fn receive_throw_bonus(
        &mut self,
        p: dnf_protocol::peer::ThrowMasteryPacket,
    ) -> Result<bool> {
        if self.runtime.common_skills.throwing.mastery_target != Some(p.identity)
            || self.throw_mastery(p.identity, Some(p.bonus))?.is_none()
        {
            return Ok(false);
        }
        self.runtime.common_skills.throwing.mastery_target = None;
        Ok(true)
    }

    /// 物品栏和 APC 走同一强制取消检查。
    pub fn can_throw_item(&self)->bool { self.runtime.can_throw_item() }

    /// 4E238A APC 和玩家均只给本次已创建且存活的物件叠加投掷精通。
    pub(crate) fn throw_mastery(
        &mut self, identity: [u16;2], received:Option<i16>,
    )->Result<Option<dnf_protocol::peer::ThrowMasteryPacket>>{
        throwing::throw_mastery(
            &self.runtime, &mut self.usage, &mut self.skill_environment,
            &mut self.objects, identity, received,
        )
    }
}
