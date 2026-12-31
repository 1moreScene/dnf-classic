//! 495313、7ACFA5、7AD4A0 的 CNAIMonster 入场。模板共享，触发与播放进度归各实例。
use crate::global::animation::{
    AnimationSetPause, CreateAnimation, GetAnifRotateAngle, GetAnimationFrameIndex, IsEnd,
    IsPause, ProcAnimation, Rewind,
};
use super::*;
use crate::combat::relation::{EnemyRelationContext, in_enemy_rectangle};
use crate::passive_object::AttachedAnimation;
use dnf_pvf::monster::additional::Field;

/// 495313 与 7C8932 使用相同的两个闭区间进入 CNAIMonster 工厂。
pub(super) fn ai_monster(index: u16) -> bool {
    matches!(index, 56000..=60000 | 61000..=65500)
}

/// 494E15、495339 只解释普通 MAP 行。+5E 是入场标志，同一行的副本都从原始记录解读。
pub(super) fn placement(info: &MapMonster, mut point: [i32; 3]) -> ([i32; 3], bool) {
    let marked = info.prefix == 0 && ai_monster(info.monster_index) && point[2] >= 10000;
    if marked {
        point[2] = 0;
    }
    (point, marked && info.list_index < 100)
}

pub(super) struct Entry {
    pub(super) motion: Motion,
    area: [i32; 2],
    object: Option<Motion>,
    rise: Option<Box<Rise>>,
}

struct Rise {
    layers: Vec<(i32, Motion)>,
    curse: Option<[i32; 4]>,
}

impl Entry {
    /// 7E862E 取附加动作零作主体。7E5550 的公共两层之外，7E58E0 另挂服装。
    pub(super) fn ghoul(
        morgan: Option<&Doc>,
        mut load: impl FnMut(usize) -> Result<Option<Motion>>,
    ) -> Result<Self> {
        let mut motion = |i| load(i)?.with_context(|| format!("missing CNGhoul motion {i}"));
        let body = motion(0)?;
        let mut layers = vec![(-100, motion(1)?), (100, motion(2)?)];
        let curse = if let Some(mob) = morgan {
            layers.push((200, motion(3)?));
            let params = mob.field("[int data]")?;
            // 7E7351…7E73CA 按半径、附加参数、伤害、等待时间读取，ACT 则先写伤害。
            Some([params.integer(2)?, params.integer(0)?, params.integer(1)?, params.integer(3)?])
        } else {
            None
        };
        Ok(Self {
            motion: body,
            object: None,
            area: [200, 200],
            rise: Some(Box::new(Rise { layers, curse })),
        })
    }

    /// 904705…9047BF 与 5117A1…511896。第二项为空时不创建临时对象。
    pub(super) fn load(
        mob: &Doc,
        owner: &str,
        mut load: impl FnMut(&str) -> Result<Option<Motion>>,
    ) -> Result<Option<Self>> {
        let mut entry = None;
        for row in mob.additional() {
            if let (_, Field::Entry(files, area)) = row? {
                entry = Some((files, area));
            }
        }
        // 5117C2、7ACFED…7ACFF5 都检查空入口。事件怪可借用带标记的 MAP 行，
        // 该行仍由 495346 清 Z，不能要求它具有原摆放怪物的入场 ACT。
        let Some((files, area)) = entry else { return Ok(None) };
        let mut read = |name: &str| {
            let path = relative(owner, name)?;
            load(&path)?.with_context(|| format!("missing come in animation: {path}"))
        };
        Ok(Some(Self {
            rise: None,
            motion: read(&files[0])?,
            area,
            object: files
                .get(1)
                .filter(|f| !f.is_empty())
                .map(|f| read(f))
                .transpose()?,
        }))
    }
}

/// 7AD58A…7AD636 的临时显示对象拥有自己的时钟和原朝向，不登记为第二只怪物。
pub(super) struct Object {
    right: bool,
    body: AttachedAnimation,
    subs: AttachedLayers,
    next: usize,
}

impl Object {
    /// 临时对象的主体与附层都按自身创建时刻推进，不受入场首帧暂停影响。
    fn advance(&mut self, motion: &Motion, now: i32) -> Result<()> {
        let frames = ProcAnimation(&mut self.body.clock, now)?;
        Motion::advance_layers(&mut self.subs, now)?;
        motion.attach_frames(
            &mut self.subs,
            &mut self.next,
            &frames,
            now,
            GetAnifRotateAngle(&self.body.clock),
        )
    }
}

impl Monster {
    /// 7E856F 零参数分支以状态 17 等待起身，不与 CNAIMonster 的状态 18 混用。
    pub(super) fn rising(&self) -> bool {
        self.state == State::ComeIn && self.data.come_in.as_ref().is_some_and(|e| e.rise.is_some())
    }

    /// 7E65A9、7E7300。第一次退出起身时才创建光环，收到控制端站立包也走同一入口。
    pub(super) fn finish_rise(&mut self, previous: State, now: i32) -> Result<()> {
        if previous == State::ComeIn
            && self.hp > 0
            && let Some(curse) = self.data.come_in.as_ref().and_then(|e| e.rise.as_ref()?.curse)
        {
            self.act_effects.apply(
                crate::action::Command::CurseAura(curse),
                &self.data.act_resources,
                now,
            )?;
        }
        Ok(())
    }

    /// 7AD648 先固定入场主体第零帧，扩展 ACT 的临时对象在此期间独立播放。
    pub(super) fn prepare_entrance(&mut self, now: i32) -> Result<()> {
        if self.rising() {
            self.right = true;
            ProcAnimation(&mut self.animation, now)?;
        }
        AnimationSetPause(&mut self.animation, true, now)?;
        if let Some(motion) = self.data.come_in.as_ref().and_then(|e| e.object.as_ref()) {
            let body = AttachedAnimation {
                offset: [0; 2],
                scale: 1.,
                ground: false,
                path: motion.body.clone(),
                clock: CreateAnimation(motion.clip.clone(), now)?,
                layer: 0,
            };
            let mut object = Box::new(Object {
                right: self.right,
                body,
                subs: vec![],
                next: 0,
            });
            object.advance(motion, now)?;
            self.entrance_object = Some(object);
        }
        Ok(())
    }

    /// 7AD63C 切换主对象方向前记录临时对象朝向，负层、主体、非负层按原顺序绘制。
    pub fn entrance_layers(
        &self,
    ) -> Option<(bool, impl Iterator<Item = (&AttachedAnimation, [i32; 2])>)> {
        let o = self.entrance_object.as_ref()?;
        let (back, front) = o
            .subs
            .split_at(o.subs.partition_point(|(sub, _)| sub.layer < 0));
        Some((
            o.right,
            back.iter()
                .map(|(s, p)| (s, *p))
                .chain(std::iter::once((&o.body, [0; 2])))
                .chain(front.iter().map(|(s, p)| (s, *p))),
        ))
    }

    /// 4FC970 只选活动敌人，+51C 排除伪装者。范围在世界坐标上测试，和相机无关。
    pub(super) fn in_entrance_range(
        &self,
        area: [i32; 2],
        player: &PlayerCharacter,
        party: &PartyFrame<'_>,
        apcs: &[Apc],
    ) -> bool {
        self.enemy_in_rectangle(area, player, party, apcs).is_some()
    }

    /// 4FC970 无输出容器时直接返回首个合格对象，起身反击还会读取它的 X 坐标。
    pub(super) fn enemy_in_rectangle(
        &self,
        area: [i32; 2],
        player: &PlayerCharacter,
        party: &PartyFrame<'_>,
        apcs: &[Apc],
    ) -> Option<[i32; 3]> {
        let inside =
            |pos, team: u16| in_enemy_rectangle(self.position(), pos, Some(team.into()), area);
        std::iter::once(player)
            .chain(party.others.iter().copied())
            .map(|p| (p, p.runtime.combat_team()))
            .chain(
                apcs.iter()
                    .filter(|a| !a.acknowledged && !a.unsummoning())
                    .map(|a| (&a.player, a.team)),
            )
            .find_map(|(p, team)| {
                (
                !p.runtime.hp.dead
                    && !p.effects.camouflaged
                    && inside(p.runtime.position(), team)
                    && EnemyRelationContext::dungeon(
                        self.team().into(),
                        team.into(),
                        self.confused(),
                        false,
                        0x111,
                    )
                ).then(|| p.runtime.position())
            })
            .or_else(|| party
                .before
                .iter()
                .chain(party.after)
                .find(|m| self.opposes(m) && !m.camouflaged() && inside(m.position(), m.team()))
                .map(Monster::position))
    }

    /// 7AD945 在控制端和接收端都检查范围。首次接近才重启动画，离开范围不回退。
    pub(super) fn advance_entrance(
        &mut self,
        player: &PlayerCharacter,
        party: &PartyFrame<'_>,
        apcs: &[Apc],
        now: i32,
    ) -> Result<()> {
        if let Some(object) = &mut self.entrance_object
            && let Some(motion) = self
                .data
                .come_in
                .as_ref()
                .and_then(|entry| entry.object.as_ref())
        {
            object.advance(motion, now)?;
        }
        if IsPause(&self.animation) {
            if party.controller || self.rising() {
                self.right = true;
            }
            if !self.in_entrance_range(self.data.come_in.as_ref().unwrap().area, player, party, apcs) {
                return Ok(());
            }
            Rewind(&mut self.animation, now)?;
            if let Some(rise) = self.data.come_in.as_ref().and_then(|e| e.rise.as_ref()) {
                for (layer, motion) in &rise.layers {
                    Self::attach_layer(&mut self.attached, motion, *layer, [0; 2], now)?;
                }
                self.native.sounds.push("BORROW_UP");
            }
        }
        let frames = ProcAnimation(&mut self.animation, now)?;
        self.advance_layers(&frames, now)?;
        // 7AD712…7AD751 首帧结束或整段播完时移除临时对象。
        if GetAnimationFrameIndex(&self.animation) != Some(0) || IsEnd(&self.animation) {
            self.entrance_object = None;
        }
        if IsEnd(&self.animation) {
            self.switch(State::Waiting, now)?;
        }
        Ok(())
    }
}
