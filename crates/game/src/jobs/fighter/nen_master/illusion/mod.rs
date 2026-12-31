//! 分身 8 使用公共投掷状态，在出手时按 6F783D 生成 16h 的创建参数。
use crate::global::object::GetDirection;
use crate::global::skill::{GetLevelData, GetSkill};
use crate::{
    character::{
        action_entry::ActionEntryRequest,
        casting::Casting,
        movement::MovementDirection,
        runtime::CharacterRuntime,
        state::{CastingPhase, CharacterState},
    },
    numeric::truncate_i32,
    skill::SkillModifierChain,
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::{SummonMonster, SummonPacket};
use std::cell::Cell;

pub(super) const SKILL: i32 = 8;
pub(crate) const MONSTER: u16 = 60001;
pub(crate) const BOMB: u16 = 60040;
const EXPLOSION: i32 = 69;

/// 出手包只有阶段号，必须读当前施法记录，不能抢占抛沙和念气波。
pub(in crate::jobs) fn handles(r: &CharacterRuntime, request: &ActionEntryRequest) -> bool {
    request.state == CharacterState::Casting
        && (matches!(
            request.arguments.as_slice(),
            [0, 0, SKILL | EXPLOSION, _, _, 2, 4, 4]
        ) || request.arguments == [1]
            && r.casting
                .is_some_and(|c| c.item_style == 0 && matches!(c.skill, SKILL | EXPLOSION)))
}

#[derive(Default)]
pub(crate) struct Pending {
    cast: Cell<Option<Cast>>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Cast {
    origin: [i32; 3],
    right: bool,
    level: u8,
    bomb_level: u32,
    radius: i32,
    count: i32,
    next: i32,
    pub(crate) duration: i32,
}

impl crate::jobs::player::PlayerCharacter {
    /// 房间确认 16h 时借用施放者的唯一出手记录，无此职业则无创建资格。
    pub(crate) fn illusion_cast(&self) -> Option<&Cell<Option<Cast>>> {
        Some(&self.fighter.as_ref()?.illusions.cast)
    }
}

impl Pending {
    /// 角色离场后旧房的创建资格不再有效。
    pub(in crate::jobs) fn clear(&self) {
        self.cast.set(None);
    }

    /// 6F7848 仅在 phase 1 读取数量和半径，7D542C 由创建者的 8 号技能提供期限。
    pub(in crate::jobs) fn enter(
        &self,
        r: &mut CharacterRuntime,
        request: ActionEntryRequest,
        modifier: &mut SkillModifierChain,
    ) -> Result<()> {
        ensure!(
            GetSkill(&r.skills, SKILL).is_some_and(|s| s.level > 0),
            "unlearned Kensin"
        );
        let id = request
            .arguments
            .get(2)
            .copied()
            .or_else(|| r.casting.map(|v| v.skill))
            .context("missing illusion cast")?;
        let bomb_level = if id == EXPLOSION {
            GetSkill(&r.skills, id)
                .filter(|s| s.level > 0)
                .context("unlearned IllusionBomb")?
                .level
                .try_into()?
        } else {
            0
        };
        let cast = Casting::enter_with_rate(r, request, 4, 2)?;
        self.clear();
        if cast.phase == CastingPhase::Casting {
            let s = GetSkill(&r.skills, SKILL).context("missing Kensin")?;
            let count = GetLevelData(s, 0, s.level, Some(modifier));
            if count > 0 {
                self.cast.set(Some(Cast {
                    origin: r.position(),
                    right: GetDirection(&r.resources) == MovementDirection::Right,
                    level: r.level.try_into()?,
                    bomb_level,
                    radius: GetLevelData(s, 2, s.level, Some(modifier)),
                    count,
                    next: 0,
                    duration: GetLevelData(s, 1, s.level, Some(modifier)),
                }));
            }
            r.resources.play("FT_KENSIN");
        }
        Ok(())
    }
}

impl Cast {
    /// 已交付最后一个位置后释放出手记录，重放的 16h 不会重建已退场的对象。
    pub(crate) fn remaining(self) -> Option<Self> {
        (self.next < self.count).then_some(self)
    }

    /// BD3000 将整度正弦、余弦写入单精度表。6F7933 先截断半径投影，再对 Y 应用 29%。
    pub(crate) fn next_packet(
        &mut self,
        source: [u16; 2],
        team: u16,
        identity: [u16; 2],
        map: &crate::world::CNRDMap,
    ) -> Option<SummonPacket> {
        while self.next < self.count {
            let degree = self.next * 360 / self.count;
            self.next += 1;
            let (sin, cos) = crate::global::math::ToRadian(f64::from(degree)).sin_cos();
            let project = |v: f64| truncate_i32(f64::from(v as f32) * f64::from(self.radius));
            let dx = project(cos);
            let x = self.origin[0] + if self.right { dx } else { -dx };
            let y = self.origin[1] + project(sin) * 29 / 100;
            if !(0..map.columns() as i32 * 16).contains(&x)
                || !(0..map.rows() as i32 * 12).contains(&y)
            {
                continue;
            }
            return Some(SummonPacket {
                channel: false,
                source,
                team,
                inherited: 0,
                monsters: vec![SummonMonster {
                    index: if self.bomb_level > 0 { BOMB } else { MONSTER },
                    identity,
                    level: self.level,
                    direction: self.right.into(),
                    position: [x as i16, y as i16, self.origin[2] as i16],
                    action: 0,
                    data: vec![],
                    parameters: None,
                    factory_argument: self.bomb_level,
                    field_2d50: 0,
                }],
            });
        }
        None
    }
}
