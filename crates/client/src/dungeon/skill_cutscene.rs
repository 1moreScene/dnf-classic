//! CNRDSkillCutScene 是整个界面共用的一条播放轨道，与场景中的受击和动作时钟独立。
use dnf_game::global::animation::{CreateAnimation, IsEnd, ProcAnimation};
use dnf_game::global::object::getJob;
use super::{ActiveCharacter, Assets, DungeonScene, Scene};
use crate::town::VIEW_WIDTH;
use anyhow::{Context, Result, ensure};
use dnf_game::{
    animation::CNRDAnimation, character::movement::MovementDirection, jobs::player::PlayerCharacter,
};
use dnf_protocol::options::GameSettings;
use dnf_pvf::{
    skill_cutscene::{self, MoveDir, SkillCutScene},
    town::Layer,
    ui::{Control, Parameters},
};

pub(super) struct CNRDSkillCutScene {
    rows: Vec<SkillCutScene>,
    pending: Vec<(usize, MovementDirection)>,
    current: Option<Playback>,
}

struct Playback {
    row: usize,
    clock: CNRDAnimation,
    mirror_anchor: Option<i32>,
    position: [i32; 2],
    segment: usize,
    wait_until: Option<i32>,
    last: i32,
}

impl Playback {
    /// ACD270 按运动所在象限判断两个分量是否都已到达，轴向只比较移动的分量。
    fn reached(&self, [x, y]: [i32; 2], angle: i32) -> bool {
        let [px, py] = self.position;
        let horizontal = match angle {
            0 | 180 => true,
            1..180 => px >= x,
            _ => px <= x,
        };
        let vertical = match angle {
            90 | 270 => true,
            91..270 => py <= y,
            _ => py >= y,
        };
        horizontal && vertical
    }

    /// ACD530 每次只处理当前段，到达后钳在目标点，不把余量转给下一段。
    fn advance(&mut self, row: &SkillCutScene, now: i32) -> Result<bool> {
        let delta = now.wrapping_sub(self.last);
        ensure!(delta >= 0, "skill cutscene clock moved backwards");
        self.last = now;
        let Some(step) = row.moves.get(self.segment) else {
            return Ok(false);
        };
        match *step {
            MoveDir::Wait(ms) => {
                // ACD5A3 进入等待段才设截止时间，严格超过该时间才转入下一段。
                let end = *self.wait_until.get_or_insert_with(|| now.wrapping_add(ms));
                if now.wrapping_sub(end) > 0 {
                    self.segment += 1;
                    self.wait_until = None;
                }
            }
            MoveDir::Move {
                target,
                speed,
                angle,
            } => {
                let distance = (f64::from(speed) * f64::from(delta) * f64::from(0.01_f32)) as f32;
                let (sin, cos) = dnf_game::global::math::ToRadian(f64::from(angle)).sin_cos();
                for (value, axis) in self.position.iter_mut().zip([sin, cos]) {
                    *value = value.wrapping_add((distance * axis as f32) as i32);
                }
                if self.reached(target, angle) {
                    self.position = target;
                    self.segment += 1;
                    if self.segment == row.moves.len() {
                        return Ok(false);
                    }
                }
            }
        }
        ProcAnimation(&mut self.clock, now)?;
        Ok(!IsEnd(&self.clock))
    }
}

impl CNRDSkillCutScene {
    /// ACD680 读取完整 ETC，ANI 和 IMG 像素延迟到实际使用时由公共缓存装入。
    pub(super) fn load(assets: &mut Assets) -> Result<Self> {
        assets.mount("skill-cutscene-resources.json")?;
        Ok(Self {
            rows: skill_cutscene::parse(&assets.pvf.read(skill_cutscene::TABLE)?)?,
            pending: Vec::new(),
            current: None,
        })
    }

    /// 4EA176 保留本机及已验明来源的 19h 通知顺序，播放中收到的请求直接丢弃。
    pub(super) fn collect(&mut self, player: &mut PlayerCharacter) {
        let job = getJob(&player.skill_environment);
        for (skill, facing) in player.effects.skill_cutscenes.drain(..) {
            if self.current.is_none()
                && let Some(i) = self
                    .rows
                    .iter()
                    .position(|r| r.job == job && r.skill == skill)
            {
                self.pending.push((i, facing));
            }
        }
    }

    /// ACD7E0 匹配频道与翻转条件。首个可播请求独占当前实例，其余不会排队补播。
    fn advance(
        &mut self,
        assets: &mut Assets,
        now: i32,
        on_air: bool,
        screen_x: i32,
    ) -> Result<()> {
        let enabled = assets.options.game.0[GameSettings::SKILL_CUTSCENE] != 0;
        if !enabled {
            self.pending.clear();
            // ACD38F 跳到 ACD489，只更新相邻两次绘制的时间基准，不销毁正在播放的 ANI。
            if let Some(p) = &mut self.current {
                p.last = now;
            }
            return Ok(());
        }
        let next = self
            .pending
            .drain(..)
            .find(|&(i, _)| !self.rows[i].onair_only || on_air);
        if let Some((row, facing)) = next {
            let entry = &self.rows[row];
            let mirrored = match entry.flip_type {
                1 => facing != MovementDirection::Right,
                2 => screen_x < 250,
                _ => false,
            };
            // ACD957 取首帧裁剪宽，BCBC60 以整除二的中心反射。右沿锚点只需换算一次。
            let mirror_anchor = if mirrored {
                let clip = assets.animation(&entry.ani_file)?;
                let frame = &clip.frames[0];
                let (image, number) = frame
                    .image
                    .as_ref()
                    .context("missing skill cutscene image")?;
                let width = assets.sprite(image, *number)?.width as i32;
                Some(VIEW_WIDTH - width % 2 + 2 * frame.position[0])
            } else {
                None
            };
            self.current = Some(Playback {
                row,
                clock: CreateAnimation(assets.game_animation(&entry.ani_file)?, now)?,
                mirror_anchor,
                position: entry.start,
                segment: 0,
                wait_until: None,
                last: now,
            });
        }
        if let Some(p) = &mut self.current
            && !p.advance(&self.rows[p.row], now)?
        {
            self.current = None;
        }
        Ok(())
    }
}

impl DungeonScene {
    /// 插图用界面毫秒时钟。房间镜头只参与类型 2 的初始选边，之后不跟随角色。
    pub(crate) fn advance_skill_cutscene(
        &mut self,
        assets: &mut Assets,
        active: &mut ActiveCharacter,
        now: i32,
        on_air: bool,
    ) -> Result<()> {
        self.skill_cutscene.collect(&mut active.player);
        let x = self
            .world
            .screen_position(active.player.runtime.position(), Layer::Normal)[0];
        self.skill_cutscene.advance(assets, now, on_air, x)
    }

    /// ACD3C5 → BCBC60 按屏幕坐标绘制。反射整条轨迹与逐段反射起点、目标及角度等价。
    pub(crate) fn draw_skill_cutscene(&self, scene: &mut Scene, assets: &mut Assets) -> Result<()> {
        let Some(p) = &self.skill_cutscene.current else {
            return Ok(());
        };
        if assets.options.game.0[GameSettings::SKILL_CUTSCENE] == 0 {
            return Ok(());
        }
        let path = &self.skill_cutscene.rows[p.row].ani_file;
        let mut position = p.position;
        if let Some(anchor) = p.mirror_anchor {
            position[0] = anchor - position[0];
        }
        let id = scene.add_control(
            Control::new(
                "skill-cutscene",
                position,
                Parameters::Animation { path: path.clone() },
            )?,
            assets,
        )?;
        // ETC 的入场、回弹和退出位移相对同一屏幕边缘，镜像轨迹从右边缘量取。
        if p.mirror_anchor.is_some() {
            scene.align_right_from(id.index());
        } else {
            scene.align_left_from(id.index());
        }
        scene.sync_game_animation(id, &p.clock, p.mirror_anchor.is_some(), 1.)
    }
}

#[cfg(test)]
#[path = "skill_cutscene/skill_cutscene_test.rs"]
mod tests;
