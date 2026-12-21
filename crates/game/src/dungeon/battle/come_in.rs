//! 495313、7ACFA5、7AD4A0 的 CNAIMonster 入场。模板共享，触发与播放进度归各实例。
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
}

impl Entry {
    /// 904705…9047BF 与 5117A1…511896。第二项为空时不创建临时对象。
    pub(super) fn load(
        mob: &Doc,
        owner: &str,
        mut load: impl FnMut(&str) -> Result<Option<Motion>>,
    ) -> Result<Self> {
        let mut entry = None;
        for row in mob.additional() {
            if let (_, Field::Entry(files, area)) = row? {
                entry = Some((files, area));
            }
        }
        let (files, area) = entry.with_context(|| format!("missing come in action: {owner}"))?;
        let mut read = |name: &str| {
            let path = relative(owner, name)?;
            load(&path)?.with_context(|| format!("missing come in animation: {path}"))
        };
        Ok(Self {
            motion: read(&files[0])?,
            area,
            object: files
                .get(1)
                .filter(|f| !f.is_empty())
                .map(|f| read(f))
                .transpose()?,
        })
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
        let frames = self.body.clock.advance(now)?;
        Motion::advance_layers(&mut self.subs, now)?;
        motion.attach_frames(
            &mut self.subs,
            &mut self.next,
            &frames,
            now,
            self.body.clock.rotation,
        )
    }
}

impl Monster {
    /// 7AD648 先固定入场主体第零帧，扩展 ACT 的临时对象在此期间独立播放。
    pub(super) fn prepare_entrance(&mut self, now: i32) -> Result<()> {
        self.animation.set_paused(true, now)?;
        if let Some(motion) = self.data.come_in.as_ref().and_then(|e| e.object.as_ref()) {
            let body = AttachedAnimation {
                offset: [0; 2],
                scale: 1.,
                ground: false,
                path: motion.body.clone(),
                clock: CNRDAnimation::new(motion.clip.clone(), now)?,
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
    fn in_entrance_range(
        &self,
        player: &PlayerCharacter,
        party: &PartyFrame<'_>,
        apcs: &[Apc],
    ) -> bool {
        let area = self.data.come_in.as_ref().unwrap().area;
        let inside =
            |pos, team: u16| in_enemy_rectangle(self.position(), pos, Some(team.into()), area);
        std::iter::once(player)
            .chain(party.others.iter().copied())
            .map(|p| (p, p.runtime.pvp_group.unwrap_or(0)))
            .chain(
                apcs.iter()
                    .filter(|a| !a.acknowledged && !a.unsummoning())
                    .map(|a| (&a.player, a.team)),
            )
            .any(|(p, team)| {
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
            })
            || party
                .before
                .iter()
                .chain(party.after)
                .any(|m| self.opposes(m) && inside(m.position(), m.team()))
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
        if self.animation.is_paused() {
            if party.controller {
                self.right = true;
            }
            if !self.in_entrance_range(player, party, apcs) {
                return Ok(());
            }
            self.animation.restart(now)?;
        }
        let frames = self.animation.advance(now)?;
        self.advance_layers(&frames, now)?;
        // 7AD712…7AD751 首帧结束或整段播完时移除临时对象。
        if self.animation.frame != Some(0) || self.animation.finished {
            self.entrance_object = None;
        }
        if self.animation.finished {
            self.switch(State::Waiting, now)?;
        }
        Ok(())
    }
}
