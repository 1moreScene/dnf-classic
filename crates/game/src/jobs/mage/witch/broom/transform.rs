//! 73975C/72C573 通过一次命中前后的死亡位识别本击击杀。4FAB95 在目标脚底落阵，空中直接抛出。
use crate::jobs::constants::mage as skill_id;
use crate::global::object::{GetDirection, IsMyControlObject};
use super::*;
use crate::{
    action::JumpOut,
    character::equipment_effects::summon::{SummonRequest, Summons},
    combat::hit_receive::HitCallback,
};
use dnf_protocol::peer::{SummonActor, SummonActorPacket, SummonCircleData, SummonOptions};
use dnf_pvf::summon::Kind;

#[derive(Default)]
pub(super) struct Transformations {
    before: Option<([u16; 2], bool)>,
    deliveries: Vec<Delivery>,
}
struct Delivery {
    request: SummonRequest,
    jump: Option<JumpOut>,
}
impl Delivery {
    /// 72C6C3 根据本次出手冻结的怪物编号决定队伍。
    fn team(&self, owner: u16) -> u16 {
        PlayerCharacter::transformed_team(self.request.index as u16, owner).unwrap_or(owner)
    }
    /// 72C661 使用同一 L6 作为等级和七字节结构的第三个字节，L7 为期限。
    fn options(&self) -> SummonOptions {
        SummonOptions {
            flags: [1, 2, self.request.level as u8],
            duration: self.request.duration,
        }
    }
}

/// 72C703 的系统随机按 X、Y、水平、纵深、高度次序调用，打包时三个 WORD 在两个方向之前。
fn jump(mut draw: impl FnMut() -> u32) -> JumpOut {
    use MovementDirection::*;
    let x = 25 + (draw() % 50) as i16;
    let y = 25 + (draw() % 50) as i16;
    let h = if draw() % 2 == 0 { Right } else { Left };
    let v = if draw() % 2 == 0 { Down } else { Up };
    let z = 40 + (draw() % 60) as i16;
    JumpOut {
        values: [x, y, z],
        directions: [h, v],
    }
}

impl Broom {
    /// 73978E 和 72C5AA 只使用本次命中的死亡快照，控制者和受体控制席均在本机才抽取随机数。
    pub(in crate::jobs) fn transform(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        stage: HitCallback,
        id: [u16; 2],
        mut pos: [i32; 3],
        dead: bool,
        stuck: bool,
        controlled: bool,
    ) -> Result<()> {
        let Some(dark::Action::Flapper { grade, .. }) = self.dark else {
            return Ok(());
        };
        let Some(owner) = r.network_identity else {
            return Ok(());
        };
        let state = &mut self.transformations;
        if stage == HitCallback::AttackerBefore {
            state.before = Some((id, dead));
            return Ok(());
        }
        if stage != HitCallback::AttackerAfter
            || state.before.take() != Some((id, false))
            || stuck
            || r.hp.dead
        {
            return Ok(());
        }
        if IsMyControlObject(r)
            && (!controlled
                || !dead
                || (r.damage.random_value() % 1000) as i32 > level(r, m, 95, 5))
        {
            return Ok(());
        }
        // 观察者可能先收到命中、再收到 HP 结算。只保留身份已核验的 13 对应的创建资格，不抽概率。
        let index = value(r, m, skill_id::TRANSFORM_FLAPPER, 6 + grade).try_into()?;
        let level_at_hit = level(r, m, skill_id::TRANSFORM_FLAPPER, 6);
        let duration = level(r, m, skill_id::TRANSFORM_FLAPPER, 7);
        let jump = if pos[2] > 0 {
            IsMyControlObject(r).then(|| jump(|| r.damage.random_value()))
        } else {
            pos[2] = 0;
            None
        };
        state.deliveries.push(Delivery {
            request: SummonRequest {
                owner,
                target: pos,
                right: GetDirection(&r.resources) == MovementDirection::Right,
                kind: Kind::Monster,
                index,
                level: level_at_hit,
                limit: 0,
                duration,
            },
            jump,
        });
        Ok(())
    }
    /// 观察端的一次出手仅接收本次命中产生的创建。离开该动作时清理未兑现的概率分支。
    pub(super) fn clear_transform(&mut self, r: &CharacterRuntime) {
        self.transformations.before = None;
        if !IsMyControlObject(r) {
            self.transformations.deliveries.clear();
        }
    }
}

impl PlayerCharacter {
    /// 95 的 S6、S7、S8。72C6C3 仅失败的 906 在原队为零时写 100，原队非零时写零。
    pub fn transformed_team(index: u16, owner: u16) -> Option<u16> {
        match index {
            906 => Some(if owner == 0 { 100 } else { 0 }),
            61411 | 61154 => Some(owner),
            _ => None,
        }
    }
    /// 72C81A 使用原 +2DC。地面先建普通阵，空中立即交付 16h 并保留跳出参数。
    pub(crate) fn deliver_transformations(
        &mut self,
        pvf: &Archive,
        summons: &mut Summons,
        seat: u8,
        team: u16,
        now: i32,
    ) -> Result<()> {
        let Some(mage) = self.profession.mage_mut() else {
            return Ok(());
        };
        if !IsMyControlObject(&self.runtime) {
            return Ok(());
        }
        let state = &mut mage.broom.transformations;
        if state.deliveries.is_empty() {
            return Ok(());
        }
        let stats = self.runtime.attributes.primary_stats()?;
        for d in state.deliveries.drain(..) {
            if self.runtime.hp.dead || self.runtime.network_identity != Some(d.request.owner) {
                continue;
            }
            let options = d.options();
            let actual = d.team(team);
            let owner = d.request.owner;
            if summons.create_at(pvf, d.request, now, i32::from(actual), d.jump.is_none())? {
                let s = summons
                    .0
                    .last_mut()
                    .context("missing TransformFlapper summon")?;
                s.bind_summon(
                    passive_network(seat),
                    false,
                    owner,
                    options,
                    [stats[0], stats[1]],
                    d.jump,
                )?;
                s.equipment = true;
                s.skill_id = Some(skill_id::TRANSFORM_FLAPPER);
            }
        }
        Ok(())
    }

    /// 48024 必须与本次未消费的地面命中、当前档位怪物、等级和七字节附加区匹配。
    pub(in crate::jobs::mage) fn receive_transform_circle(
        &mut self,
        pvf: &Archive,
        summons: &mut Summons,
        p: &StationaryObjectPacket<17>,
        data: SummonCircleData,
        team: u16,
        now: i32,
    ) -> Result<bool> {
        let Some(mage) = self.profession.mage_mut() else {
            return Ok(false);
        };
        if p.data[0] != 0 || p.position[2] != 0 || self.runtime.hp.dead {
            return Ok(false);
        }
        let pending = &mut mage.broom.transformations.deliveries;
        let Some(i) = pending.iter().position(|d| {
            d.request.target[2] == 0
                && Some(d.request.owner) == p.owner
                && d.team(team) == data.team
                && d.request.index == u32::from(data.index)
                && d.request.level == i32::from(data.level)
                && p.direction == d.request.right.into()
                && d.options() == data.options
        }) else {
            return Ok(false);
        };
        let stats = self.runtime.attributes.primary_stats()?;
        let request = SummonRequest {
            ..pending[i].request
        };
        if !summons.receive_skill_circle(
            pvf,
            request,
            data.options,
            [stats[0], stats[1]],
            p,
            data,
            data.team,
            now,
        )? {
            return Ok(false);
        }
        summons.0.last_mut().unwrap().skill_id = Some(skill_id::TRANSFORM_FLAPPER);
        pending.remove(i);
        Ok(true)
    }

    /// 绑定直接抛出的 16h。跳出参数采用发送端数值，并严格校验原投放范围与方向。
    pub fn receive_transform_jump(
        &mut self,
        pvf: &Archive,
        summons: &mut Summons,
        p: SummonActorPacket,
        seat: u8,
        team: u16,
        now: i32,
    ) -> Result<bool> {
        let Some(mage) = self.profession.mage_mut() else {
            return Ok(false);
        };
        if IsMyControlObject(&self.runtime)
            || self.runtime.hp.dead
            || self.runtime.network_identity != Some(p.source)
            || p.position[2] <= 0
            || p.identity[0] != passive_network(seat)
            || p.identity[1] == u16::MAX
            || summons.occupied(p.identity)
        {
            return Ok(false);
        }
        let SummonActor::Monster(Some(bytes)) = p.actor else {
            return Ok(false);
        };
        let Ok(jump) = JumpOut::decode(&bytes) else {
            return Ok(false);
        };
        let [x, y, z] = jump.values;
        if !(25..75).contains(&x) || !(25..75).contains(&y) || !(40..100).contains(&z) {
            return Ok(false);
        }
        let pending = &mut mage.broom.transformations.deliveries;
        let Some(i) = pending.iter().position(|d| {
            d.request.target[2] > 0
                && d.request.owner == p.source
                && d.team(team) == p.team
                && d.request.index == u32::from(p.index)
                && d.request.level == i32::from(p.level)
                && d.request.right == p.right
                && d.options() == p.options
        }) else {
            return Ok(false);
        };
        let stats = self.runtime.attributes.primary_stats()?;
        if p.stat != stats[0].max(stats[1]) as i16 {
            return Ok(false);
        }
        let req = SummonRequest {
            target: p.position.map(i32::from),
            ..pending[i].request
        };
        if !summons.create_at(pvf, req, now, i32::from(p.team), false)? {
            return Ok(false);
        }
        let s = summons.0.last_mut().unwrap();
        s.bind_summon(
            p.identity[0],
            true,
            p.source,
            p.options,
            [stats[0], stats[1]],
            Some(jump),
        )?;
        s.equipment = true;
        s.skill_id = Some(skill_id::TRANSFORM_FLAPPER);
        if !summons.receive_creation(pvf, p.source, p, now)? {
            summons.0.pop();
            return Ok(false);
        }
        pending.remove(i);
        Ok(true)
    }
}
