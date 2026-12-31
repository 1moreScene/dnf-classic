//! 商城仅更换虚拟角色的装扮。试穿、预设和推荐套装都不修改角色装备或发送购买命令。
use dnf_game::global::animation::{AnimationSetPause, CreateAnimation, SetAnimationCurrentTimeByFrame};
use super::*;
use crate::{appearance::AppearanceMotion, characters::CNRDConfigFile, scene::ControlId};

// A87C7D 的 EBF698 表，每职业三项分别是 [back motion] 帧号和相对原点坐标。
const BACK: [[i32; 3]; 6] = [
    [8, -50, 0],
    [3, 0, 0],
    [1, -35, 0],
    [12, -20, 0],
    [4, -35, 0],
    [2, 0, 0],
];
const MOTIONS: [&str; 4] = [
    "[waiting motion]",
    "[rest motion]",
    "[move motion]",
    "[back motion]",
];
const DURATION: [u64; 4] = [2000, 2000, 2000, 1000];
const EMPTY: [u32; 9] = [u32::MAX; 9];

#[derive(Clone, Debug)]
pub(super) struct FittingRoom {
    owner: u8,
    outfits: [[u32; 9]; 6],
    presets: [Option<[u32; 9]>; 4],
    selected: Option<usize>,
    config: Option<CNRDConfigFile>,
    recommended: usize,
    motion: usize,
    since: u64,
}

impl FittingRoom {
    /// A91810 每个职业使用自己的试穿记录，初次进入没有选中的保存位置。
    pub(super) fn new(owner: u8) -> Self {
        Self {
            owner,
            outfits: [EMPTY; 6],
            presets: [None; 4],
            selected: None,
            config: None,
            recommended: 0,
            motion: 0,
            since: 0,
        }
    }

    /// A91A87 切至非本人职业时取消保存位置，仅保留该职业的临时外观。
    pub(super) fn change_job(&mut self, job: u8) {
        self.recommended = 0;
        if job != self.owner {
            self.selected = None;
        }
    }

    /// A9266B 重新显示装扮页时从等待动作开始。
    pub(super) fn start(&mut self, now: u64) {
        self.motion = 0;
        self.since = now;
        self.recommended = 0;
    }

    /// A950BC..A951AB 手动和自动切换后都重启该动作的计时器，每次更新最多切换一次。
    fn turn(&mut self, forward: bool, now: u64) {
        let len = MOTIONS.len();
        self.motion = (self.motion + if forward { 1 } else { len - 1 }) % len;
        self.since = now;
    }

    /// 按装备部位替换单件，再次点选还原该部位。
    pub(super) fn try_on(&mut self, job: u8, slot: u8, item: u32) {
        if let Some(id) = self.outfits[job as usize].get_mut(slot as usize) {
            *id = if *id == item { u32::MAX } else { item };
        }
    }

    /// A88780 只有按下保存时才写入选中的角色段，不在选择空编号时覆盖已有试穿。
    fn save(&mut self) -> Result<()> {
        if let (Some(index), Some(config)) = (self.selected, &self.config) {
            let slots = self.outfits[self.owner as usize];
            config.save_avatar_cody(index, &slots)?;
            self.presets[index] = Some(slots);
        }
        Ok(())
    }
}

impl GameUi {
    /// 仅在进入商城时读取角色配置；一个损坏的键不影响另外三套。
    pub(crate) fn cash_tick(
        &mut self,
        scene: &Scene,
        config: impl FnOnce() -> Result<CNRDConfigFile>,
    ) -> Result<bool> {
        let Some(shop) = &mut self.npc.cash else {
            return Ok(false);
        };
        let room = &mut shop.preview;
        if room.config.is_none() {
            let file = config()?;
            for (i, slot) in room.presets.iter_mut().enumerate() {
                match file.load_avatar_cody(i) {
                    Ok(value) => *slot = value,
                    Err(error) => eprintln!("DNF.cfg: {error}"),
                }
            }
            room.config = Some(file);
        }
        if shop.tab == 0 && scene.elapsed_ms.saturating_sub(room.since) >= DURATION[room.motion] {
            room.turn(true, scene.elapsed_ms);
            return Ok(true);
        }
        Ok(false)
    }
}

impl Shop {
    /// A930C0 和 A93300 均按当前职业、部位和 EQU 编号重新查询目录，不采信配置内的任意物品。
    fn apply_outfit(&mut self, assets: &Assets, slots: [u32; 9]) -> Result<()> {
        let catalog = assets.equipped_catalog()?;
        let current = &mut self.preview.outfits[self.job as usize];
        for (slot, id) in slots.into_iter().enumerate() {
            if id == u32::MAX
                || self.periods.contains_key(&id)
                    && catalog
                        .0
                        .get(&id)
                        .is_some_and(|e| e.slot as usize == slot && e.allows_job(self.job))
            {
                current[slot] = id;
            }
        }
        Ok(())
    }

    /// A953F6..A9549A 分派清空、保存、编号和推荐装扮按钮。
    pub(super) fn fitting_event(
        &mut self,
        assets: &Assets,
        op: &str,
        n: usize,
        now: u64,
    ) -> Result<()> {
        let room = &mut self.preview;
        let job = self.job as usize;
        match op {
            "turn" if n < 2 => room.turn(n == 1, now),
            "reset" => room.outfits[job] = EMPTY,
            "unequip" if n < 9 => room.outfits[job][n] = u32::MAX,
            "preset" if self.job == room.owner && n < room.presets.len() => {
                room.selected = Some(n);
                if let Some(slots) = room.presets[n] {
                    self.apply_outfit(assets, slots)?;
                }
            }
            "save" if self.job == room.owner => {
                if let Err(error) = room.save() {
                    eprintln!("DNF.cfg: {error}");
                }
            }
            "recommend" => {
                if let Some(sets) = self
                    .rules
                    .recommended
                    .get(&self.job)
                    .filter(|s| !s.is_empty())
                {
                    let slots = sets[room.recommended].map(|id| id as u32);
                    room.recommended = (room.recommended + 1) % sets.len();
                    room.outfits[job] = EMPTY;
                    self.apply_outfit(assets, slots)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// A87B90 从 (474,200) 绘制四种动作。最后一段按原时钟定位并暂停，不播放攻击事件。
    fn draw_model(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        character: &Character,
    ) -> Result<()> {
        let mut actor = character.clone();
        if actor.job != self.job {
            actor.job = self.job;
            actor.growth = 0;
            actor.appearance.clear();
        }
        for (slot, &item) in self.preview.outfits[self.job as usize].iter().enumerate() {
            if item != u32::MAX {
                actor.appearance.push(dnf_protocol::Appearance {
                    slot: slot as u8,
                    item,
                    attribute: 0,
                    look: 0,
                    enchant: 0,
                });
            }
        }
        let phase = self.preview.motion;
        let motion = AppearanceMotion::load(assets, &actor, MOTIONS[phase])?;
        let name = format!("cash:preview:{}:{phase}", self.job);
        let first = scene.document().controls.len();
        if phase == 3 {
            let [frame, dx, dy] = BACK[self.job as usize];
            motion.add_named(scene, assets, &name, [474 + dx, 200 + dy], false, false)?;
            let mut clock =
                CreateAnimation(assets.game_animation(&motion.layers[motion.body_layer])?, 0)?;
            AnimationSetPause(&mut clock, true, 0)?;
            SetAnimationCurrentTimeByFrame(&mut clock, frame, 0)?;
            for i in first..scene.document().controls.len() {
                scene.sync_game_animation(ControlId(i), &clock, false, 1.0)?;
            }
        } else {
            motion.add_named(scene, assets, &name, [474, 200], true, false)?;
            if phase == 2 {
                for i in first..scene.document().controls.len() {
                    scene.set_game_speed(ControlId(i), 120.0)?;
                }
            }
        }
        Ok(())
    }

    /// A8C900 的九个格子、推荐、重置、保存和两组编号图片共用原有按钮命中和提示。
    pub(super) fn fitting_room(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        character: &Character,
        data: &dnf_protocol::player::PlayerData,
    ) -> Result<()> {
        self.draw_model(scene, assets, character)?;
        let owner = layout::image(scene, assets, "cash:outfit", SHOP, 84, [532, 85])?;
        let room = &self.preview;
        let positions = [
            [567, 87],
            [534, 87],
            [600, 87],
            [567, 120],
            [567, 154],
            [600, 154],
            [534, 120],
            [534, 154],
            [600, 120],
        ];
        for (slot, (&item, [x, y])) in room.outfits[self.job as usize]
            .iter()
            .zip(positions)
            .enumerate()
        {
            // A95348 区分试穿模型和真实穿戴，预览没有购买属性或已镶嵌的徽章。
            let trial = item != u32::MAX;
            let (context, instance) = if trial {
                (
                    crate::game_ui::item_info::CASH_TRIAL,
                    dnf_protocol::inventory::Item {
                        id: item,
                        slot: slot as u16,
                        ..Default::default()
                    },
                )
            } else if self.job == room.owner
                && let Some(worn) = crate::game_ui::item_info::worn(data, slot as u8)
            {
                (crate::game_ui::item_info::CASH_INVENTORY, worn)
            } else {
                continue;
            };
            icon(
                scene,
                assets,
                &format!("cash:worn:{slot}"),
                instance.id,
                [x, y],
            )?;
            scene.item_slot(owner, [x, y], context, 3, slot as u16, Some(&instance));
            if !trial {
                continue;
            }
            let rect = [x, y, 28, 28];
            let id = layout::text(
                scene,
                assets,
                font,
                &format!("cash:unequip:{slot}"),
                "",
                rect,
                [255; 4],
            )?;
            scene.activation_rects.insert(id.index(), rect);
        }
        for (i, x) in [412, 510].into_iter().enumerate() {
            let name = format!("cash:turn:{i}");
            let frame = 34 + 4 * i as i32;
            button(scene, assets, &name, [x, 128], layout::COMMON, frame, false)?;
            hint(scene, assets, &name, layout::COMMON, frame, 0x5a30)?;
        }
        for (key, x, frame, tip) in [
            ("cash:recommend", 407, 38, 0x5a25),
            ("cash:reset", 429, 42, 0x5a2b),
        ] {
            button(scene, assets, key, [x, 215], SHOP, frame, false)?;
            hint(scene, assets, key, SHOP, frame, tip)?;
        }
        if self.job == room.owner {
            button(
                scene,
                assets,
                "cash:save",
                [451, 215],
                SHOP,
                46,
                room.selected.is_none(),
            )?;
            hint(
                scene,
                assets,
                "cash:save",
                SHOP,
                46,
                if room.selected.is_some() {
                    0x5a26
                } else {
                    0x5a27
                },
            )?;
            for (i, saved) in room.presets.iter().enumerate() {
                let pos = [469 + 17 * i as i32, 216];
                let name = format!("cash:preset:{i}");
                let base = 50 + i as i32 * 6 + if saved.is_some() { 3 } else { 0 };
                scene.add_control(
                    Control::new(
                        &name,
                        pos,
                        Parameters::Button(Button {
                            path: SHOP.into(),
                            frames: [base, base + 1, base + 2, base],
                        }),
                    )?,
                    assets,
                )?;
                hint(
                    scene,
                    assets,
                    &name,
                    SHOP,
                    base,
                    if saved.is_some() { 0x5a2c } else { 0x5a29 },
                )?;
                if room.selected == Some(i) {
                    layout::additive_image(scene, assets, "cash:selection", SHOP, 104, pos)?;
                }
            }
        }
        Ok(())
    }
}

/// A896E0..A89960 的原文提示跟随对应按钮，并由公共帮助层处理遮挡。
fn hint(
    scene: &mut Scene,
    assets: &mut Assets,
    name: &str,
    path: &str,
    frame: i32,
    tip: i32,
) -> Result<()> {
    let [w, h] = assets.sprite(path, frame)?.canvas;
    scene.register_help_text(
        scene.find(name)?,
        [0, 0, w, h],
        [0, 0],
        assets.strings.getStr(tip)?.to_owned(),
    )
}
