//! 723556 量子爆弹和 72260D FM-92 刺弹炮。预警、弹体和子弹各自保存网络身份。
use crate::character::casting::args as cast_arg;
use crate::character::state::CastingStyle;
use crate::global::skill::GetSkillLevel;
use crate::character::movement_control::RateSource;
use crate::global::animation::GetCurrentAnimation;
use crate::global::object::{GetDirection, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetLevelData, GetPower, GetSkill};
use crate::global::state::AddSetStatePacketActiveObject;
use super::*;
use crate::character::skill_control::PlayerSkillValues;
use crate::{
    action::{Key, Kind, Number},
    character::{
        casting::Casting, input::CharacterInputBindings, skill_use::SkillUseOptions,
        state::CastingPhase,
    },
    jobs::gunner::{launcher, launcher_laser::Layers},
    passive_object::{MonsterWarning, moving},
};
use dnf_protocol::peer::{ParticleMovement, WarningData};
use dnf_pvf::particle::ParticleDocument;
use std::ops::Range;
pub(super) use crate::jobs::constants::gunner::STINGER;
pub(crate) use crate::jobs::constants::gunner::URANIUM;
type Packet = PassiveObjectPacket<ParticleMovement>;

/// 683DAB…683F94 的分离参数由创建瞬间快照保存。接收席逐枚核对编号，不按本机按键产生子弹。
struct Stinger {
    id: u32,
    count: u8,
    started_at: i32,
    max_time: i32,
    split: bool,
    right: bool,
    child: Vec<u8>,
    received: BTreeSet<i32>,
    center: Option<[i32; 3]>,
}

pub(super) struct Bombs {
    layers: Layers,
    warning: MonsterWarning,
    uranium: Arc<ObjectDefinition>,
    main: Arc<ObjectDefinition>,
    sub: Arc<ObjectDefinition>,
    muzzle: [i32; 2],
    main_ptl: Arc<ParticleDocument>,
    sub_ptl: Arc<ParticleDocument>,
    disjoint: Arc<GraphicSource>,
    effect: EffectClip,
    flashed: bool,
    shots: Vec<Stinger>,
    // 接收席同样在 05 的出手阶段读取技能修正。后续 15 的延迟不应让增益状态改写已发弹体。
    awaiting_main: Option<Box<Packet>>,
    awaiting_warning: Option<(WarningData, Vec<u8>)>,
}
impl Bombs {
    /// 70F310 选 21、22 和武器目录 4，717C2A 另走通用施法与准星。
    pub(super) fn load(a: &Archive, r: &mut CharacterRuntime, female: bool) -> Result<Self> {
        for i in [21, 22] {
            r.resources.motions.load_extra(a, i, r.resources.now_ms)?;
        }
        r.load_gunner_target_cursor(a)?;
        let [draw_a, draw_b, shoot_a, shoot_b] = if female {
            [
                "character/gunner/effect/animation/subweapon/stinger/atuponce1a.ani",
                "character/gunner/effect/animation/subweapon/stinger/atuponce1b.ani",
                "character/gunner/effect/animation/subweapon/stinger/atuponce2a.ani",
                "character/gunner/effect/animation/subweapon/stinger/atuponce2b.ani",
            ]
        } else {
            [
                "character/gunner/effect/animation/subweapon/stinger/uponce1a.ani",
                "character/gunner/effect/animation/subweapon/stinger/uponce1b.ani",
                "character/gunner/effect/animation/subweapon/stinger/uponce2a.ani",
                "character/gunner/effect/animation/subweapon/stinger/uponce2b.ani",
            ]
        };
        let layers = Layers::load(
            a,
            &[
                draw_a,
                draw_b,
                shoot_a,
                shoot_b,
                "character/gunner/effect/animation/subweapon/stinger/shoot1.ani",
                "character/gunner/effect/animation/subweapon/stinger/shoot2normal.ani",
                "character/gunner/effect/animation/subweapon/stinger/shoot2dodge.ani",
            ],
        )?;
        Ok(Self {
            layers,
            warning: MonsterWarning::load(a, &[0, 0, 200, 12].map(Number::Fixed))?,
            uranium: ObjectDefinition::load(a, 22206)?.into(),
            main: ObjectDefinition::load(a, if female { 22260 } else { 22240 })?.into(),
            sub: ObjectDefinition::load(a, if female { 22261 } else { 22241 })?.into(),
            // 70F9ED 与 71D570 用同一组炮口偏移，屏幕纵轴与世界 Z 反向。
            muzzle: if female { [2, 11] } else { [0; 2] },
            main_ptl: moving::load_motion(a, "character/gunner/particle/subweapon/stinger.ptl")?,
            sub_ptl: moving::load_motion(
                a,
                if female {
                    "passiveobject/character/gunner/particle/atstingersub.ptl"
                } else {
                    "passiveobject/character/gunner/particle/stingersub.ptl"
                },
            )?,
            disjoint: crate::global::particle::CreateParticleCreater(
                a,
                "passiveobject/character/gunner/particle/stingerdisjoint.ptl",
            )?,
            effect: EffectClip::load(
                a,
                "passiveobject/character/gunner/animation/stinger/maindisjointeffect2.ani",
            )?,
            flashed: false,
            shots: vec![],
            awaiting_main: None,
            awaiting_warning: None,
        })
    }
    /// 717DEB…717E98 的 BYTE、WORD、WORD、WORD，不对命中列提前套用潜能爆发。
    fn warning_data(
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        x: i32,
        y: i32,
    ) -> Result<(WarningData, Vec<u8>)> {
        let s = GetSkill(&r.skills, URANIUM)
            .filter(|s| s.level > 0)
            .context("unlearned UraniumBomb")?;
        let direction = u8::from(GetDirection(&r.resources) == MovementDirection::Right);
        let mut data = vec![direction];
        for value in [
            GetPower(s, 6, Some(m)),
            launcher::power(r, GetPower(s, 0, Some(m))),
            GetLevelData(s, 5, s.level, Some(m)),
        ] {
            data.extend((value as u16).to_le_bytes());
        }
        Ok((
            WarningData {
                index: 22206,
                level: s.level,
                position: [x as i16, y as i16, GetIntData(s, 1, Some(m)) as i16],
                direction,
                speed: 200,
            },
            data,
        ))
    }

    /// 717EEF 选点标记是 48012 的模式 12，实际弹体在 6CBEB9 创建。
    fn warn(
        &self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        header: WarningData,
        data: Vec<u8>,
        peer: Option<[u16; 2]>,
    ) -> Result<()> {
        let pos = header.position.map(i32::from);
        self.warning.install_parameters(
            w,
            r.network_identity,
            r.network_identity.map(Key::Character),
            [pos[0], pos[1]],
            pos,
            header.direction == 1,
            self.uranium.clone(),
            None,
            header.level,
            data,
            r.resources.now_ms,
            peer,
        )?;
        Ok(())
    }

    /// 70FA84…70FB77 先用百分比反算固定基数，再对百分比应用潜能爆发。命中修正非零才追加浮点。
    fn main_packet(&self, r: &CharacterRuntime, m: &mut SkillModifierChain) -> Result<Packet> {
        let s = GetSkill(&r.skills, STINGER)
            .filter(|s| s.level > 0)
            .context("unlearned Stinger")?;
        let percent = GetAttackBonusRate(s, 0, Some(m));
        let parameter = crate::jobs::basic::normalized_power(percent, GetPower(s, 1, Some(m)))
            .context("invalid Stinger attack ratio")?;
        let mut data = (launcher::bonus(launcher::attack_rate(r, m, STINGER), percent) as i16)
            .to_le_bytes()
            .to_vec();
        data.extend((GetLevelData(s, 2, s.level, Some(m)) as i16).to_le_bytes());
        let count = u8::try_from(GetIntData(s, 4, Some(m)))?;
        ensure!(count > 0, "missing Stinger sub count");
        data.push(count);
        for col in [2, 3] {
            data.extend(u16::try_from(GetIntData(s, col, Some(m)))?.to_le_bytes());
        }
        let aim = launcher::accuracy(r);
        if aim != 0. {
            data.extend((-aim).to_le_bytes());
        }
        let [x, y, z] = r.position();
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        let [dx, dy] = self.muzzle;
        let sign = if right { 1 } else { -1 };
        let pos = [x + sign * (121 + dx), y - 1, z + 163 - dy];
        Ok(Packet {
            owner: r.network_identity.unwrap_or([u16::MAX, 0]),
            identity: [u16::MAX, 0],
            secondary: [u16::MAX, 0],
            index: u16::try_from(self.main.index)?,
            parameter,
            motion: moving::movement(&self.main_ptl, pos, right)?,
            data,
        })
    }

    /// 4FA610 在首次更新前安装完整 PTL、父角色和原生构造参数，两席共用。
    fn spawn(
        w: &mut ObjectWorld,
        r: &CharacterRuntime,
        def: Arc<ObjectDefinition>,
        doc: Arc<ParticleDocument>,
        packet: Packet,
        peer: bool,
    ) -> Result<u32> {
        let id = crate::global::projectile::AddObject(w,
            ObjectSpawn {
                definition: def,
                level: packet.parameter,
                master: r.network_identity.map(Key::Character),
            },
            Some(doc),
            moving::initial_motion(&packet.motion, r.resources.now_ms),
            false,
            peer.then_some((packet.identity[0], Some(packet.identity[1]))),
        )?;
        let o = w
            .instances
            .iter_mut()
            .find(|v| v.id == id)
            .context("missing Stinger object")?;
        o.start_stinger(&packet.data)?;
        if !peer && r.network_identity.is_some() {
            o.particle_creation = Some(Box::new(packet));
        }
        Ok(id)
    }

    /// 683DCD…683E3A 子弹只继承固定攻击、百分比修正、浮空和可选命中修正。
    fn fire(
        &mut self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        p: Packet,
        peer: bool,
    ) -> Result<()> {
        let mut child = p.parameter.to_le_bytes().to_vec();
        child.extend_from_slice(&p.data[..4]);
        child.extend_from_slice(&p.data[9..]);
        let count = p.data[4];
        let max_time = u16::from_le_bytes([p.data[7], p.data[8]]).into();
        let right = p.motion.right;
        let id = Self::spawn(w, r, self.main.clone(), self.main_ptl.clone(), p, peer)?;
        self.shots.push(Stinger {
            id,
            child,
            count,
            started_at: r.resources.now_ms,
            right,
            max_time,
            split: false,
            received: BTreeSet::new(),
            center: None,
        });
        Ok(())
    }

    /// 683E8A…683F91 每枚改变重力和水平角，后续施放始终从原 PTL 重新开始。
    fn sub_motion(ptl: &ParticleDocument, female: bool, count: u8, i: i32) -> ParticleDocument {
        let mut doc = ptl.clone();
        let step = 360 / i32::from(count);
        doc.rotation[0] = 90 + step / 3 + step * i;
        if female {
            // 683EDF…683F24 针对 ATStingerSub.ptl 的首段 X 速度和重力交错散射。
            let odd = i % 2 != 0;
            doc.axes[0].first[0] += if odd { 20 } else { -140 };
            doc.gravity -= 70 * (i / 2 + if odd { 4 } else { 0 });
        } else {
            doc.gravity -= 150 * i;
        }
        doc
    }
}

impl Heavy {
    /// 723556…723696 只在站立或奔跑进入，准备和出手两段均用速度来源三。
    pub(in crate::jobs) fn process_uranium(
        &self,
        c: &CommonActionControl,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
    ) -> Result<bool> {
        if self.bombs.is_none()
            || !basic::ground_skill_allowed(c)
            || c.state == CharacterState::NormalAttack
            || input.match_skill(URANIUM)?.is_none()
            || !input.use_skill(URANIUM, SkillUseOptions::STANDARD)?
        {
            return Ok(false);
        }
        let prepare = input.static_skill_data(URANIUM, 2)?;
        let release = input.static_skill_data(URANIUM, 0)?;
        Ok(AddSetStatePacketActiveObject(
            queue,
            CharacterState::Casting,
            vec![cast_arg::PREPARING, cast_arg::NORMAL, URANIUM, prepare, release, 1, cast_arg::JUMP_ATTACK, cast_arg::JUMP_ATTACK],
            1,
            true,
        ))
    }

    /// 723556 量子爆弹只有已装入主体和炸弹资源时才能建立准星。
    pub(in crate::jobs::gunner) fn validate_uranium(
        &self, r: &CharacterRuntime, args: &[i32], m: &mut SkillModifierChain,
    ) -> Result<()> {
        ensure!(self.bombs.is_some(), "missing UraniumBomb");
        let s = GetSkill(&r.skills, URANIUM)
            .filter(|s| s.level > 0)
            .context("unlearned UraniumBomb")?;
        if args != [cast_arg::CASTING] {
            ensure!(
                args
                    == [
                        cast_arg::PREPARING,
                        cast_arg::NORMAL,
                        URANIUM,
                        crate::global::skill::GetIntData(s, 2, Some(m)),
                        crate::global::skill::GetIntData(s, 0, Some(m)),
                        1,
                        cast_arg::JUMP_ATTACK,
                        cast_arg::JUMP_ATTACK
                    ],
                "invalid UraniumBomb preparation"
            );
        }
        Ok(())
    }

    /// 717C2A…717EEF 本机建立准星，出手时取 APC 实际目标或准星当前坐标。
    pub(in crate::jobs) fn cast_uranium(
        &mut self,
        r: &mut CharacterRuntime,
        cast: Casting,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        let bombs = self.bombs.as_mut().context("missing UraniumBomb")?;
        let s = &r.skills.skills[&URANIUM];
        let [x, y, _] = r.position();
        let dx = GetIntData(s, 3, Some(m));
        let x = x + if GetDirection(&r.resources) == MovementDirection::Right {
            dx
        } else {
            -dx
        };
        let apc = w
            .action_scene()
            .iter()
            .find(|v| v.network == r.network_identity && v.kind == Kind::Apc);
        if cast.phase == CastingPhase::Preparing {
            bombs.awaiting_warning = None;
            r.resources.play(if self.female {
                "R_FG_BIGBOMB"
            } else {
                "R_GN_URANIUM"
            });
            if IsMyControlObject(r) && apc.is_none() {
                let rate = r.movement.animation_rate;
                let sx = GetIntData(s, 4, Some(m)).wrapping_mul(rate) / 1000;
                let sy = GetIntData(s, 5, Some(m)).wrapping_mul(rate) / 1000;
                r.AddAimPointMark(x, y, sx, sy, 0)?;
            }
        } else if cast.phase == CastingPhase::Casting {
            if !IsMyControlObject(r) {
                bombs.awaiting_warning = Some(Bombs::warning_data(r, m, x, y)?);
            } else {
                let [x, y] = r.aim_point(w.action_scene(), apc, [x, y]);
                r.RemoveAimPointMark();
                if w.permits_creation(r.network_identity.map(Key::Character), 48012) {
                    let (header, data) = Bombs::warning_data(r, m, x, y)?;
                    bombs.warn(r, w, header, data, None)?;
                }
            }
        }
        Ok(())
    }

    /// 70F4B1 保留 S0 完整时长，主体按 S0 减 100 和攻速变速，切换射击仍比较原始状态时钟。
    pub(super) fn enter_stinger(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        m: &mut SkillModifierChain,
        e: &mut PlayerEffects,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        let b = self.bombs.as_mut().context("missing Stinger")?;
        let draw = match entry.arguments.as_slice() {
            [STINGER, DRAW_WEAPON] => true,
            [STINGER, ADVANCE_WEAPON] if self.skill == STINGER && self.stage == Stage::Draw => false,
            _ => anyhow::bail!("invalid Stinger phase"),
        };
        ensure!(
            GetSkillLevel(&r.skills, STINGER) > 0,
            "unlearned Stinger"
        );
        self.skill = STINGER;
        self.stage = if draw { Stage::Draw } else { Stage::Firing };
        basic::begin_extra(r, if draw { 21 } else { 22 }, None)?;
        let s = &r.skills.skills[&STINGER];
        self.max_time = GetIntData(s, i32::from(!draw), Some(m));
        let rate = if draw {
            ensure!(self.max_time > 100, "invalid Stinger draw");
            let duration = GetCurrentAnimation(&r.resources.motions)
                .context("missing Stinger body")?
                .1
                .clip
                .duration_ms();
            draw_rate(
                duration,
                self.max_time - 100,
                r.resources.attributes.jump_attack_speed,
            )
        } else {
            1000
        };
        r.movement.SetStaticSpeedInfo([RateSource::Fixed as i32; 2],
            [1000, rate],
            [1.; 2],
            &mut r.physics,
            &mut r.resources,
        )?;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        basic::directions(r, [MovementDirection::Stopped; 2])?;
        basic::finish_motion(r, entry)?;
        b.layers
            .weapon_for_job(r, e, if draw { 0 } else { 2 }, self.female)?;
        b.awaiting_main = None;
        if draw {
            launcher::draw_attack(
                r,
                m,
                &self.draw_atk,
                STINGER,
                [&b.layers.clips[0], &b.layers.clips[1]],
            )?;
            b.flashed = false;
            self.attach_draw(r, e, STINGER, true, 0)?;
            r.resources.play(if self.female {
                "FG_LANCER"
            } else {
                "GN_STINGER"
            });
        } else {
            b.layers.attach(r, e, 5, 1, b.muzzle, false)?;
            b.layers.attach(r, e, 6, 2, b.muzzle, false)?;
            if !IsMyControlObject(r) {
                b.awaiting_main = Some(Box::new(b.main_packet(r, m)?));
            } else if w.permits_creation(r.network_identity.map(Key::Character), b.main.index) {
                let p = b.main_packet(r, m)?;
                b.fire(r, w, p, false)?;
            }
            r.resources.play("STINGER_SHOT");
        }
        Ok(())
    }

    /// 71D53E 首次达到 S0−70 才挂 Shoot1，722635 与 722661 均不用主体结束标志。
    pub(super) fn advance_stinger(
        &mut self,
        r: &mut CharacterRuntime,
        e: &mut PlayerEffects,
    ) -> Result<()> {
        let t = ChargeTime::elapsed(&r.resources);
        let b = self.bombs.as_mut().context("missing Stinger")?;
        b.layers.inherit_speed(r, e)?;
        if self.stage == Stage::Draw && !b.flashed && t >= self.max_time - 70 {
            b.layers.attach_effect(r, e, 4, 1, b.muzzle, false)?;
            b.flashed = true;
        }
        if IsMyControlObject(r) && t >= self.max_time {
            if self.stage == Stage::Draw {
                AddSetStatePacketActiveObject(&mut r.queue, state(), vec![STINGER, ADVANCE_WEAPON], 0, true);
            } else {
                AddSetStatePacketActiveObject(
                    &mut r.queue,
                    CharacterState::Standing,
                    vec![],
                    0,
                    true,
                );
            }
        }
        Ok(())
    }

    /// 6FFA00 中断出手后仍有最短分离时间，不能销毁已发射对象。
    pub(super) fn leave_stinger(&mut self, w: &mut ObjectWorld, e: &mut PlayerEffects) {
        if let Some(b) = &mut self.bombs {
            b.layers.clear(e);
            b.awaiting_main = None;
            for shot in &b.shots {
                if let Some(o) = w.instances.iter_mut().find(|o| o.id == shot.id) {
                    o.stinger_release(true);
                }
            }
        }
    }

    /// 706365 把本次实际的两层武器交给角色穿戴层合并。
    pub(super) fn stinger_slots(&self) -> Range<usize> {
        let Some(slots) = self.bombs.as_ref().and_then(|b| b.layers.slots.as_ref()) else {
            return 0..0;
        };
        let first = slots.start + 2 * usize::from(self.stage == Stage::Firing);
        first..first + 2
    }

    /// 683B7C 物件自行计时，拔枪期间不累计到分离上限。
    pub(super) fn stinger_hold(&self, r: &CharacterRuntime) -> SkillHold {
        if self.skill != STINGER || self.stage == Stage::Idle {
            return SkillHold::default();
        }
        if self.stage == Stage::Draw {
            return SkillHold::active(0, 0);
        }
        let Some(shot) = self.bombs.as_ref().and_then(|b| b.shots.last()) else {
            return SkillHold::default();
        };
        // 683B28 从物件的状态时钟取值。角色受击停顿不能缩短已飞行的时间。
        let age = r.resources.now_ms.wrapping_sub(shot.started_at);
        if !shot.split && age < shot.max_time {
            SkillHold::active(age, shot.max_time)
        } else {
            SkillHold::default()
        }
    }

    /// 6FFA3E 从原绑定组直接取值，人物受击停顿时物件仍会独立推进。
    pub(in crate::jobs) fn update_stinger_input(
        &self,
        r: &CharacterRuntime,
        bindings: &CharacterInputBindings,
        held: &BTreeSet<i32>,
        w: &mut ObjectWorld,
    ) {
        let Some(b) = &self.bombs else { return };
        if !IsMyControlObject(r) || b.shots.is_empty() {
            return;
        }
        let release = r.hp.dead
            || self.skill != STINGER
            || self.stage != Stage::Firing
            || !self.charge.isDownSkillLastKey(bindings, held, &r.resources);
        for shot in &b.shots {
            if let Some(o) = w.instances.iter_mut().find(|o| o.id == shot.id) {
                o.stinger_release(release);
            }
        }
    }

    /// 683C13 分离附层结束后才抛出子弹。视觉粒子与战斗 PTL 分开，观察席不再发射。
    pub(in crate::jobs) fn disjoin_stinger(
        &mut self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        scene: &mut ParticleScene,
    ) -> Result<()> {
        let Some(b) = &mut self.bombs else {
            return Ok(());
        };
        b.shots.retain(|shot| {
            w.instances
                .iter()
                .any(|o| o.id == shot.id && !o.dead && o.definition.index == b.main.index)
        });
        for shot in &mut b.shots {
            let Some(o) = w.instances.iter_mut().find(|o| o.id == shot.id) else {
                continue;
            };
            shot.split = o.stinger_splitting();
            if !o.take_stinger_split() {
                continue;
            }
            let pos = o.position();
            let now = r.resources.now_ms;
            scene.emit_at(&b.disjoint, pos, shot.right, now)?;
            w.effects.push(b.effect.CreateDrawOnlyObject(now, pos, shot.right)?);
            if !IsMyControlObject(r)
                || !w.permits_creation(r.network_identity.map(Key::Character), b.sub.index)
            {
                continue;
            }
            for i in 0..i32::from(shot.count) {
                let doc = Bombs::sub_motion(&b.sub_ptl, self.female, shot.count, i);
                let p = Packet {
                    owner: r.network_identity.unwrap_or([u16::MAX, 0]),
                    identity: [u16::MAX, 0],
                    secondary: [u16::MAX, 0],
                    index: u16::try_from(b.sub.index)?,
                    parameter: i,
                    motion: moving::movement(&doc, pos, shot.right)?,
                    data: shot.child.clone(),
                };
                Bombs::spawn(w, r, b.sub.clone(), Arc::new(doc), p, false)?;
            }
        }
        Ok(())
    }

    /// 45 进入新的准备或离开施法时撤销瞄准点，出手段保留预警。
    pub(in crate::jobs) fn leave_uranium(
        &self,
        r: &mut CharacterRuntime,
        next: Option<&Casting>,
    ) {
        if r.casting.is_some_and(|c| c.item_style == CastingStyle::Normal && c.skill == URANIUM)
            && next.is_none_or(|c| c.phase == CastingPhase::Preparing)
        {
            r.RemoveAimPointMark();
        }
    }

    /// 先清分离、预警资格，再按旧动作检查激光蓄力，站立仍由角色确认。
    pub(in crate::jobs) fn clear_room(&mut self, r: &CharacterRuntime) -> bool {
        self.reset_bombs(r) || self.laser_active()
    }

    /// 换房清除上个房间的绑定、分离和接收资格，准备中的动作交给公共退出入口。
    pub(in crate::jobs) fn reset_bombs(&mut self, r: &CharacterRuntime) -> bool {
        if let Some(b) = &mut self.bombs {
            b.shots.clear();
            b.awaiting_main = None;
            b.awaiting_warning = None;
        }
        self.skill == STINGER && self.stage != Stage::Idle
            || r.casting.is_some_and(|c| c.skill == URANIUM)
    }

    /// 94500B 预警和母弹只接受一次，子弹按母弹的快照和编号核验。权威坐标取发送端。
    pub(in crate::jobs) fn receive_bomb(
        &mut self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        body: &[u8],
        seat: u8,
    ) -> Result<bool> {
        let Some(b) = &mut self.bombs else {
            return Ok(false);
        };
        if IsMyControlObject(r) || r.network_identity.is_none() {
            return Ok(false);
        }
        let valid = |id: [u16; 2]| {
            id[0] == passive_network(seat)
                && id[1] != u16::MAX
                && !w.instances.iter().any(|o| o.network_identity() == Some(id))
        };
        if let Ok(p) = StationaryObjectPacket::<31>::decode_body(body) {
            let Some((mut header, ref data)) = b.awaiting_warning else {
                return Ok(false);
            };
            if !valid(p.identity)
                || p.owner != r.network_identity
                || p.index != 48012
                || p.parameter != 12
                || p.position[2] != 0
            {
                return Ok(false);
            }
            header.position[..2].copy_from_slice(&p.position[..2]);
            if p.direction != (header.direction == 1).into()
                || header.with_additional_data(None, data) != p.data
            {
                return Ok(false);
            }
            b.warn(r, w, header, data.clone(), Some(p.identity))?;
            b.awaiting_warning = None;
            return Ok(true);
        }
        let Ok(p) = Packet::decode_particle(body) else {
            return Ok(false);
        };
        if !valid(p.identity) || Some(p.owner) != r.network_identity || p.secondary != [u16::MAX, 0]
        {
            return Ok(false);
        }
        match p.index {
            id if u32::from(id) == b.main.index => {
                let Some(expected) = &b.awaiting_main else {
                    return Ok(false);
                };
                // 70FBC2…70FBE8 由控制席写入枪口 XYZ，944F0D→521FF4 按 15 的三轴落位。
                // 05 [75,1] 不含坐标，观察席的 04 插值不能替代发射点。其余运动字段仍逐项校验。
                if !p.matches_creation(expected) {
                    return Ok(false);
                }
                b.fire(r, w, p, true)?;
                b.awaiting_main = None;
                Ok(true)
            }
            id if u32::from(id) == b.sub.index => {
                for shot in &mut b.shots {
                    if !(0..i32::from(shot.count)).contains(&p.parameter)
                        || shot.received.contains(&p.parameter)
                        || shot.child != p.data
                        || shot.center.is_some_and(|v| v != p.motion.position)
                        || !w
                            .instances
                            .iter()
                            .any(|o| o.id == shot.id && o.stinger_splitting())
                    {
                        continue;
                    }
                    let doc = Bombs::sub_motion(&b.sub_ptl, self.female, shot.count, p.parameter);
                    if moving::movement(&doc, p.motion.position, shot.right)? != p.motion {
                        continue;
                    }
                    let (i, pos) = (p.parameter, p.motion.position);
                    Bombs::spawn(w, r, b.sub.clone(), Arc::new(doc), p, true)?;
                    shot.received.insert(i);
                    shot.center = Some(pos);
                    return Ok(true);
                }
                Ok(false)
            }
            _ => Ok(false),
        }
    }
}

#[cfg(test)]
#[path = "bomb_test.rs"]
mod tests;
