//! 6037B0、6A1610、6A0BD0。天启之珠由 15h 创建，05h 推动阶段，17h 结束。
//! 发光地面只参与同队扫描，激光和尾迹不登记碰撞体，两个无图的主体动作才提供攻击框。

const APOCAL_APPEAR: u8 = crate::passive_object::state::FIRST_CUSTOM;
const APOCAL_BUFF: u8 = 3;
const APOCAL_CHARGE: u8 = 4;
const APOCAL_LASER: u8 = 5;
const APOCAL_END: u8 = 6;

use dnf_pvf::equipment::change_status as stat;
use crate::global::animation::IsEnd;
use crate::global::attack::SetCurrentAttackPower;
use crate::global::object::IsMyControlObject;
use super::*;
use crate::{
    character::{
        equipment_effects::{AuraActor, AuraChanges, AuraSource, CNRDAuraModule},
        runtime::CharacterRuntime,
    },
    interval_timer::IntervalTimer,
    random::interpolate_range,
};
use dnf_pvf::equipment::{ChangeStatus, ItemAura};
mod graphics;
mod paths;

const GROUP: i32 = 0x49;
const CATEGORIES: [usize; 4] = [3, 5, 1, 1];

pub(super) struct Resources {
    clips: Vec<AttachedClip>,
    finish: AttackInfo,
    finish_y: i32,
    spark: EffectClip,
    spark_parts: Vec<AttachedClip>,
    trails: Vec<EffectClip>,
}

impl Resources {
    /// 6A18AF、6A1C96。独立爆光和拖尾以物件路径解析，攻击动作按 OBJ 的 ETC 下标登记。
    pub(super) fn load(pvf: &Archive, owner: &str, d: &PassiveObjectDocument) -> Result<Box<Self>> {
        ensure!(d.motions.len() == 61, "invalid Apocalypse motions");
        let mut clips: Vec<AttachedClip> = d
            .motions
            .iter()
            .map(|s| AttachedClip::load(pvf, owner, s, 0, 1))
            .collect::<Result<_>>()?;
        // 6A1707、6A171E 只写 ETC 40 的帧 2、3。ETC 41 仍由 6A172F 对整个实例赋值。
        Arc::make_mut(&mut clips[40].clip).set_frame_flip_type(2..4, 3)?;
        let atk = d
            .attacks
            .first()
            .context("missing Apocalypse finish attack")?;
        let finish = ResourceCheck::default()
            .attack(pvf, &relative(owner, atk)?)?
            .context("missing Apocalypse ATK")?;
        let sd = dnf_pvf::sd::Document::parse(&pvf.read("data/skill/priest.sd")?)?;
        let load = |part: &str, slot, layer| {
            AttachedClip::load(
                pvf,
                owner,
                &format!("Animation/Apocalypse/{part}{slot}.ani"),
                0,
                layer,
            )
        };
        Ok(Box::new(Self {
            clips,
            finish,
            finish_y: sd.int("apcl finish effect offset")?,
            spark: EffectClip::load(
                pvf,
                "passiveobject/character/priest/animation/apocalypse/laserexp1.ani",
            )?,
            spark_parts: (2..=5)
                .zip([-1, -2, 1, 2])
                .map(|(i, l)| load("LaserExp", i, l))
                .collect::<Result<_>>()?,
            trails: [
                "passiveobject/character/priest/animation/apocalypse/lasertail1.ani",
                "passiveobject/character/priest/animation/apocalypse/lasertail2.ani",
                "passiveobject/character/priest/animation/apocalypse/lasertail3.ani",
                "passiveobject/character/priest/animation/apocalypse/lasertail4.ani",
            ]
            .into_iter()
            .map(|p| EffectClip::load(pvf, p))
            .collect::<Result<_>>()?,
        }))
    }
}

pub(super) struct Field {
    aura: CNRDAuraModule,
    rows: [ChangeStatus; 6],
    direct: bool,
    diameters: [i32; 2],
    buff_ms: i32,
    laser_ms: i32,
    finish_damage: u32,
    started: i32,
    hits: IntervalTimer,
    sparks: IntervalTimer,
    slots: Vec<usize>,
    grade: usize,
    beams: Option<graphics::Beams>,
    beam_angles: [[f32; 2]; 12],
    local: bool,
    flashes: Vec<crate::character::action_effects::FlashScreen>,
    shake: Option<[i32; 2]>,
}

impl PassiveObject {
    /// 6A0BD0…6A11FA 按 11 个 WORD 和 1 个 DWORD 初始化。场景修正从来源采一次，末击保留原值到换段。
    pub(crate) fn install_apocalypse(
        &mut self,
        now: i32,
        data: &[u8],
        r: &CharacterRuntime,
        grade: usize,
    ) -> Result<()> {
        ensure!(
            data.len() == 26 && self.apocalypse.is_none(),
            "invalid Apocalypse data"
        );
        let [light, dark, buff_ms, laser_ms, interval, a, b, c, d, e, f]: [i32; 11] =
            std::array::from_fn(|i| u16::from_le_bytes([data[2 * i], data[2 * i + 1]]).into());
        ensure!(
            light > 0 && dark > 0 && laser_ms > 0 && interval > 0,
            "invalid Apocalypse parameters"
        );
        // 6A10BD 与 6A14B4 在决斗场直接传播 15h 的有效参数。
        let direct = r.resources.statuses.mode == 4;
        let rows: [ChangeStatus; 6] = std::array::from_fn(|i| {
            let raw = [a, b, c, d, e, f][i];
            crate::global::status::CreateChangeStatus(
                [
                    stat::STRENGTH,
                    stat::INTELLIGENCE,
                    stat::PHYSICAL_DEFENSE,
                    stat::MAGICAL_DEFENSE,
                    stat::ATTACK_SPEED,
                    stat::MOVE_SPEED,
                ][i],
                i >= 4,
                if i >= 4 {
                    raw as f32 * 0.1
                } else if direct {
                    raw as f32
                } else {
                    (f64::from(raw) * r.attributes.scaling(CATEGORIES[i])) as f32
                },
            )
        });
        self.attack
            .as_mut()
            .context("missing Apocalypse attack")?
            .damage = self.level as f32 * self.fixed_damage_scale;
        self.attack_enabled = false;
        self.apocalypse = Some(Box::new(Field {
            aura: CNRDAuraModule::new(
                ItemAura {
                    radius: light / 2,
                    change: rows[0].clone(),
                },
                None,
                None,
            ),
            rows,
            direct,
            diameters: [light, dark],
            buff_ms,
            laser_ms,
            finish_damage: u32::from_le_bytes(data[22..].try_into()?),
            started: now,
            hits: IntervalTimer::new(interval, -1, false, false),
            sparks: IntervalTimer::new([100, 50, 25][grade.min(2)], -1, true, true),
            slots: Vec::new(),
            grade: grade.min(2),
            beams: None,
            beam_angles: [[0.; 2]; 12],
            local: IsMyControlObject(r),
            flashes: Vec::new(),
            shake: None,
        }));
        self.received_state = None;
        self.apocalypse_state(APOCAL_APPEAR, now)
    }

    /// 6A13C0…6A15EB 只有状态 3 参加 578430。实际受体离开后仅撤销当前物件产生的六项。
    pub(super) fn scan_apocalypse(
        &mut self,
        now: i32,
        team: u16,
        actors: &[AuraActor],
        changes: &mut AuraChanges,
    ) {
        if self.received_state != Some(APOCAL_BUFF) {
            return;
        }
        let point = AuraActor {
            identity: self.local_identity(),
            position: self.position(),
            team,
            excluded: false,
        };
        let source = AuraSource {
            actor: changes.owner.unwrap_or(point.identity),
            object: Some((self.id, self.motion.spawn.at)),
        };
        let Some(field) = &mut self.apocalypse else {
            return;
        };
        if !field
            .aura
            .scan_field(now, 250, point, actors, false, GROUP, source, changes)
        {
            return;
        }
        for &target in &field.aura.members {
            changes.maintain_six(
                source,
                target,
                GROUP,
                |old| field.rows[0].value <= old,
                |scene| {
                    let mut rows = field.rows.clone();
                    if field.direct {
                        return rows;
                    }
                    for (row, category) in rows.iter_mut().zip(CATEGORIES) {
                        row.value = (f64::from(row.value) / scene.scaling(target, category)) as f32;
                    }
                    rows
                },
            );
        }
    }

    /// 577FF0 结束增益即停止向场景枚举该模块，无需等待激光和末击结束。
    pub(super) fn apocalypse_aura(&self) -> Option<&CNRDAuraModule> {
        self.apocalypse
            .as_deref()
            .filter(|_| self.received_state == Some(APOCAL_BUFF))
            .map(|f| &f.aura)
    }

    /// 6A1FE0…6A26AA 顺序切换阶段。同一状态重复到达不能重放攻击和音效，观察端也执行相同的装配。
    pub(super) fn apocalypse_state(&mut self, state: u8, now: i32) -> Result<()> {
        if !(APOCAL_APPEAR..=APOCAL_END).contains(&state) || self.received_state.map_or(APOCAL_APPEAR, |s| s + 1) != state {
            return Ok(());
        }
        let origin = self.position();
        let factory::Class::Apocalypse(res) = &self.definition.class else {
            anyhow::bail!("missing Apocalypse class")
        };
        let f = self
            .apocalypse
            .as_deref_mut()
            .context("missing Apocalypse field")?;
        f.started = now;
        f.flash(state, now, origin);
        f.layers(state, now, res, &mut self.attached, &mut self.random)?;
        if state == APOCAL_CHARGE {
            f.aura.members.clear();
        }
        if state >= APOCAL_LASER {
            let mut hit = res.clips[usize::from(state - APOCAL_LASER)].clone();
            hit.scale_boxes(f.diameters[1] as f32 * 0.0025);
            self.animation = Some(hit.start(now, 0.)?.clock);
            self.motion_path = Some(hit.path);
            if state == APOCAL_END {
                let mut finish = res.finish.clone();
                SetCurrentAttackPower(
                    &mut finish,
                    f.finish_damage as f32 * self.fixed_damage_scale,
                );
                self.attack = Some(finish);
            }
            self.history.reset_for_attack();
            self.attack_enabled = true;
        }
        if f.local {
            f.shake = match state {
                APOCAL_CHARGE | APOCAL_END => Some([5, 200]),
                APOCAL_LASER => Some([2, f.laser_ms]),
                _ => None,
            };
        }
        self.received_state = Some(state);
        match state {
            APOCAL_BUFF => self.play_motion_sound(10000, "APOCAL_BUFF_LOOP"),
            APOCAL_CHARGE => {
                self.stop_motion_sound();
                self.class_sound("APOCAL_FLASH");
            }
            APOCAL_LASER => {
                self.class_sound("APOCAL_LASER_SHOT");
                self.play_motion_sound(10000, "APOCAL_LASER_LOOP");
            }
            APOCAL_END => self.stop_motion_sound(),
            _ => {}
        }
        Ok(())
    }

    /// 6A19C0 的四次 +2A0 只由控制席发送。按 S5 清命中历史，末击以新 ATK 独立命中一次。
    pub(super) fn advance_apocalypse(
        &mut self,
        now: i32,
        effects: &mut Vec<WorldAnimation>,
    ) -> Result<Option<[i32; 2]>> {
        let factory::Class::Apocalypse(res) = &self.definition.class else {
            return Ok(None);
        };
        let state = self.received_state.context("missing Apocalypse state")?;
        let origin = self.position();
        let f = self
            .apocalypse
            .as_deref_mut()
            .context("missing Apocalypse field")?;
        let age = now.wrapping_sub(f.started);
        if state == APOCAL_APPEAR && age >= res.clips[3].clip.duration_ms() - 300 && f.flashes.is_empty() {
            f.flash(APOCAL_APPEAR, now, origin);
        }
        f.advance(
            state,
            age,
            now,
            res,
            &mut self.attached,
            &mut self.random,
            origin,
            effects,
        )?;
        let done = match state {
            APOCAL_APPEAR => age >= res.clips[3].clip.duration_ms(),
            APOCAL_BUFF => age >= f.buff_ms,
            APOCAL_CHARGE => age >= res.clips[40].clip.duration_ms(),
            APOCAL_LASER => {
                if f.hits.isOnEvent(now) {
                    self.history.reset_for_attack();
                }
                age >= f.laser_ms
            }
            APOCAL_END => self.animation.as_ref().is_some_and(|clock| IsEnd(clock)),
            _ => false,
        };
        if done && self.native_controls() {
            if state == APOCAL_END {
                self.destroy()?;
            } else {
                self.request_action(ActionTarget::Custom(usize::from(state - 1)), now)?;
            }
        }
        Ok(self.apocalypse.as_deref_mut().and_then(|f| f.shake.take()))
    }
}
