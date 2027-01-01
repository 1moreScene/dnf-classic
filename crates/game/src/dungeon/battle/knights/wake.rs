//! CNSoldier +6F8 的起身、首次接触、同族通知与领主移除回调。
use crate::global::animation::{AnimationSetPause, CreateAnimation, IsEnd, IsPause, ProcAnimation};
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::dungeon::battle) enum Start {
    Nearby,
    Immediate,
    Guard,
    Idle,
}

/// 8149B0、813C50、813D60 只安装附加动作 4。后三种在 7C3DD7、7C3E15、7C623C
/// 收到第三参数 1，构造器通过 809E30 直接进入阶段二。装备召唤的 60108 走相同工厂。
pub(in crate::dungeon::battle) fn expeller_start(id: u16) -> Option<Start> {
    match id {
        701 | 702 => Some(Start::Nearby),
        _ if native_rtti::expeller(id) => Some(Start::Nearby),
        704 | 705 | 50063 => Some(Start::Immediate),
        _ => None,
    }
}

/// 8179D0 和 80CF40 均以等待、倒计时、播放三个阶段控制起身。
pub(in crate::dungeon::battle) struct Wake {
    wake_playing: bool,
    wake_at: Option<i32>,
    distance: i32,
}

impl Monster {
    /// 811730 初始化为状态 22。80CEC0 只在主体结束后才装配缓存的装备，首帧没有普通站立层。
    pub(in crate::dungeon::battle) fn init_knight(&mut self, now: i32) -> Result<()> {
        if let Some(p) = &self.data.statue {
            self.wake = Some(Wake {
                wake_playing: false,
                wake_at: None,
                distance: p.distance,
            });
            self.set_extra(0, now, &mut vec![])?;
            AnimationSetPause(&mut self.animation, true, now)?;
            return Ok(());
        }
        let Some(p) = self.data.knight.as_ref() else {
            return Ok(());
        };
        let start = p.start;
        self.wake = Some(Wake {
            wake_at: (start == Start::Guard).then(|| now.wrapping_add(5000)),
            wake_playing: matches!(start, Start::Idle | Start::Immediate),
            distance: 200,
        });
        self.knight = Some(Box::new(Knight {
            visual: visual::Instance::new(&p.visual, now)?,
            stomp_ready: now.wrapping_add(1000),
            phase: -1,
            scale: 1.,
            since: now,
            next: now,
            next_defense: now.wrapping_add(100),
            ..Default::default()
        }));
        if start != Start::Idle {
            self.set_extra(4, now, &mut vec![])?;
            if start != Start::Immediate {
                AnimationSetPause(&mut self.animation, true, now)?;
            }
        }
        Ok(())
    }

    /// +304D 与存活状态共同限制 AI 和远端普通状态，死亡仍由公共流程接手。
    pub(in crate::dungeon::battle) fn soldier_sleeping(&self) -> bool {
        self.hp > 0 && self.wake.is_some()
    }

    /// 80A070 读取 +300C，包含 HP 包之前先到达的 1Dh/13h。
    pub(in crate::dungeon::battle) fn soldier_legs_broken(&self) -> bool {
        self.knight.as_ref().is_some_and(|k| k.legs_broken)
    }

    /// 813C8D 和 810528 关闭 +3009。其余派生更新在 +300B 置位后停止查询防御。
    pub(super) fn soldier_can_defend(&self) -> bool {
        !matches!(self.info.monster_index, 701 | 704)
            && self.knight.as_ref().is_some_and(|k| k.phase < 1)
    }

    /// 809D10 在受击时与 80CF40 的敌人矩形命中共用两秒计时，不因后续受击延后。
    pub(in crate::dungeon::battle) fn trigger_soldier(&mut self, now: i32) {
        if self
            .wake
            .as_ref()
            .is_some_and(|k| !k.wake_playing && k.wake_at.is_none())
        {
            self.order_soldier_wake(now);
        }
    }

    /// 809DF0 直接重置两秒计时并写阶段一，不重设或暂停已经播放的主体。
    fn order_soldier_wake(&mut self, now: i32) {
        if let Some(k) = &mut self.wake {
            k.wake_playing = false;
            k.wake_at = Some(now.wrapping_add(2000));
        }
    }

    /// 80CF0F 请求方向一。4FC970 在双方独立执行，忽略 Z 和伪装中的目标。
    pub(in crate::dungeon::battle) fn seek_soldier_target(
        &mut self,
        player: &PlayerCharacter,
        party: &PartyFrame<'_>,
        apcs: &[Apc],
        now: i32,
    ) {
        if self
            .wake
            .as_ref()
            .is_none_or(|k| k.wake_playing || k.wake_at.is_some())
        {
            return;
        }
        if party.controller {
            self.right = true;
        }
        if self.in_entrance_range(
            [self.wake.as_ref().unwrap().distance; 2],
            player,
            party,
            apcs,
        ) {
            self.trigger_soldier(now);
        }
    }

    /// 80CFE7 恢复当前主体。80D034…80D15D 依次装配部件、恢复待机、发声、应用缩放并开放抓取。
    pub(in crate::dungeon::battle) fn advance_knight_wake(&mut self, now: i32) -> Result<bool> {
        if !self.soldier_sleeping() {
            return Ok(false);
        }
        let k = self.wake.as_mut().unwrap();
        if !k.wake_playing {
            if k.wake_at.is_none_or(|at| now.wrapping_sub(at) < 0) {
                if !IsPause(&self.animation) {
                    self.advance_body(now)?;
                }
                return Ok(true);
            }
            k.wake_playing = true;
            AnimationSetPause(&mut self.animation, false, now)?;
            return Ok(true);
        }
        self.advance_body(now)?;
        if !IsEnd(&self.animation) {
            return Ok(true);
        }
        self.wake = None;
        let map_spawn = self.is_map_monster();
        if let Some(k) = &mut self.knight {
            k.awake = true;
            k.since = now;
            k.next = now;
            let p = self.data.knight.as_ref().unwrap();
            k.scale = match p.start {
                Start::Idle => p.ints[0] as f32 * 0.01,
                Start::Guard
                    if self.info.monster_index != 50064
                        && (self.info.monster_index != 50068 || map_spawn) =>
                {
                    1.1
                }
                _ => 1.,
            };
        }
        // 80D0AC → 7A6A30 → 4FBC70 移除 [fixture]，使抓取、牵引和装备目标读取活动类别。
        let position = self.position();
        self.data.display.change_category(
            &mut self.dynamic_display,
            &mut self.fixed_origin,
            position,
            24,
            false,
        );
        self.state_changed = true;
        self.attack_motion.extra = None;
        self.animation = CreateAnimation(self.data.idle.clip.clone(), now)?;
        ProcAnimation(&mut self.animation, now)?;
        self.refresh_instance_clip();
        if let (Some(tag), _) = ai_sound::soldier_sounds(self.info.monster_index) {
            self.native.sound_groups.push((-1, Some(tag)));
        }
        // 80D0E0…80D0FB 检查地图放置和守卫构造标志，仅有组 24 的派生守卫取本句。
        if map_spawn && self.data.knight.as_ref().is_some_and(|p| p.start == Start::Guard) {
            self.request_speech(24, Some(0), false);
        }
        Ok(false)
    }

    /// 80F8E1…80F96F 在 702 完成起身后通知一次。仅当前控制席向同伴发布消息。
    pub(in crate::dungeon::battle) fn call_soldiers(&mut self, controller: bool) -> bool {
        if self.info.monster_index != 702 || self.hp <= 0 {
            return false;
        }
        let k = self.knight.as_mut().unwrap();
        if !k.awake || k.called {
            return false;
        }
        k.called = true;
        if controller {
            self.knight_message(0x0e, vec![]);
        }
        true
    }
}

impl Battle {
    /// 80E4A0 遍历本房的 CNSoldier，排除通知源。已起身对象不重播。
    pub(in crate::dungeon::battle) fn wake_other_soldiers(&mut self, source: usize, now: i32) {
        for (i, m) in self.monsters.iter_mut().enumerate() {
            if i != source && m.knight.is_some() && !m.acknowledged && m.soldier_sleeping() {
                m.order_soldier_wake(now);
            }
        }
    }

    /// 80F980 先由 501AA0 校验控制者和对象。0Eh 没有额外参数，接收和本地完成共用 +311D。
    pub(super) fn receive_soldier_call(&mut self, sender: u16, object: [u16; 2], now: i32) -> bool {
        let Some(i) = self.monsters.iter().position(|m| {
            m.identity() == object
                && m.master() == Some(sender)
                && m.info.monster_index == 702
                && m.hp > 0
                && !m.acknowledged
        }) else {
            return false;
        };
        let k = self.monsters[i].knight.as_mut().unwrap();
        if !std::mem::replace(&mut k.called, true) {
            self.wake_other_soldiers(i, now);
        }
        true
    }

    /// 80B68F…80B6EC 只在移除领主后、与本地角色敌对且仍在状态 22 时启动 809DF0。
    pub(in crate::dungeon::battle) fn soldier_boss_removed(
        &mut self,
        player: &PlayerCharacter,
        now: i32,
    ) {
        for m in &mut self.monsters {
            if !m.acknowledged
                && m.knight.is_some()
                && m.soldier_sleeping()
                && m.enemy_of_character(player, player.runtime.combat_team())
            {
                m.order_soldier_wake(now);
            }
        }
    }
}
