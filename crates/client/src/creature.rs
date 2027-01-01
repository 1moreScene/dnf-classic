//! 城镇虚拟宠物与副本战斗宠物共用的随行、动作附层和声音。
mod combat;
mod rat;
mod shout;
use crate::{
    assets::Assets,
    audio::SceneAudio,
    scene::Scene,
    town::{MapScene, TownScene},
};
use anyhow::{Context, Result};
use dnf_game::{
    animation::CNRDAnimation,
    character::movement::MovementDirection,
    creature::{Follow, Transformation},
    global::animation::{CreateAnimation, IsEnd, ProcAnimation},
};
use dnf_protocol::player::PlayerData;
use dnf_pvf::{
    equipment::CreatureSkillInfo,
    town::Layer,
    ui::{Control, Parameters},
};
use std::collections::BTreeMap;

pub(crate) struct Pet {
    balloon: crate::game_ui::MessageBalloon,
    shout: Option<shout::Shout>,
    snack: Option<rat::Snack>,
    peer_snack: bool,
    equipment: [u32; 2],
    pub species: u32,
    pub info: CreatureSkillInfo,
    pub follow: Follow,
    motion: Option<usize>,
    clocks: BTreeMap<i32, CNRDAnimation>,
    pub charge_started: i32,
    pub transformation: Option<Transformation>,
    /// [etc motion] 的下标和可选的结束时刻。无期限时等待 ANI 实际结束。
    pub extra: Option<(usize, Option<i32>)>,
    pub ended_extra: Option<usize>,
    pub ended_skill: Option<usize>,
    pub alpha: u8,
    pub pending: Option<usize>,
    pub fetch: dnf_game::creature::fetch::Fetch,
    impact_slot: Option<usize>,
    pub aura: Option<dnf_game::dungeon::battle::CreatureAura>,
    pub attack: dnf_game::creature::attack::Sequence,
    pub volley: Option<dnf_game::creature::Volley>,
    pub mantis: Option<dnf_game::creature::MantisPair>,
    pub pre_action_position: Option<[i32; 3]>,
    pre_action: Vec<CNRDAnimation>,
    effects: combat::Effects,
    action_sound: Option<&'static str>,
    pub rush: Option<dnf_game::creature::Rush>,
    pub fired: bool,
    pub charge: Option<(i32, [i32; 2], bool)>,
    pub recovered: Option<(&'static str, CNRDAnimation)>,
    pub bonuses: dnf_game::inventory::ArtifactBonuses,
    pub wear: Vec<dnf_protocol::player::EquippedItem>,
    pub level: u8,
    height: i32,
    reset: bool,
}

/// 本机必须同时具备 19 号槽和对应实例。零饱食度的实例留在物品栏但不再生成场景对象。
pub(crate) fn local(data: &PlayerData) -> Option<[u32; 2]> {
    let record = data.active_creature().filter(|r| r.alive())?;
    let item = data
        .local_details()?
        .equipment
        .iter()
        .find(|e| e.slot == 19)?;
    Some([item.id, record.uid])
}

impl Pet {
    /// 身份复核只比较佩戴模板，远端资料不发送本地 UID。
    pub fn item(&self) -> u32 {
        self.equipment[0]
    }

    /// 4B15D0、4D9F70。换装备或同种不同 UID 时重建，离开视野和解除穿戴时移除。
    pub fn sync(
        pets: &mut BTreeMap<u16, Self>,
        assets: &mut Assets,
        audio: &mut SceneAudio,
        now: i32,
        actor: u16,
        equipment: Option<[u32; 2]>,
        position: [i32; 3],
        right: bool,
    ) -> Result<bool> {
        let Some(equipment) = equipment.filter(|e| e[0] != 0) else {
            return Ok(pets.remove(&actor).is_some());
        };
        if pets.get(&actor).is_none_or(|p| p.equipment != equipment) {
            let item = assets.equipment()?.item_info(&assets.pvf, equipment[0])?;
            let Some(species) = item
                .number("[creature species]")
                .and_then(|s| u32::try_from(s).ok())
            else {
                return Ok(pets.remove(&actor).is_some());
            };
            let Some(info) = CreatureSkillInfo::load(&assets.pvf, species)? else {
                return Ok(pets.remove(&actor).is_some());
            };
            assets.mount("creature-resources.json")?;
            assets.mount("creature-skill-resources.json")?;
            assets.mount("creature-attack-resources.json")?;
            pets.insert(
                actor,
                Self {
                    balloon: Default::default(),
                    shout: shout::Shout::load(assets, &info, species)?,
                    snack: None,
                    peer_snack: false,
                    equipment,
                    species,
                    follow: Follow::new(position, right, info.floating_height, now),
                    motion: None,
                    clocks: BTreeMap::new(),
                    fetch: dnf_game::creature::fetch::Fetch::new(now),
                    impact_slot: None,
                    aura: None,
                    charge_started: now,
                    transformation: None,
                    extra: None,
                    ended_extra: None,
                    ended_skill: None,
                    alpha: 255,
                    pending: None,
                    attack: Default::default(),
                    volley: None,
                    mantis: None,
                    pre_action_position: None,
                    pre_action: Vec::new(),
                    effects: Default::default(),
                    action_sound: None,
                    rush: None,
                    fired: false,
                    charge: None,
                    recovered: None,
                    bonuses: Default::default(),
                    wear: Vec::new(),
                    level: 0,
                    height: assets
                        .animation(&info.motions[0])?
                        .frames
                        .first()
                        .context("missing creature frame")?
                        .bounds(assets, 1.)?
                        .top,
                    reset: false,
                    info,
                },
            );
        }
        let pet = pets.get_mut(&actor).context("missing creature")?;
        if pet.reset {
            pet.follow = Follow::new(position, right, pet.info.floating_height, now);
            pet.fetch = dnf_game::creature::fetch::Fetch::new(now);
            pet.reset = false;
        }
        if let Some(tier) = pet.pending.take() {
            pet.start(assets, 3 + tier, now)?;
        }
        let before = (pet.follow.position(), pet.follow.right);
        let rush_end = if pet.species == 21 && pet.motion == Some(4) {
            let up = pet
                .clocks
                .get(&0)
                .is_some_and(|c| c.frame.is_some_and(|i| i > c.clip.frames.len() / 2));
            pet.fetch
                .pickup_motion(&pet.info, &mut pet.follow, up, now)?;
            false
        } else if let Some(target) = pet.attack.wave
            && pet.casting()
        {
            pet.follow.advance_wave(target, now)?;
            false
        } else if pet.attack.jumping {
            if let Some(slot) = pet.attack.advance_jump(&mut pet.follow, now)? {
                pet.impact_motion(assets, slot, now)?;
            }
            false
        } else if let Some(rush) = &pet.rush {
            rush.advance(&mut pet.follow, now)?
        } else {
            pet.follow.advance(
                position,
                right,
                &pet.info,
                now,
                pet.casting() || pet.snack.is_some() && pet.extra.is_some(),
            )?;
            false
        };
        let mut changed = before != (pet.follow.position(), pet.follow.right);
        changed |= pet.balloon.update(now as u64);
        if let Some((stage, end)) = pet.extra {
            if pet.clocks.is_empty() {
                pet.extra_motion(assets, stage, end, now)?;
                changed = true;
            }
            if end.is_some_and(|t| now.wrapping_sub(t) >= 0)
                || end.is_none() && pet.clocks.get(&0).is_some_and(IsEnd)
            {
                pet.ended_extra = Some(stage);
                if pet.snack.is_some() {
                    pet.charge_started = now;
                }
                pet.extra = None;
                pet.motion = None;
            }
        }
        if !pet.casting() && pet.extra.is_none() {
            let k = pet.follow.motion;
            let motion = if pet.info.motions[k].is_empty() { 0 } else { k };
            if pet.motion != Some(motion) {
                pet.start(assets, motion, now)?;
                changed = true;
            }
        }
        changed |= pet.advance(actor, audio, now)?;
        changed |= pet.advance_snack(assets, audio, actor, now)?;
        // 亚米的状态 4 在接触地面物品或目标消失时结束，不以单次 ANI 的末帧为界。
        if pet.fetch.target.is_some() && pet.motion == Some(3) {
            return Ok(changed);
        }
        let mut field_end = false;
        let action_done = pet.clocks.get(&0).is_some_and(IsEnd);
        changed |= pet.effects.update(
            assets,
            &pet.info,
            pet.species,
            pet.motion,
            pet.attack.frame,
            &pet.follow,
            now,
        )?;
        pet.effects
            .play(audio, [actor, pet.species as u16], pet.follow.position()[0]);
        if let Some(field) = &pet.aura {
            if !field.ended(now) {
                if field.concert && !field.launched && action_done {
                    pet.start_field(assets, now)?;
                    changed = true;
                }
                return Ok(changed);
            }
            pet.aura = None;
            field_end = true;
        }
        if pet.casting()
            && (field_end
                || rush_end
                || !pet.attack.jumping
                    && pet.attack.until.map_or_else(
                        || {
                            pet.rush.as_ref().is_none_or(|s| s.waits_for_animation())
                                && pet.clocks.get(&0).is_some_and(IsEnd)
                        },
                        |t| now >= t,
                    ))
        {
            pet.rush = None;
            pet.attack.finished = true;
            pet.ended_skill = pet.motion.map(|m| m - 3);
            pet.start(assets, 0, now)?;
            pet.charge_started = now;
            pet.advance(actor, audio, now)?;
            changed = true;
        }
        Ok(changed)
    }

    /// 换图时重放待机，保留已累积的技能时间，清理离房后不再存在的变身对象。
    pub fn reset_position(&mut self) {
        self.reset = true;
        self.motion = None;
        self.clocks.clear();
        self.aura = None;
        self.impact_slot = None;
        self.transformation = None;
        self.ended_skill = None;
        self.ended_extra = None;
        self.snack = None;
        self.peer_snack = false;
        self.extra = self.extra.filter(|(_, deadline)| deadline.is_some());
        self.alpha = 255;
        self.attack = Default::default();
        self.volley = None;
        self.mantis = None;
        self.pre_action_position = None;
        self.pre_action.clear();
        self.effects = Default::default();
        self.action_sound = None;
        self.rush = None;
        self.pending = None;
        self.recovered = None;
        self.fired = false;
    }

    /// CRE 中普通和终结技动作排在回应动作之前。只允许一个持续中的施放动作。
    pub fn casting(&self) -> bool {
        matches!(self.motion, Some(3 | 4))
    }

    /// 892550 将常规动作全部切换为同一个额外动作，892B5E 取第二个动作播放结束效果。
    pub fn extra_motion(
        &mut self,
        assets: &mut Assets,
        stage: usize,
        end: Option<i32>,
        now: i32,
    ) -> Result<()> {
        let path = self
            .info
            .extra_motions
            .get(stage)
            .context("missing creature extra motion")?;
        let clock = CreateAnimation(assets.game_animation(path)?, now)?;
        self.impact_slot = None;
        self.motion = Some(0);
        self.clocks.clear();
        self.clocks.insert(0, clock);
        self.extra = Some((stage, end));
        Ok(())
    }

    /// 889C99、891EB9 复制第一项烟雾。888D40、894130 在旧坐标依次绘制三层。
    fn pre_action_indices(&self) -> &'static [usize] {
        if matches!(self.species, 37..=40) {
            &[0]
        } else {
            &[1, 0, 2]
        }
    }

    /// 88A9BC、88E020、88E727 依次挂接的 [etc motion]。同一深度的附层按登记顺序绘制。
    fn dash_layers(&self) -> &'static [i32] {
        match self.species {
            1 => &[1, -2, -1],
            2 => &[-1, 1, 2, 3],
            3 => &[1],
            _ => &[],
        }
    }

    /// 88C93E 取终结直径的一半。88C790 与 88C7B2 分别读取中心吸附的横纵轴速度。
    pub fn ground_impact(&self) -> Option<(i32, [i32; 2])> {
        if self.species != 41 || self.attack.tier != 1 {
            return None;
        }
        let a = self.attack.source?;
        let radius = dnf_game::creature::skill_value(
            &self.info,
            1,
            0,
            i32::from(a.level),
            i32::from(a.owner_level),
        )? / 2;
        Some((
            radius,
            [*self.info.integers.get(3)?, *self.info.integers.get(4)?],
        ))
    }

    /// 直接攻击只使用主动作帧。计时结束前持续保留单帧 ANI 的碰撞盒。
    pub fn rush_boxes(&self) -> &[[i32; 6]] {
        self.clocks
            .get(&0)
            .and_then(|c| c.current_frame())
            .map_or(&[], |f| f.attack_boxes.as_slice())
    }

    /// 537490。主体和所有可用的附层一起换动作、重置时钟，保留 CRE 的附层序号。
    pub fn start(&mut self, assets: &mut Assets, motion: usize, now: i32) -> Result<()> {
        let mut clocks = BTreeMap::new();
        for (&layer, path) in &self.info.layers[motion] {
            if !path.is_empty() && assets.pvf.find(path).is_ok() {
                clocks.insert(layer, CreateAnimation(assets.game_animation(path)?, now)?);
            }
        }
        if motion == 3 {
            for (index, &layer) in self.dash_layers().iter().enumerate() {
                let path = &self.info.extra_motions[index];
                clocks.insert(layer, CreateAnimation(assets.game_animation(path)?, now)?);
            }
        }
        self.effects.enter(
            assets,
            &self.info,
            self.species,
            self.motion,
            motion,
            &self.follow,
            now,
        )?;
        let main = &self.info.motions[motion];
        clocks.insert(0, CreateAnimation(assets.game_animation(main)?, now)?);
        if motion == 3 || motion == 4 {
            self.recovered = None;
            self.fired = false;
            self.action_sound = match (self.species, motion) {
                (1, 3) => Some("DASH_01"),
                (30 | 31, 3) => {
                    self.decide_snack(assets)?;
                    Some("MON_CREATURE_CHANGE")
                }
                (2, 3) => Some("DASH_02"),
                (3, 3) => Some("DASH_FIRE"),
                (7 | 9, 3) => Some("CLAW_SWING"),
                (7 | 9, 4) => Some("CLAW_DASH_ATK"),
                _ => None,
            };
            if self.pre_action_position.is_some() {
                // 效果的锚点固定在换位前的位置。
                self.pre_action.clear();
                for &index in self.pre_action_indices() {
                    let path = self
                        .info
                        .extra_motions
                        .get(index)
                        .context("missing claw effect")?;
                    self.pre_action
                        .push(CreateAnimation(assets.game_animation(path)?, now)?);
                }
            }
        }
        self.clocks = clocks;
        self.impact_slot = None;
        self.motion = Some(motion);
        if self.species == 21 && motion == 4 {
            self.fetch
                .pickup_motion(&self.info, &mut self.follow, false, now)?;
        }
        if self.aura.as_ref().is_some_and(|a| !a.concert) {
            self.start_field(assets, now)?;
        }
        Ok(())
    }

    /// 891FC0、889D90。音符、音波和场地光效使用 CRE 额外动作，各层使用独立时钟。
    fn start_field(&mut self, assets: &mut Assets, now: i32) -> Result<()> {
        let Some(aura) = self.aura.as_mut() else {
            return Ok(());
        };
        aura.launched = true;
        if aura.concert {
            self.clocks.clear();
        }
        for &(layer, index) in Self::field_layers(aura.concert) {
            let path = self
                .info
                .extra_motions
                .get(index)
                .context("missing creature aura layer")?;
            let mut clock = CreateAnimation(assets.game_animation(path)?, now)?;
            if !aura.concert || layer == -3 {
                clock.set_flip_type(3);
            }
            self.clocks.insert(layer, clock);
        }
        Ok(())
    }

    /// 89200B、89202E、892051、892123 与 889E79、889F35 按原始附层次序选择 ANI。
    fn field_layers(concert: bool) -> &'static [(i32, usize)] {
        if concert {
            &[(-3, 5), (-2, 2), (-1, 1), (0, 3), (1, 4)]
        } else {
            &[(-3, 1), (10, 2)]
        }
    }

    /// 88F03F、88F0C7。落下和撞击切换主层及其配套附层，保持状态 5 到最后一帧。
    fn impact_motion(&mut self, assets: &mut Assets, slot: usize, now: i32) -> Result<()> {
        self.clocks.clear();
        self.impact_slot = Some(slot);
        for (i, layer) in [(slot, 0), (slot + 2, 1)] {
            if self.species == 41 && layer != 0 {
                continue;
            }
            if let Some(path) = self.info.extra_motions.get(i).filter(|p| !p.is_empty()) {
                self.clocks
                    .insert(layer, CreateAnimation(assets.game_animation(path)?, now)?);
            }
        }
        Ok(())
    }

    /// 每次推进只派发新进入帧的音效。拍翼、步行、跑动另从 CRE 的声音标签取值。
    pub fn advance(&mut self, actor: u16, audio: &mut SceneAudio, now: i32) -> Result<bool> {
        let mut changed = false;
        let x = self.follow.position()[0];
        self.effects.play(audio, [actor, self.species as u16], x);
        if let Some(sound) = self.action_sound.take() {
            audio.object_sound_group([actor, self.species as u16], x, -1, Some(sound));
        }
        if !self.pre_action.is_empty() {
            for clock in &mut self.pre_action {
                changed |= !ProcAnimation(clock, now)?.is_empty();
            }
            if self.pre_action.iter().all(IsEnd) {
                self.pre_action.clear();
                self.pre_action_position = None;
                changed = true;
            }
        }
        for (&layer, clock) in &mut self.clocks {
            for i in ProcAnimation(clock, now)? {
                changed = true;
                let identity = [actor, self.species as u16];
                if let Some(sound) = clock.clip.frames[i].sound.as_deref() {
                    audio.object_sound_group(identity, x, -1, Some(sound));
                }
                if layer != 0 {
                    continue;
                }
                if matches!(self.motion, Some(3 | 4)) {
                    self.attack.frame = self.attack.frame.max(i);
                }
                if i == 0
                    && let Some(sound) = self.info.sounds.get("[wing sound tag]")
                {
                    audio.object_sound_group(identity, x, -1, Some(sound));
                }
                if i + 1 == clock.clip.frames.len() && matches!(self.motion, Some(1 | 2)) {
                    let tag = if self.motion == Some(1) {
                        "[walk sound tag]"
                    } else {
                        "[run sound tag]"
                    };
                    if let Some(sound) = self.info.sounds.get(tag) {
                        audio.object_sound_group(identity, x, -1, Some(sound));
                    }
                }
            }
        }
        if self.casting()
            && !self.fired
            && let Some(v) = &self.volley
            && v.due(self.clocks.get(&0).and_then(|c| c.frame), now)
        {
            self.fired = true;
            if !v.sound.is_empty() {
                audio.object_sound_group([actor, self.species as u16], x, -1, Some(v.sound));
            }
        }
        Ok(changed)
    }

    /// 负附层、主体、正附层共用世界锚点和朝向；动作时钟只在逻辑帧中推进。
    pub fn draw(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        world: &MapScene,
        actor: u16,
        font: &mut crate::font::Font,
    ) -> Result<()> {
        if self.alpha == 0 {
            return Ok(());
        }
        let Some(motion) = self.motion else {
            return Ok(());
        };
        if let Some(point) = self.pre_action_position {
            let pos = world.screen_position(point, self.info.layer.unwrap_or(Layer::Normal));
            for (&i, clock) in self.pre_action_indices().iter().zip(&self.pre_action) {
                let id = scene.add_control(
                    Control::new(
                        format!("creature-pre-action-{actor}-{i}"),
                        pos,
                        Parameters::Animation {
                            path: self.info.extra_motions[i].clone(),
                        },
                    )?,
                    assets,
                )?;
                scene.sync_game_animation(id, clock, !self.follow.right, 1.)?;
            }
        }
        let position = world.screen_position(
            self.follow.position(),
            self.info.layer.unwrap_or(Layer::Normal),
        );
        self.effects.draw(self, scene, assets, world, actor, true)?;
        for (&layer, clock) in &self.clocks {
            let field = self.aura.as_ref().filter(|a| a.launched);
            let mut position = position;
            let mut scale = 1.;
            let path = if let Some(aura) = field
                && let Some(&(_, index)) = Self::field_layers(aura.concert)
                    .iter()
                    .find(|(k, _)| *k == layer)
            {
                // 8920EB、889E41 读取 E81EC8、E8113C。两个圈的原始直径均为 498。
                if layer == -3 {
                    scale = aura.diameter as f32 / 498.;
                }
                if layer == 10 && !aura.concert {
                    // 889F01..889F35。闪光层独立缩放，水平偏移跟随朝向。
                    scale = 0.6;
                    position[0] += if self.follow.right { 7 } else { -7 };
                    position[1] -= 50;
                }
                &self.info.extra_motions[index]
            } else if let Some(slot) = self.impact_slot {
                &self.info.extra_motions[if layer == 0 { slot } else { slot + 2 }]
            } else if let Some((stage, _)) = self.extra {
                &self.info.extra_motions[stage]
            } else if layer == 0 {
                &self.info.motions[motion]
            } else if motion == 3
                && let Some(index) = self.dash_layers().iter().position(|&k| k == layer)
            {
                &self.info.extra_motions[index]
            } else {
                &self.info.layers[motion][&layer]
            };
            let id = scene.add_control(
                Control::new(
                    format!("creature-{actor}-{layer}"),
                    position,
                    Parameters::Animation { path: path.clone() },
                )?,
                assets,
            )?;
            scene.sync_game_animation(id, clock, !self.follow.right, scale)?;
            if self.alpha < 255 {
                scene.set_alpha(id, self.alpha)?;
            }
        }
        self.draw_snack(scene, assets, actor, position)?;
        self.effects
            .draw(self, scene, assets, world, actor, false)?;
        // 532239 → 534D60。姓名取公开身份，0x26F 只撤销昵称显示，协议仍保留原输入。
        if let Some(name) = assets.title_overrides.visible_pet_name(actor, self.item())
            && name != assets.strings.getStr(0x26f)?
        {
            let width = font.width(name)?;
            let label = name.to_owned();
            crate::layout::styled_text(
                scene,
                assets,
                font,
                &format!("creature-name-{actor}"),
                &label,
                [position[0] - width / 2, position[1] - self.height - 20],
                dnf_pvf::ui::TextStyle {
                    string_id: 0,
                    width: width.try_into()?,
                    alignment: 1,
                    bold: false,
                    outline: true,
                    line_limit: 1,
                    rgba: 0xff9bc8e6u32.to_le_bytes(),
                },
            )?;
        }
        if let Some((elapsed, times, learned)) = self.charge {
            crate::game_ui::draw_creature_charge(
                assets,
                scene,
                position,
                self.height,
                elapsed,
                times,
                learned,
            )?;
        }
        self.balloon.draw_object(
            scene,
            assets,
            font,
            [dnf_protocol::peer::CREATURE_NETWORK, actor],
            [position[0], position[1] - self.height],
        )?;
        if let Some((path, clock)) = &self.recovered {
            let id = scene.add_control(
                Control::new(
                    format!("creature-recovery-{actor}"),
                    [position[0], position[1] - self.height - 5],
                    Parameters::Animation {
                        path: (*path).into(),
                    },
                )?,
                assets,
            )?;
            scene.sync_game_animation(id, clock, !self.follow.right, 1.)?;
        }
        Ok(())
    }
}

impl TownScene {
    /// 可见角色驱动城镇宠物；其他角色的佩戴、存活状态来自公开资料。
    pub(crate) fn advance_creatures(
        &mut self,
        assets: &mut Assets,
        data: &PlayerData,
        scene: &mut Scene,
    ) -> Result<bool> {
        let now = i32::try_from(scene.elapsed_ms)?;
        let actor = self.entry.actor_id;
        let old = self.creatures.len();
        self.creatures
            .retain(|&a, _| a == actor || self.players.contains_key(&a));
        let [x, y] = self.player.position();
        let mut changed = old != self.creatures.len();
        changed |= Pet::sync(
            &mut self.creatures,
            assets,
            &mut scene.audio,
            now,
            actor,
            local(data),
            [x, y, 0],
            self.player.facing == MovementDirection::Right,
        )?;
        for (&actor, user) in &self.players {
            let item = assets.title_overrides.visible_pet(actor);
            let [x, y] = user.player.position();
            changed |= Pet::sync(
                &mut self.creatures,
                assets,
                &mut scene.audio,
                now,
                actor,
                Some([item, 0]),
                [x, y, 0],
                user.player.facing == MovementDirection::Right,
            )?;
        }
        Ok(changed)
    }
}
