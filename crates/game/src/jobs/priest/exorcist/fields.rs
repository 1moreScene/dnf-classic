//! 76620C、778749 从当前职业技能和装备修正构造场地物件参数，15h 只消费一次施放许可。
use crate::jobs::constants::priest as skill_id;
use crate::{
    action::Key,
    character::{
        movement::MovementDirection, player_skill_environment::PlayerSkillEnvironment,
        runtime::CharacterRuntime,
    },
    global::{
        object::{GetDirection, IsMyControlObject},
        skill::{GetAttackBonusRate, GetIntData, GetLevelData, GetSkill},
    },
    jobs::player::PlayerCharacter,
    passive_object::{
        MAGIC_TARGET_WARNING, ObjectWorld,
        exorcist_field::{BAEKHO, BOLT, Delivery, FieldSources, HYUNMOO, OPPRESSION, THUNDER},
    },
};
use anyhow::{Context, Result};
use dnf_protocol::peer::{ObjectDirection, StationaryObjectPacket, passive_network};
use dnf_pvf::Archive;

/// 职业持有预载资源和本轮允许创建的技能，具体受体与子物件由场景持有。
pub(crate) struct PriestFields {
    pub(crate) sources: FieldSources,
    expected: Option<i32>,
}

impl PriestFields {
    /// 统一预载四类场地物件，不跨角色共享待接收的技能。
    pub(crate) fn load(a: &Archive) -> Result<Self> {
        Ok(Self {
            sources: FieldSources::load(a)?,
            expected: None,
        })
    }

    /// 75C197 的技能检查和 778A0B 的实际放置读取同一个偏移。
    pub(crate) fn baekho_x(&self) -> i32 {
        self.sources.offset(BAEKHO)
    }

    /// 4F2E70、5C42C0、5E0940 各有独立宽度。状态一从当时的有效等级取值。
    pub(crate) fn delivery(
        &self,
        r: &CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        skill: i32,
    ) -> Result<Delivery> {
        let s = GetSkill(&r.skills, skill)
            .filter(|s| s.level > 0)
            .context("missing Priest field skill")?;
        let m = &mut env.modifier;
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        let mut bytes = Vec::new();
        let word = |out: &mut Vec<u8>, v: i32| out.extend((v as u16).to_le_bytes());
        let (index, parameter, direction) = match skill {
            skill_id::OPPRESSION_TALISMAN => {
                word(&mut bytes, GetIntData(s, 1, Some(m)));
                bytes.extend(GetLevelData(s, 4, s.level, Some(m)).to_le_bytes());
                for c in 1..=3 {
                    word(&mut bytes, GetLevelData(s, c, s.level, Some(m)));
                }
                for c in 2..=4 {
                    bytes.push(GetIntData(s, c, Some(m)) as u8);
                }
                (
                    OPPRESSION,
                    GetLevelData(s, 0, s.level, Some(m)),
                    ObjectDirection::Neutral,
                )
            }
            skill_id::THUNDERBOLT_TALISMAN => {
                word(&mut bytes, GetIntData(s, 1, Some(m)));
                bytes.extend(GetLevelData(s, 3, s.level, Some(m)).to_le_bytes());
                for c in 2..=3 {
                    word(&mut bytes, GetIntData(s, c, Some(m)));
                }
                word(
                    &mut bytes,
                    GetAttackBonusRate(s, 1, Some(m)).wrapping_sub(100),
                );
                bytes.push(GetLevelData(s, 2, s.level, Some(m)) as u8);
                (THUNDER, GetLevelData(s, 0, s.level, Some(m)), right.into())
            }
            skill_id::HYUNMOO => {
                for c in 1..=5 {
                    word(&mut bytes, GetIntData(s, c, Some(m)));
                }
                for c in 6..=10 {
                    bytes.push(GetIntData(s, c, Some(m)) as u8);
                }
                bytes.push((GetIntData(s, 11, Some(m)) / 3) as u8);
                bytes.extend(GetLevelData(s, 0, s.level, Some(m)).to_le_bytes());
                for c in [1, 3] {
                    word(&mut bytes, GetLevelData(s, c, s.level, Some(m)));
                }
                for c in [4, 5] {
                    let base = GetLevelData(s, c, s.level, Some(m)) as f32;
                    let value =
                        crate::numeric::truncate_i32(f64::from(base) * r.attributes.scaling(1));
                    bytes.extend(value.to_le_bytes());
                }
                (
                    HYUNMOO,
                    GetLevelData(s, 2, s.level, Some(m)),
                    ObjectDirection::Neutral,
                )
            }
            skill_id::BAEKHO_SKILL => {
                for c in 2..=5 {
                    word(&mut bytes, GetIntData(s, c, Some(m)));
                }
                bytes.push(GetIntData(s, 6, Some(m)) as u8);
                for c in 7..=13 {
                    word(&mut bytes, GetIntData(s, c, Some(m)));
                }
                bytes.extend(GetLevelData(s, 0, s.level, Some(m)).to_le_bytes());
                word(&mut bytes, GetLevelData(s, 2, s.level, Some(m)));
                bytes.extend(
                    GetAttackBonusRate(s, 3, Some(m))
                        .wrapping_sub(100)
                        .to_le_bytes(),
                );
                (
                    BAEKHO,
                    GetLevelData(s, 1, s.level, Some(m)),
                    ObjectDirection::Neutral,
                )
            }
            _ => anyhow::bail!("invalid Priest field skill"),
        };
        let offset = self.sources.offset(index);
        let mut pos = r.position();
        pos[0] += if right { offset } else { -offset };
        Ok(Delivery {
            packet: StationaryObjectPacket {
                index,
                parameter,
                direction,
                position: pos.map(|v| v as i16),
                owner: r.network_identity,
                identity: [u16::MAX; 2],
                data: [],
            },
            bytes,
        })
    }

    /// 771CDF 的第二段进入即允许接收 15h，动画第二帧晚到不能再授予第二次创建许可。
    pub(crate) fn expect_talisman(&mut self, r: &CharacterRuntime, skill: i32) {
        self.expected = (!IsMyControlObject(r) && matches!(skill, skill_id::OPPRESSION_TALISMAN
            | skill_id::THUNDERBOLT_TALISMAN)).then_some(skill);
    }

    /// 施放者在出手点请求创建，式神在双方同一个 [1] 施法状态提交。
    pub(crate) fn cast(
        &mut self,
        r: &mut CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        w: &mut ObjectWorld,
        skill: i32,
    ) -> Result<()> {
        if !IsMyControlObject(r) {
            if matches!(skill, skill_id::HYUNMOO | skill_id::BAEKHO_SKILL) {
                self.expected = Some(skill);
            }
            return Ok(());
        }
        let d = self.delivery(r, env, skill)?;
        if w.permits_creation(
            r.network_identity.map(Key::Character),
            d.packet.index.into(),
        ) {
            self.sources.create(w, d, r.resources.now_ms, true)?;
        }
        Ok(())
    }

    /// 离房后不能把上次施放的消息补入下个房间。
    pub(crate) fn reset(&mut self) {
        self.expected = None;
    }
}

impl PlayerCharacter {
    /// 944CEE 核实施法者、控制席和创建参数，位置使用控制端量化值，禁止重放。
    pub fn receive_priest_field(&mut self, body: &[u8], seat: u8, now: i32) -> Result<bool> {
        if IsMyControlObject(&self.runtime) {
            return Ok(false);
        }
        let Some(ex) = self.priest_actions.exorcist.as_mut() else {
            return Ok(false);
        };
        let fields = &mut ex.fields;
        // 4FA5CA 的预警子件额外附带单位比例，不能交给无附加选项的普通定点解码器。
        if dnf_protocol::peer::PassiveObjectHeader::decode(body)
            .is_ok_and(|header| header.index == BOLT)
        {
            use dnf_protocol::peer::WarningChild;
            let Ok(shot @ WarningChild::Stationary(_)) = WarningChild::decode(body) else {
                return Ok(false);
            };
            let WarningChild::Stationary(p) = &shot else {
                unreachable!()
            };
            if p.identity[0] != passive_network(seat) || p.identity[1] == u16::MAX {
                return Ok(false);
            }
            return self.objects.receive_warning_child(&shot, now);
        }
        let Ok((p, data)) = StationaryObjectPacket::<0>::decode_stationary_data(body) else {
            return Ok(false);
        };
        if p.identity[0] != passive_network(seat)
            || p.identity[1] == u16::MAX
            || p.owner.is_none()
            || self
                .objects
                .instances
                .iter()
                .any(|o| o.peer_id == Some(p.identity))
        {
            return Ok(false);
        }
        if p.index == MAGIC_TARGET_WARNING as u16 {
            return self.objects.receive_talisman_warning(p, data, now);
        }
        if self.runtime.hp.dead {
            return Ok(false);
        }
        let Some(skill) = fields.expected else {
            return Ok(false);
        };
        let Ok(d) = fields.delivery(&self.runtime, &mut self.skill_environment, skill) else {
            return Ok(false);
        };
        if p.owner != self.runtime.network_identity
            || !p.matches_creation(&d.packet)
            || data != d.bytes
        {
            return Ok(false);
        }
        fields.sources.create(
            &mut self.objects,
            Delivery {
                packet: p,
                bytes: data.to_vec(),
            },
            now,
            false,
        )?;
        fields.reset();
        Ok(true)
    }

    /// 944F1F 仅观察席接收主件生成的白虎球，轨迹与投递授权留在物件。
    pub fn receive_baekho(&mut self, body: &[u8], seat: u8, now: i32) -> Result<bool> {
        if IsMyControlObject(&self.runtime) {
            return Ok(false);
        }
        self.objects.receive_baekho_orb(body, seat, now)
    }
}
