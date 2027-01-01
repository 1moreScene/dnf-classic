//! 50EF20 共同状态入口之后的派生回调。原始槽号取自技能声明，台词只通过 5041D0 的原组、下标读取。
use super::*;

#[derive(Default)]
pub(super) struct Instance {
    /// 87D275、7D8F09 等各派生类的首次命令位，其寿命与怪物相同。
    announced: bool,
}

/// 871021、87103D、8710A8、871A29、871A55、871AA6、871BAE、871BC3。
/// 宇宙恶魔的组 24 有直接调用和 501530 两种入口。
fn cosmofiend_line(kind: cosmofiend::Kind, slot: usize) -> Option<(usize, bool)> {
    use cosmofiend::Kind::*;
    Some(match (kind, slot) {
        (CNBraze, 2) | (CNOvergrowth, 1) => (0, true),
        (CNBraze, 3) => (1, true),
        (CNBraze | CNVapor, 4) | (CNOvergrowth, 2) => (2, false),
        (CNVapor, 5) => (3, true),
        (CNOvergrowth, 3) => (3, false),
        _ => return None,
    })
}

impl Monster {
    /// 7E2849、7E289A 与 7E297D 先说固定句，第二次抽取成功才覆盖第一句。
    fn entrance_attack_speech(&mut self, slot: usize) {
        if native_rtti::dingo(self.info.monster_index) {
            match slot {
                0 => self.request_etc_pair(2, Some(50), false), // 7E296F、7E297D
                2 => self.request_speech(24, Some(4), false),   // 7E28E5
                _ => {}
            }
        } else if self.info.monster_index == 50091 && slot == 0 {
            self.request_speech(24, Some(2), false); // 7E2A30
        }
    }

    /// 87D096…87D158 检查 +303C，接收 05 与本机发起共用同一状态回调。
    fn myojin_attack_feedback(&mut self, slot: usize) {
        if self.thief_chasing() {
            return;
        }
        let tag = match slot {
            0 => "R_THIEF_KNIFE_ATK",
            3 => {
                self.request_speech(24, Some(3), false); // 87D101
                "R_THIEF_THROW"
            }
            4 => "MYOJIN_LAUGH",
            5 => {
                self.request_speech(24, Some(5), false); // 87D147
                "MYOJIN_WHISTLE"
            }
            _ => return,
        };
        self.native.sounds.push(tag);
    }

    /// 7DC4D2、7DC5ED、7DC706 只在原状态零入口抽取，移动和等待之间的切换仍为原状态零。
    pub(super) fn derived_state_speech(&mut self, previous: State) {
        let id = self.info.monster_index;

        if self.state == State::Down {
            if cosmofiend::Kind::from_index(id).is_some() {
                self.request_speech(22, None, false); // 86EFB5
            }
            return;
        }
        if matches!(self.state, State::Waiting | State::Moving)
            && !matches!(previous, State::Waiting | State::Moving)
            && (native_rtti::atlas(id) || native_rtti::goliath(id) || native_rtti::titan(id))
        {
            self.request_etc_pair(0, None, true);
        }
        if id == 14 {
            match self.state {
                State::Custom(0) => self.request_speech(24, Some(2), false), // 841B78
                State::Custom(1) => {
                    self.request_etc_choice(0, 2, None, true); // 841ADC
                    self.native.sounds.push("TAU_ROAR");
                }
                _ => {}
            }
        }
        if self.dingo_guarding() {
            self.request_speech(24, Some(0), false); // 7E2849
            self.request_etc_pair(0, Some(50), false); // 7E288D、7E297D
        }
        let State::Attack(i) = self.state else { return };
        let slot = self.data.skills[i].index;
        match (id, slot) {
            // 7DB064、7DB2AB。两个骷髅的特殊攻击没有统一的动作下标。
            (50073, 4) | (50076, 7) => self.request_speech(24, Some(0), false),
            (_, 0) if native_rtti::atlas(id) => self.request_speech(24, Some(2), false), // 7DC599
            (_, 1) if native_rtti::goliath(id) || native_rtti::titan(id) => {
                self.request_speech(24, Some(3), false)
            } // 7DC49F、7DC6DD
            (_, 0) if crime_buffalo::general(id) || native_rtti::dark_elf_guard(id) => {
                self.request_etc_choice(0, 2, None, false)
            } // 7E02B1、7E12F5
            (_, _) if native_rtti::dingo(id) || id == 50091 => self.entrance_attack_speech(slot),
            (1081, 6) => self.request_speech(24, Some(7), false), // 7E9B1F
            (1081, 2 | 5) => self.request_speech(24, Some(4), false), // 7E9B6B
            (1081, 0 | 1 | 3 | 4) => self.request_etc_choice(0, 4, None, false), // 7E9C07
            (53, 2) => {
                self.native.sounds.push("FLYDRAGON_MAD"); // 802C45
                self.request_speech(24, Some(0), false); // 802C53
            }
            (1072 | 55012, _) => self.myojin_attack_feedback(slot),
            (770 | 771, _)
                if matches!(
                    self.control.target,
                    Some(crate::action::Key::Character(_) | crate::action::Key::Monster(_))
                ) =>
            {
                // 7EA0B6…7EA1E4 只有找到活动目标并申请火雨时才有这句。
                self.request_speech(24, Some(0), false);
            }
            _ => {
                if let Some((index, gate)) =
                    cosmofiend::Kind::from_index(id).and_then(|k| cosmofiend_line(k, slot))
                {
                    self.request_speech(24, Some(index), gate);
                }
            }
        }
    }

    /// 944751 的 +274 不要求先扣血，受击发言从原攻击信息读取元素。
    pub(in crate::dungeon::battle) fn native_target_speech(
        &mut self,
        attack: &AttackInfo,
        stuck: bool,
        controller: bool,
    ) {
        match self.info.monster_index {
            50091 => self.request_etc_pair(0, Some(10), false), // 7E1690、7E169E
            407 | 408 if attack.isValidElement(0) => self.request_speech(24, Some(2), false), // 7E6909
            _ if !stuck && controller => {
                if let Some(chance) = self.data.speech.hit_chance {
                    // 8246C1、824757 在控制端抽一次 D1。两次 +2D0 附带同一句，保留同帧最终文本。
                    self.request_speech_with_chance(24, Some(1), Some(chance));
                }
            }
            _ => {}
        }
    }

    /// 944736 的 +268 在 STUCK 同样进入。独立投射物不由持有者的本体回调发言。
    pub(in crate::dungeon::battle) fn kane_hit_speech(&mut self) {
        if self.info.monster_index == 1090
            && matches!(self.state, State::Attack(i) if self.data.skills[i].index != 4)
        {
            self.request_speech(0, None, false); // 7D830E
        }
    }

    /// +194 在主体动作推进之后执行，不随角色视野或控制权变化重置。
    pub(in crate::dungeon::battle) fn advance_native_speech(&mut self, controller: bool) {
        if self.hp <= 0 || self.acknowledged || self.data.speech.groups.is_empty() {
            return;
        }
        let id = self.info.monster_index;
        match id {
            1072 | 55012 if !self.speech.native.announced && self.hp < (self.max_hp() >> 1) => {
                self.speech.native.announced = true;
                // 87D38C 原版 audio.xml 也缺此键，保留请求，不借用口哨或其他语音。
                self.native.sounds.push("MYOJIN_ORDER");
                self.request_speech(24, Some(6), false); // 87D39C
            }
            1090 if !self.speech.native.announced && self.state_packet().state != 0 => {
                self.speech.native.announced = true;
                self.request_speech(25, None, false); // 7D8F09
            }
            _ if native_rtti::vinoshu(id) && controller => self.vinoshu_cast_speech(),
            _ => {}
        }
    }
}
