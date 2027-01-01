//! 4A7269 的层号和 51F090 独立登记各有时钟。独立效果在主体回到待机后继续走完余帧。
use super::*;

struct ActionLayer {
    index: Option<usize>,
    path: String,
    layer: i32,
    origin: Option<([i32; 3], bool)>,
    clock: CNRDAnimation,
}

#[derive(Default)]
pub(super) struct Effects {
    layers: Vec<ActionLayer>,
    sounds: Vec<&'static str>,
    beam: bool,
    emitted: bool,
    return_point: Option<[i32; 3]>,
}

impl Pet {
    /// 888D40、894130、890F74 在移位前记下返回点，退态时独立于前置 ANI 的结束时间。
    pub(crate) fn remember_attack_origin(&mut self) {
        self.effects.return_point = Some(self.follow.position());
    }

    /// 8891A0、894530、8908B0 每次退态只执行一次移回。
    pub(crate) fn take_attack_origin(&mut self) -> Option<[i32; 3]> {
        if !self.attack.finished {
            return None;
        }
        self.effects.return_point.take()
    }
}

impl Effects {
    /// 88E635、88E69B 将两个动画复制给同一个世界位置，其他附层直接绑定宠物。
    fn add(
        &mut self,
        a: &mut Assets,
        info: &CreatureSkillInfo,
        index: usize,
        layer: i32,
        origin: Option<([i32; 3], bool)>,
        now: i32,
    ) -> Result<()> {
        let path = info
            .extra_motions
            .get(index)
            .context("missing CRE action layer")?;
        self.add_path(a, path, Some(index), layer, origin, now)
    }

    /// 890DC2..890F0E 复制各层的实际路径，不把另一状态的附层当作额外动作下标。
    fn add_path(
        &mut self,
        a: &mut Assets,
        path: &str,
        index: Option<usize>,
        layer: i32,
        origin: Option<([i32; 3], bool)>,
        now: i32,
    ) -> Result<()> {
        let clock = CreateAnimation(a.game_animation(path)?, now)?;
        self.layers.push(ActionLayer {
            index,
            path: path.to_owned(),
            layer,
            origin,
            clock,
        });
        self.layers.sort_by_key(|a| a.layer);
        Ok(())
    }

    /// 88DF10、88D8A0、88C060、890FB0、88ADB0 的换态次序，先撤回旧动作再安装新动作。
    pub(super) fn enter(
        &mut self,
        a: &mut Assets,
        info: &CreatureSkillInfo,
        species: u32,
        previous: Option<usize>,
        motion: usize,
        follow: &Follow,
        now: i32,
    ) -> Result<()> {
        self.layers
            .retain(|l| l.origin.is_some() && !(species == 10 && previous == Some(3)));
        if species == 10
            && motion == 3
            && let Some(point) = self.return_point
        {
            // 537490 的 +6A8、+6AC、+6B0 是状态 5 的主体与两层。+7F4 另挂计时动作。
            let origin = Some((point, follow.right));
            self.add(a, info, 3, 1, origin, now)?;
            self.add_path(a, &info.motions[4], None, 1, origin, now)?;
            for (&layer, path) in &info.layers[4] {
                if !path.is_empty() && a.pvf.find(path).is_ok() {
                    self.add_path(a, path, None, layer * 2, origin, now)?;
                }
            }
        }
        self.beam = false;
        self.emitted = false;
        match (species, previous) {
            (5, Some(4)) => self.sounds.push("NAZARL_SKILL_02"),
            (8, Some(4)) => self.sounds.push("WATER_TRAP"),
            _ => {}
        }
        let layers: &[(usize, i32)] = match (species, motion) {
            (2, 4) => &[(4, 1), (5, 2)],
            (3, 4) => &[(2, 1), (3, 2)],
            (5, 4) => &[(0, 2), (1, 4)],
            (8, 4) => &[(3, 1)],
            (10, 4) => &[(2, 1)],
            (11, 4) => &[(2, -1), (3, 1)],
            _ => &[],
        };
        for &(i, layer) in layers {
            self.add(
                a,
                info,
                i,
                layer,
                (species == 3).then(|| (follow.position(), follow.right)),
                now,
            )?;
        }
        let tags: &[&str] = match (species, motion) {
            (2, 4) => &["ENERGY_EXPLOSION_01"],
            (3, 4) => &["WING_RIFFLE_FIRE", "ENERGY_EXPLOSION_02"],
            (4, 3 | 4) | (5, 3) => &["WING_FLAP_05"],
            (5, 4) => &["WING_FLAP_05", "NAZARL_SKILL_01"],
            (8 | 10, 3) => &["WATER_RISE"],
            (8, 4) => &["WATER_PRE_TRAP"],
            (10, 4) => &["EARTHQUAKE_LAUNCH", "WATER_PRE_TRAP"],
            (11, 4) => &["ENERGY_CHARGE"],
            (12, 3) => &["BELZ_SKILL_01"],
            (13, 3) => &["WING_FLAP_03", "BELZEBE_SKILL"],
            (13, 4) => &["BELZEBE_OVERSKILL"],
            (22..=24, 3) => &["BRONZEPIG_SKILL"],
            (22..=24, 4) => &["BRONZEPIG_OVERKILL"],
            _ => &[],
        };
        self.sounds.extend_from_slice(tags);
        Ok(())
    }

    /// 88B13F 等蓄力附层结束，88B243、88B356 分别以左右方向发射。885690 只在第三帧挂接一次。
    pub(super) fn update(
        &mut self,
        a: &mut Assets,
        info: &CreatureSkillInfo,
        species: u32,
        motion: Option<usize>,
        frame: usize,
        follow: &Follow,
        now: i32,
    ) -> Result<bool> {
        let mut changed = false;
        for l in &mut self.layers {
            changed |= !ProcAnimation(&mut l.clock, now)?.is_empty();
        }
        if species == 11
            && motion == Some(4)
            && !self.beam
            && self
                .layers
                .iter()
                .any(|l| l.index == Some(3) && IsEnd(&l.clock))
        {
            self.beam = true;
            for right in [false, true] {
                self.add(a, info, 4, 1, Some((follow.position(), right)), now)?;
            }
            self.sounds.push("ENERGY_EXPLOSION_03");
            changed = true;
        }
        if species == 12 && motion == Some(3) && frame >= 3 && !self.emitted {
            self.emitted = true;
            self.add(a, info, 0, 1, None, now)?;
            changed = true;
        }
        // 88639C 在两枚 60022 都创建完成时播放一次投掷音。
        if species == 13 && motion == Some(3) && frame >= 3 && !self.emitted {
            self.emitted = true;
            self.sounds.push("THROW_BOMB");
        }
        self.layers.retain(|l| !IsEnd(&l.clock));
        Ok(changed)
    }

    /// 先交付动作切换及本帧追加的声音，避免重复播放同一段。
    pub(super) fn play(&mut self, audio: &mut SceneAudio, id: [u16; 2], x: i32) {
        for sound in self.sounds.drain(..) {
            audio.object_sound_group(id, x, -1, Some(sound));
        }
    }

    /// 同号层使用登记次序。两束光有各自的朝向，保持自身的锚点直至消失。
    pub(super) fn draw(
        &self,
        pet: &Pet,
        scene: &mut Scene,
        assets: &mut Assets,
        world: &MapScene,
        actor: u16,
        under: bool,
    ) -> Result<()> {
        for (i, node) in self
            .layers
            .iter()
            .enumerate()
            .filter(|(_, l)| (l.layer < 0) == under)
        {
            let (origin, right) = node
                .origin
                .unwrap_or_else(|| (pet.follow.position(), pet.follow.right));
            let position =
                world.screen_position(origin, pet.info.layer.unwrap_or(super::Layer::Normal));
            let id = scene.add_control(
                Control::new(
                    format!("creature-action-{actor}-{i}"),
                    position,
                    Parameters::Animation {
                        path: node.path.clone(),
                    },
                )?,
                assets,
            )?;
            scene.sync_game_animation(id, &node.clock, !right, 1.)?;
        }
        Ok(())
    }
}
