//! 80A2E0、80D5C0、80AA20 与 812B20 的显示消费者，共用原 ANI、PTL 和场景绘制器。
use crate::global::animation::{GetAnimationFrameIndex, IsEnd, ProcAnimation};
use crate::global::attack::GetAttackType;
use super::*;
use crate::character::super_armor;
use crate::particle_scene::ParticleParent;
use crate::{particle::Emitter, particle_scene::GraphicSource, passive_object::EffectClip};
use crate::dungeon::battle::trace::History;

// 813C94 独立清空斧兵的缓存槽，80E3EF 仅在首个使用该槽的动作分配。
const ATTACK_ARMOR: i32 = 0x3104;

pub(super) struct Resources {
    title: Option<EffectClip>,
    haste: Option<EffectClip>,
    ground: Option<Arc<GraphicSource>>,
    pub(super) dust: Arc<GraphicSource>,
    spark: EffectClip,
    quake: Option<[EffectClip; 2]>,
    camouflage: [EffectClip; 2],
    pub broken: Arc<GraphicSource>,
    attack_armor: Option<(usize, Arc<GraphicSource>)>,
}
#[derive(Default)]
pub(super) struct Instance {
    title: Option<CNRDAnimation>,
    haste: Option<CNRDAnimation>,
    ground: Option<Emitter>,
    traces: History,
    tint_offset: [i32; 2],
    hidden: bool,
    transition: Option<(usize, CNRDAnimation)>,
    next_dust: i32,
    attack_dust: bool,
    armor: super_armor::SuperArmorAppendages,
    armor_scale: f32,
    armor_parent: Option<ParticleParent>,
    walking: bool,
    pursuing: bool,
}

impl Resources {
    /// 路径均来自同版本构造器的 UTF-16 常量，破甲粒子仍相对 soldier 目录解析。
    pub(super) fn load(pvf: &Archive, id: u16) -> Result<Self> {
        let title = match id {
            50064 => Some("equipment/character/common/title/titleanimation/ksguard_flame.ani"),
            50065 => Some("equipment/character/common/title/titleanimation/ksguard_wind.ani"),
            id if native_rtti::guard_block(id) => Some("equipment/character/common/title/titleanimation/ksguard_protection.ani"),
            50067 => Some("equipment/character/common/title/titleanimation/ksguard_ice.ani"),
            50068 => Some("equipment/character/common/title/titleanimation/ksguard_light.ani"),
            _ => None,
        }
        .map(|p| EffectClip::load(pvf, p))
        .transpose()?;
        Ok(Self {
            title,
            haste: (id == 50065)
                .then(|| EffectClip::load(pvf, "common/activestatus/animation/haste.ani"))
                .transpose()?,
            ground: (id == 50064)
                .then(|| crate::global::particle::CreateParticleCreater(pvf, "monster/soldier/particle/trackingfire.ptl"))
                .transpose()?,
            dust: crate::global::particle::CreateParticleCreater(pvf, "common/commoneffect/particle/dustmove.ptl")?,
            // 813C94 清空 +3104，80E3EF 按需构造的 CNSuperArmor 使用 5BBC07 的原资源。
            attack_armor: (id == 701)
                .then(|| crate::global::particle::CreateParticleCreater(pvf, super_armor::BREAK_PARTICLE).map(|source| (2, source)))
                .transpose()?,
            spark: EffectClip::load(pvf, "character/swordman/effect/animation/guard/spark.ani")?,
            quake: if id == 711 {
                Some([
                    EffectClip::load(pvf, "passiveobject/common/animation/earthquake.ani")?,
                    EffectClip::load(pvf, "passiveobject/common/animation/earthquakering.ani")?,
                ])
            } else {
                None
            },
            // 80C501、80CB31 的斧兵和勒格恩都指定 E6C3A0，天之驱逐者 80C6B1 指定 E6C3E8。
            broken: crate::global::particle::CreateParticleCreater(pvf, match id {
                701 | 704 => "monster/soldier/particle/axeexpellerbrokenparts.ptl",
                702 => "monster/soldier/particle/heavenexpellerbrokenparts.ptl",
                _ => "monster/soldier/particle/expellerbrokenparts.ptl",
            })?,
            camouflage: [
                EffectClip::load(pvf, crate::character::equipment_effects::buff::CAMOUFLAGE)?,
                EffectClip::load(pvf, crate::character::equipment_effects::buff::DECAMOUFLAGE)?,
            ],
        })
    }
}
impl Instance {
    /// 每个骑士持有自己的称号及加速动画时钟，素材模板可共享。
    pub(super) fn new(r: &Resources, now: i32) -> Result<Self> {
        Ok(Self {
            title: r.title.as_ref().map(|a| a.start(now)).transpose()?,
            haste: r.haste.as_ref().map(|a| a.start(now)).transpose()?,
            traces: History::new(now),
            ..Default::default()
        })
    }
}
impl Monster {
    /// 80E3C6 与 80E45D 用同一个原始攻击槽挂接、解除 CNSuperArmor，未修改 [stuck resistance]。
    pub(in crate::dungeon::battle) fn knight_attack_armor(&self) -> bool {
        let State::Attack(i) = self.state else {
            return false;
        };
        self.data
            .knight
            .as_ref()
            .and_then(|k| k.visual.attack_armor.as_ref())
            .is_some_and(|(slot, _)| self.data.skills[i].index == *slot)
    }

    /// 5BB7B0 的 +21D4 脉冲独立于 ANI 自身声明的霸体帧。
    pub(in crate::dungeon::battle) fn knight_armor_scale(&self) -> Option<f32> {
        self.knight_attack_armor()
            .then(|| self.knight.as_ref().unwrap().visual.armor_scale)
    }

    /// 809F75、80B715 和 80E370 只在状态边沿更换声组或附加。两端各自由同一个动作实例驱动。
    pub(in crate::dungeon::battle) fn sync_soldier_effects(
        &mut self,
        player: &mut PlayerCharacter,
        now: i32,
    ) -> Result<()> {
        let active = self.hp > 0 && !self.acknowledged && !self.soldier_sleeping();
        let walking = active
            && matches!(self.state, State::Moving | State::Waiting)
            && !self.knight_defending()
            && State::ground(self.walking_velocity) == State::Moving;
        let armor = active && self.knight_attack_armor();
        let v = &mut self.knight.as_mut().unwrap().visual;
        if walking != v.walking {
            self.native
                .sound_groups
                .push((16, walking.then_some("AMOR_AMB_LOOP")));
            v.walking = walking;
        }
        if !active {
            self.stop_soldier_audio();
        }
        let Some((_, source)) = self
            .data
            .knight
            .as_ref()
            .unwrap()
            .visual
            .attack_armor
            .as_ref()
        else {
            return Ok(());
        };
        let position = self.position();
        let height = self.hit_height();
        let v = &mut self.knight.as_mut().unwrap().visual;
        if let Some(parent) = &v.armor_parent {
            parent.set(position);
        }
        if armor != v.armor.active(ATTACK_ARMOR) {
            if armor {
                v.armor
                    .attach(Some(ATTACK_ARMOR), 0, 0, false, now, 0, vec![]);
            } else {
                v.armor.remove_cached(ATTACK_ARMOR);
            }
        }
        let (attached, removed, scale) = v.armor.advance_monster(now);
        v.armor_scale = scale;
        self.native
            .sounds
            .extend(std::iter::repeat_n("SUPERARMOR", attached));
        if removed != 0 && active && player.particles.quality != 2 {
            let parent = v
                .armor_parent
                .get_or_insert_with(|| ParticleParent::new(position.into()));
            for _ in 0..removed {
                super_armor::emit_break(&mut player.particles, source, parent, height, now)?;
            }
        }
        Ok(())
    }

    /// 80B715…80B775 在基础 AI 后、派生模式跳表之前检查模式 5。重复检查不重启同组声音。
    pub(in crate::dungeon::battle) fn soldier_pursuit_sound(&mut self) {
        let pursuing = self.native_ai_mode.mode == 5;
        let v = &mut self.knight.as_mut().unwrap().visual;
        if pursuing != v.pursuing {
            if let (_, Some(tag)) = ai_sound::soldier_sounds(self.info.monster_index) {
                self.native.sound_groups.push((17, pursuing.then_some(tag)));
            }
            v.pursuing = pursuing;
        }
    }

    /// 退出战斗对象时也停止 809FB3 与 80B76F 已开启的组，未启用的组无通知。
    pub(super) fn stop_soldier_audio(&mut self) {
        let v = &mut self.knight.as_mut().unwrap().visual;
        if std::mem::take(&mut v.walking) {
            self.native.sound_groups.push((16, None));
        }
        if std::mem::take(&mut v.pursuing) {
            self.native.sound_groups.push((17, None));
        }
    }

    /// 80F1D0 每次更新检查当前帧。+3044 只控制扬尘，不能用它限制第 1 帧的连续速度写入。
    pub(in crate::dungeon::battle) fn knight_attack_frame(
        &mut self,
        now: i32,
        controller: bool,
        entered: &mut Vec<usize>,
    ) -> Result<()> {
        let State::Attack(i) = self.state else {
            return Ok(());
        };
        let slot = self.data.skills[i].index;
        if GetAnimationFrameIndex(&self.animation) == Some(1) && !self.soldier_legs_broken() {
            let hammer = self.info.monster_index == 711;
            let speed = match slot {
                // 811924、811970 为父类两槽赋值。80F7E6 只在天之驱逐者的槽 1 调用 +704。
                1 if self.info.monster_index == 702 => 2000,
                _ if self.info.monster_index == 702 => 0,
                0 if expeller_start(self.info.monster_index).is_some() => 700,
                1 if expeller_start(self.info.monster_index).is_some() => 1000,
                0 => {
                    if hammer {
                        1000
                    } else {
                        900
                    }
                }
                1 => {
                    if hammer {
                        1600
                    } else {
                        1400
                    }
                }
                4 if hammer => self.data.knight.as_ref().unwrap().ints[13],
                _ => 0,
            };
            if speed != 0 {
                let deceleration = if slot == 1 { 3000 } else { 2000 };
                // 80F272…80F2C5 未断腿时清纵轴并以来源 2 同步移动和动画倍率，再请求面向。
                // 锤王槽 4 独立于 +704，保留原有的固定倍率。
                if slot <= 1 {
                    let rate = self.attack_rate();
                    let percent = crate::character::movement_control::animation_speed_percent(rate);
                    entered.extend(self.animation.setSpeedRate(percent, now)?);
                    if controller {
                        self.start_horizontal_slide_at_rate(self.right, speed, deceleration, rate)?;
                    }
                } else if controller {
                    self.start_horizontal_slide(self.right, speed, deceleration)?;
                }
            }
        }
        Ok(())
    }
    /// 810CC0 只保存三轴坐标；80D5C0 在绘制时取当前主体帧，不冻结历史帧。
    pub(in crate::dungeon::battle) fn advance_knight_visual(
        &mut self,
        player: &mut PlayerCharacter,
        now: i32,
    ) -> Result<()> {
        let position = self.position();
        let p = self.data.knight.as_ref().unwrap();
        let k = self.knight.as_mut().unwrap();
        let v = &mut k.visual;
        if k.camouflaged != v.hidden {
            let slot = usize::from(!k.camouflaged);
            v.transition = Some((slot, p.visual.camouflage[slot].start(now)?));
            v.hidden = k.camouflaged;
        }
        if let Some((_, clock)) = &mut v.transition {
            ProcAnimation(clock, now)?;
            if IsEnd(clock) {
                v.transition = None;
            }
        }
        for clock in v.title.iter_mut().chain(v.haste.iter_mut()) {
            ProcAnimation(clock, now)?;
        }
        if self.info.monster_index == 50065 {
            v.traces.sample(now, position, p.ints[2], p.ints[1] as usize);
        }
        // 4BAB70 的默认材质槽二返回公共索引 13，44ED65 装入 DustMove；不另造尘土动画。
        if self.info.monster_index == 50065 && k.camouflaged && now.wrapping_sub(v.next_dust) >= 0 {
            player
                .particles
                .emit_at_position(&p.visual.dust, position, !self.right, now);
            v.next_dust = now.wrapping_add(
                p.ints[7] + (player.runtime.damage.random_value() % p.ints[8] as u32) as i32,
            );
        }
        // 80E438 只有前两槽进入 +704，80E3CB 的霸体分支不产生滑步尘土。
        if matches!(self.state, State::Attack(i) if expeller_start(self.info.monster_index).is_none()
            || self.data.skills[i].index == 1
            || self.data.skills[i].index == 0 && self.info.monster_index != 702)
        {
            if GetAnimationFrameIndex(&self.animation) == Some(0) {
                v.attack_dust = true;
            }
            if GetAnimationFrameIndex(&self.animation) == Some(1) && v.attack_dust {
                v.attack_dust = false;
                let mut point = position;
                point[0] += if self.right { -20 } else { 20 };
                point[1] += 1;
                player
                    .particles
                    .emit_at_position(&p.visual.dust, point, !self.right, now);
            }
        } else {
            v.attack_dust = false;
        }
        if native_rtti::guard_block(self.info.monster_index) && k.mode.is_some_and(|m| m < 2) {
            let range = p.ints[4].max(1) as u32;
            v.tint_offset = std::array::from_fn(|_| {
                (player.runtime.damage.random_value() % range) as i32 * 2 - p.ints[4]
            });
        }
        if let Some(source) = &p.visual.ground {
            let factor = k.stage as i32 * p.ints[7] / 100 + 1;
            let mut point = position;
            if position[2] == 0 {
                for axis in 0..2 {
                    let range = p.ints[axis] * factor;
                    point[axis] += (player.runtime.damage.random_value() % range.max(1) as u32)
                        as i32
                        - range / 2;
                }
                let emitter = v
                    .ground
                    .get_or_insert_with(|| player.particles.emitter(now));
                if !player
                    .particles
                    .emit_following(source, emitter, point, now, None)?
                {
                    v.ground = None;
                }
            }
        }
        Ok(())
    }

    /// 80A2E0 的称号在本体高度上方三十像素；风守卫的加速环放在地面。
    pub fn knight_layers(&self) -> Vec<(&str, &CNRDAnimation, [i32; 3], bool)> {
        let (Some(p), Some(k)) = (&self.data.knight, &self.knight) else {
            return vec![];
        };
        if !k.awake {
            return vec![];
        }
        let mut out = vec![];
        let [x, y, z] = self.position();
        if let Some((slot, clock)) = &k.visual.transition {
            out.push((p.visual.camouflage[*slot].path, clock, [x, y, z], true));
        }
        if k.camouflaged {
            return out;
        }
        if let (Some(title), Some(clock)) = (&p.visual.title, &k.visual.title) {
            out.push((
                title.path,
                clock,
                [x - 6, y, z + self.hit_height() + 30],
                true,
            ));
        }
        if k.stage > 0
            && let (Some(haste), Some(clock)) = (&p.visual.haste, &k.visual.haste)
        {
            out.push((
                haste.path,
                clock,
                [x + if self.right { 3 } else { -3 }, y, 0],
                true,
            ));
        }
        out
    }

    /// 80D700 使用 150 * 剩余位置数 / 总位置数；隐身首秒另乘线性淡出。
    pub fn knight_traces(&self) -> Vec<([i32; 3], u8)> {
        let Some(k) = &self.knight else { return vec![] };
        if self.info.monster_index != 50065 || k.stage != 2 {
            return vec![];
        }
        let p = self.data.knight.as_ref().unwrap();
        let age = self
            .last
            .unwrap_or(self.created)
            .wrapping_sub(k.camouflage_at);
        let fade = if k.camouflaged {
            (1000 - age).clamp(0, 1000) as f32 / 1000.
        } else {
            1.
        };
        k.visual.traces.layers(p.ints[1] as usize, fade)
    }

    /// 80A880 与 80AA20 给出整套穿戴层共用的抖动偏移和红蓝颜色，交给 AD8760 叠画。
    pub fn knight_overlay(&self) -> Option<([i32; 2], [u8; 4])> {
        let k = self.knight.as_ref()?;
        if !k.awake || k.camouflaged {
            return None;
        }
        let p = self.data.knight.as_ref()?;
        match self.info.monster_index {
            id if native_rtti::guard_block(id) => {
                let mode = k.mode.filter(|m| *m < 2)? as usize;
                let s = 7 + mode * 3;
                Some((
                    k.visual.tint_offset,
                    [
                        p.ints[s] as u8,
                        p.ints[s + 1] as u8,
                        p.ints[s + 2] as u8,
                        p.ints[5] as u8,
                    ],
                ))
            }
            50064 if k.stage > 0 => {
                let period = p.ints[6] / k.stage as i32;
                if period <= 0 {
                    return None;
                }
                let now = self.last.unwrap_or(self.created) as u32;
                let a = crate::global::math::Sin(f64::from(now) * 6.283184 / f64::from(period))
                    * f64::from(p.ints[5] / 2)
                    + f64::from(p.ints[4]);
                (a > 0. && a < 255.).then_some(([0; 2], [255, 0, 0, a as u8]))
            }
            _ => None,
        }
    }

    /// 810A32 的白屏按 sin((宽度+经过)*2π/(4*宽度))*250 采样，收招立即清除。
    pub fn knight_flash(&self) -> u8 {
        if self.info.monster_index != 50068 {
            return 0;
        }
        let Some((at, _)) = self.knight.as_ref().and_then(|k| k.cast) else {
            return 0;
        };
        if !matches!(self.state,State::Attack(i) if self.data.skills[i].index==2) {
            return 0;
        }
        let width = self.data.knight.as_ref().unwrap().ints[7];
        let age = self.last.unwrap_or(self.created).wrapping_sub(at);
        if age <= 0 || age >= width || width <= 0 {
            return 0;
        }
        (crate::global::math::Sin((width + age) as f64 * f64::from(6.283184051513672_f32) / (4 * width) as f64)
            * 250.) as u8
    }

    /// 812B20 的两份独立 ANI 保留地面层和一/二像素的纵深差，震屏走原公共消费者。
    pub(super) fn emit_knight_quake(
        &mut self,
        player: &mut PlayerCharacter,
        now: i32,
    ) -> Result<()> {
        let Some(clips) = &self.data.knight.as_ref().unwrap().visual.quake else {
            return Ok(());
        };
        let [x, y, z] = self.position();
        let offset = if self.right { 1 } else { -1 };
        for (i, clip) in clips.iter().enumerate() {
            clip.emit(
                &mut player.particles,
                [x + offset, y - i as i32 - 1, z],
                self.right,
                Some("[bottom]"),
                now,
            )?;
        }
        let p = &self.data.knight.as_ref().unwrap().ints;
        self.objects.outputs.push((
            0,
            self.position(),
            self.right,
            crate::action::Command::Shake([p[7], p[8]]),
        ));
        Ok(())
    }

    /// 80ABC0 和 812900 对已破甲、不可命中的主体不触发 +708。
    pub(in crate::dungeon::battle) fn knight_guard_hit(
        &mut self,
        player: &mut PlayerCharacter,
        attack: &AttackInfo,
        source_x: i32,
        controller: bool,
        contact: CollisionBox,
        now: i32,
    ) -> Result<()> {
        if !self.knight_defending()
            || !self.soldier_can_defend()
            || !matches!(
                self.animation.current_frame().and_then(|f| f.damage_type),
                None | Some(0 | 1)
            )
        {
            return Ok(());
        }
        // 408680 检查实际命中物的横坐标。4FC5B0 只在控制席排队，本次 +32C 仍读状态 17。
        let behind = if self.right {
            source_x < self.position()[0]
        } else {
            source_x > self.position()[0]
        };
        if controller
            && native_rtti::expeller(self.info.monster_index)
            && (GetAttackType(attack) != 0 || behind)
        {
            self.change_native_ai_mode(13, now)?;
            self.knight.as_mut().unwrap().release_defense = true;
        }
        self.knight_defense_contact(player, contact, now)
    }

    /// 812900 在有效防御接触时后滑 300，以 3000 减速；火花使用接触盒的 X/Z 中心。
    pub(in crate::dungeon::battle) fn knight_defense_contact(
        &mut self,
        player: &mut PlayerCharacter,
        contact: CollisionBox,
        now: i32,
    ) -> Result<()> {
        self.start_horizontal_slide(!self.right, 300, 3000)?;
        let point = [
            (contact.origin[0] + contact.size[0] * 0.5) as i32,
            self.position()[1],
            (contact.origin[2] + contact.size[2] * 0.5) as i32,
        ];
        self.data.knight.as_ref().unwrap().visual.spark.emit(
            &mut player.particles,
            point,
            self.right,
            None,
            now,
        )
    }
}
