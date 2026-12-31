//! 职业虚表 +778、队伍增益 +77C 的只读查询。效果实例持有存活引用，角色查询不延长效果寿命。
use crate::global::object::{GetDirection, GetObjectTime, GetPassiveObject, getJob};
use crate::global::skill::{GetIntData, GetSkill};
use std::sync::{Arc, Weak};

#[derive(Default, Clone, Copy)]
pub struct PartyBuffs(u64);

/// 4DB680 的职业和技能到附加对象 +5C 的映射，未命中时 579AD0 对 BB 直接返回零。
fn buff_kind(job: i32, skill: i32) -> Option<u8> {
    match (job, skill) {
        (4, 7) => Some(30),
        (4, 19 | 24) => Some(37),
        (4, 20) => Some(38),
        (4, 21) => Some(39),
        (4, 45) => Some(46),
        (4, 53) => Some(41),
        _ => None,
    }
}

impl PartyBuffs {
    /// 4DB680 的六种祝福由受体持有。同步读已登记的普通附加和仍在场的外部实例。
    pub(crate) fn from_target(r: &super::CharacterRuntime) -> Self {
        let mut buffs = r.skill_effects.party_buffs();
        for id in [7, 19, 20, 21, 45, 53] {
            if let Some(category) = buff_kind(4, id)
                && r.common_skills.has_buff_category(category)
            {
                buffs.0 |= 1 << category;
            }
        }
        buffs
    }

    /// 53BFA5 对选中的队员检查该类附加对象的存活数量是否大于零。
    pub fn has(self, job: i32, skill: i32) -> bool {
        buff_kind(job, skill).is_some_and(|kind| self.0 & (1 << kind) != 0)
    }
}

#[derive(Default)]
pub struct SkillEffects {
    /// 77EA20 被技能保护时不能再成为抓取目标。
    pub(crate) ungrabbable: bool,
    /// 5CBBD0 写入 +150 的抓取阶段增量，离开试探后不再参与回避。
    pub(crate) grab_evasion: i32,
    /// 5CDB62 → +52C(0) 由拘束的生命周期管理。施放者离场时，受体不持有对方的强引用。
    pub(crate) grab_guard: Weak<()>,
    active: Vec<(i32, i32, Weak<()>)>,
    party: Vec<(u8, Weak<()>)>,
    /// 703D3A 读取 +3414，拔枪和发射阶段共用同一个技能号。
    pub shooting: Option<i32>,
    /// 71629E 以固定时钟登记的读条，跨越状态 28 的拔枪和普通攻击的下射动作。
    pub(crate) shooting_cast: Option<(i32,i32)>,
    /// 708C8A 的 +3D18，封印的对等副本与技能栏保存的 +338 分开。
    pub(crate) overheat_sealed: bool,
    /// 728B29 和 728B86 仅保存当前已挂接的潜能爆发临时装备，资源由动作缓存持有。
    pub(crate) launcher_equipment: Option<&'static str>,
    /// 728FD0 的剩余数量和 551420 的下一次可用时刻，两者按技能 56 至 58 分别登记。
    pub grenades: [crate::skill::CNSkillLoad; crate::jobs::gunner::ordnance::GRENADE_SKILLS.len()],
    /// 712D8A 按本次起跳方式读取的 +3CD4。三种手雷共享本跳次数，库存仍各自独立。
    pub(crate) grenade_air_remaining: i32,
    /// 75C197 通过 9292F0 从圣职者 SD 获取前方偏移。
    pub(crate) baek_ho_x: Option<i32>,
    /// 77977F 为当前临时动作缓存急速闪避时限和原千分点。
    pub(crate) quick_parry: Option<(i32,i32)>,
}

impl SkillEffects {
    /// 7029C1…702A4B 先检查本跳额度，再逐个读取 +3918、+3920、+3928 的正库存。
    pub(crate) fn air_grenades(&self) -> [bool; 3] {
        self.grenades.map(|load| self.grenade_air_remaining > 0 && load.getRemainLoadNumber() > 0)
    }

    /// 70376C 的数量为零时无需等待，703792 使用角色时钟并允许恰好到期。
    pub(crate) fn grenade_ready(&self, id: i32, elapsed: i32) -> bool {
        self.getSkillLoad(id).is_some_and(|load| !load.isCooling(elapsed))
    }

    /// A13 6FDB30 将技能号映射到职业装填槽，非法编号没有记录。
    #[allow(non_snake_case)]
    pub(crate) fn getSkillLoad(&self, id: i32) -> Option<&crate::skill::CNSkillLoad> {
        let slot = crate::jobs::gunner::ordnance::grenade_slot(id).ok()?;
        self.grenades.get(slot)
    }

    /// 7012EB 到 7013D8 清除投掷间隔，跨房保留余量，死亡和离场同时清仓。
    pub(crate) fn reset_grenades(&mut self, now_ms: i32, clear_stock: bool) {
        const READY_OFFSET_MS: i32 = -1000;
        for load in &mut self.grenades {
            load.setStartCool(now_ms, READY_OFFSET_MS);
            if clear_stock {
                load.reload(0);
            }
        }
    }

    /// 换房撤销实例和职业状态，保留从 SD 装入的职业参数。
    pub(super) fn clear(&mut self) {
        *self = Self {
            baek_ho_x: self.baek_ho_x,
            ..Self::default()
        };
    }

    /// 角色自身的效果或炫纹建立时登记，最后一个实例释放后失效。
    pub fn attach(&mut self, job: i32, skill: i32, instance: &Arc<()>) {
        self.active.retain(|(_, _, v)| v.strong_count() != 0);
        self.active.push((job, skill, Arc::downgrade(instance)));
    }

    /// 附加对象由受方保存，施加者职业决定类别。19 和 24 在原表中为同一类别。
    pub fn attach_buff(&mut self, job: i32, skill: i32, instance: &Arc<()>) {
        if let Some(kind) = buff_kind(job, skill) {
            self.party.retain(|(_, v)| v.strong_count() != 0);
            self.party.push((kind, Arc::downgrade(instance)));
        }
    }

    /// 579AD0 只数 +68 仍有效的记录。把有效类别压入队伍本帧快照。
    pub fn party_buffs(&self) -> PartyBuffs {
        PartyBuffs(
            self.party
                .iter()
                .filter(|(_, v)| v.strong_count() != 0)
                .fold(0, |mask, (kind, _)| mask | (1 << kind)),
        )
    }

    /// 77D730、7BCE50、703D10、7358E0。只检查射击及挂接实例，持械和场内对象由角色查询。
    pub(crate) fn check_attached_effect(&self, job: i32, skill: i32) -> bool {
        match (job, skill) {
            (2 | 5, 15 | 64) => self.shooting == Some(skill),
            (0, 18 | 47 | 52 | 76 | 84) | (3, 5..=9 | 37) | (4, 22) => self
                .active
                .iter()
                .any(|(owner, id, v)| *owner == job && *id == skill && v.strong_count() != 0),
            _ => false,
        }
    }
}

/// 75BCF0 的落点参数。使用时再查当前物件和 S1，不缓存随装备、附加和落点而变的结果。
pub(crate) struct BaekhoPlacement {
    owner: Option<[u16; 2]>,
    position: [i32; 3],
    offset: Option<i32>,
}

impl BaekhoPlacement {
    /// 同一来源的白虎按 XY 平面计算。第一次遇到存活实例时才读技能列，之后沿用本次读值。
    pub(crate) fn available(&self, world: &crate::passive_object::ObjectWorld,
        skill: &crate::skill::CNRDSkill, modifier: &mut crate::skill::SkillModifierChain) -> Option<bool> {
        let Some(owner) = self.owner else { return Some(true) };
        let mut objects = GetPassiveObject(world, 24020, Some(owner)).peekable();
        if objects.peek().is_none() { return Some(true); }
        let radius = GetIntData(skill, 1, Some(modifier));
        let mut center = self.position;
        center[0] += self.offset?;
        Some(!objects.any(|o| {
            let mut p = o.position();
            p[2] = center[2];
            crate::global::motion::GetDistanceObject(center, p, false) <= radius
        }))
    }
}

impl crate::jobs::player::PlayerCharacter {
    /// 6DB380、703C60 和 75BCF0 的对象检查都要求 +198 指向自身。场景中已销毁的实例不参与查询。
    fn owned_skill_objects(&self, index: u32) -> impl Iterator<Item = [i32; 3]> + '_ {
        let owner = self.runtime.network_identity;
        GetPassiveObject(&self.objects, index, owner)
            .filter(move |_| owner.is_some())
            .map(|o| o.position())
    }

    /// 703D2B 的技能 70 直接取角色创建且仍在场的 CNBlackRoseManager。
    pub(crate) fn ai_skill_on(&self, id: i32) -> bool {
        let job = getJob(&self.skill_environment);
        // 75BE84 取 +333C 的反值。武器随动作系统保存，离场复位和普通换房不共享路径。
        if (job, id) == (4, 13) {
            return !self.runtime.resources.motions.isCarryWeapon();
        }
        if matches!((job, id), (2 | 5, 70)) {
            return self.owned_skill_objects(22229).next().is_some();
        }
        // 7358E0 → 734220 只计指定属性且在状态二的本人物件，发射或收拢即不可用。
        if job==3 && (5..=9).contains(&id) {
            return self.objects.instances.iter().any(|o|!o.dead && o.mage_chaser.as_ref().is_some_and(|c|
                c.phase==2 && crate::passive_object::CNChaser::SKILLS[c.group]==id));
        }
        // 75BDDE…75BE74 从当前角色的 +3E8 取实例。579077 写入 +4 的是受体，
        // 579095 的 +38 才是施放者。此处没有类别过滤，队友交付的附加同样参与。
        if (job, id) == (4, 22)
            && (self.runtime.common_skills.has_live_appendage()
                || self.runtime.appendages.has_live_appendage()
                || self.runtime.has_live_recovery_appendage())
        {
            return true;
        }
        // 77D730、7358E0 查询当前存活的职业附加。与职业切换、解除和到期使用同一份实例。
        if matches!((job, id), (0, 18 | 47 | 52 | 76 | 84) | (3, 37))
            && self.runtime.common_skills.active(id)
        {
            return true;
        }
        self.runtime.skill_effects.check_attached_effect(job, id)
    }

    /// 75C197 与 76739A 用实际朝向和角色坐标，先保存落点，匹配到使用请求才扫描物件。
    pub(crate) fn baekho_placement(&self) -> BaekhoPlacement {
        let offset = self
            .exorcist
            .as_ref()
            .map(|e| e.fields.baekho_x())
            .or(self.runtime.skill_effects.baek_ho_x);
        let right = GetDirection(&self.runtime.resources)
            == crate::character::movement::MovementDirection::Right;
        BaekhoPlacement {
            owner: self.runtime.network_identity,
            position: self.runtime.position(),
            offset: offset.map(|dx| if right { dx } else { -dx }),
        }
    }

    /// 75C197 的 APC 试用和 7673FE 的玩家提交共用同一检查。
    pub(crate) fn can_place_baekho(&mut self) -> Option<bool> {
        self.baekho_placement().available(
            &self.objects,
            GetSkill(&self.runtime.skills, 70)?,
            &mut self.skill_environment.modifier,
        )
    }

    /// 4E9AD0 先检查等级、冷却、MP。AI 跳过玩家次数和背包，再分派各职业 +770。
    pub(crate) fn ai_can_use_skill(&mut self, id: i32, now: i32) -> Option<bool> {
        let Some(skill) = GetSkill(&self.runtime.skills, id) else {
            return Some(false);
        };
        if skill.level == 0
            || skill.isInCoolTime(now)
            || self.usage.mp.value
                < skill
                    .mp_cost(-1, Some(&mut self.skill_environment.owner()))
                    .ok()?
        {
            return Some(false);
        }
        Some(match (getJob(&self.skill_environment), id) {
            (1, 40) => {
                let limit = GetIntData(skill, 2, Some(&mut self.skill_environment.modifier));
                (self.owned_skill_objects(21007).count() as i32) < limit
            }
            (2 | 5, 56..=58) => self
                .runtime
                .skill_effects
                .grenade_ready(id, GetObjectTime(&self.runtime)),
            (4, 70) => self.can_place_baekho()?,
            _ => true,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 复核同一编号的职业隔离、多实例计数、别名以及释放后的查询。
    #[test]
    fn ai_skill_on() {
        let mut s = SkillEffects::default();
        let a = Arc::new(());
        let b = Arc::new(());
        for (job, id) in [
            (0, 18),
            (0, 47),
            (0, 52),
            (0, 76),
            (0, 84),
            (3, 37),
            (4, 22),
        ] {
            assert!(!s.check_attached_effect(job, id));
            s.attach(job, id, &a);
            assert!(s.check_attached_effect(job, id));
            assert!(!s.check_attached_effect(1, id));
        }
        for id in 5..=9 {
            s.attach(3, id, &a);
            s.attach(3, id, &b);
        }
        s.grenades[1].reload(1);
        s.grenades[1].setStartCool(0, 100);
        assert!(s.grenade_ready(56, 99) && !s.grenade_ready(57, 99) && s.grenade_ready(57, 100));
        s.shooting = Some(64);
        assert!(s.check_attached_effect(5, 64) && !s.check_attached_effect(5, 15));
        s.attach_buff(4, 19, &a);
        s.attach_buff(4, 24, &b);
        drop(a);
        assert!(s.check_attached_effect(3, 5) && !s.check_attached_effect(3, 37));
        assert!(s.party_buffs().has(4, 19) && !s.party_buffs().has(1, 19));
        drop(b);
        assert!(!s.check_attached_effect(3, 5) && !s.party_buffs().has(4, 24));
    }
}
