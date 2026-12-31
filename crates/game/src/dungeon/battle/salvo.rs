//! 7FF7C0、8501D0。派生攻击仍走通用投掷、静止创建、预警及控制席位的对象编号。
use crate::global::animation::{GetAnimationFrameIndex, GetDelaySum, IsEnd};
use super::*;
use super::thrown::THROW_WARNING;
use crate::passive_object::ObjectDefinition;

/// 800373 的五份粒子各自携带角度，不能用相同的直线模板覆盖。
pub(super) fn projectiles(pvf: &Archive, id: u16, slot: usize, out: &mut Vec<Throw>) -> Result<()> {
    if (id,slot)==(1081,6) {
        // 7E91F7、7E922F、7E925D、7E9293 各组依次朝本向及反向发射。
        for (name,y) in [("straight",0),("round",40)] {
            let object=Projectile::load(pvf,30543,&format!("monster/headlessknight/particle/{name}.ptl"))?;
            for reverse in [false, true] {
                out.push(Throw {
                    reverse: Some(reverse),
                    life: object.lifetime().context("missing horse life")?,
                    object: object.clone(),
                    offset: [20,y,0],
                    after_frame: 4,
                    yaw: 0,
                });
            }
        }
    }
    let mut add =
        |object: Projectile, offset: [i32; 3], after_frame: usize, yaw: i16| -> Result<()> {
            let life = object.lifetime().unwrap_or(-1);
            out.push(Throw {
                reverse: None,
                object,
                offset,
                life,
                after_frame,
                yaw,
            });
            Ok(())
        };
    // 84A7A0 表中 3、4、5、6 对应单发、分帧三发、同帧五发和投弹。after_frame 采用严格大于。
    if id == 900 {
        match slot {
            3 | 4 => {
                let stone=Projectile::load(pvf,30372,"monster/goblin/particle/throwstone.ptl")?;
                for &after in if slot==4 {&[1,5,9][..]} else {&[1][..]} {
                    add(stone.clone(),[20,0,60],after,0)?;
                }
            }
            5 => {
                for suffix in ["up1","up2","","down1","down2"] {
                    let path=format!("monster/goblin/particle/throwstone{suffix}.ptl");
                    add(Projectile::load(pvf,30372,&path)?,[20,0,60],1,0)?;
                }
            }
            6 => add(Projectile::load(pvf,30370,"monster/goblin/particle/aimingbomb.ptl")?,[20,0,60],1,0)?,
            _=>{}
        }
    }
    // 81BF50、7EF070、7EF140、7DA295、7EA431 都经 +2CC 复制粒子。
    // 同一帧各自有独立的实例号和发射标志，保留原 PTL 轴和俯仰。
    let group: Option<(u32, &str, &[&str], [i32; 3], usize)> = match (id, slot) {
        // 7D9A00 仅在原槽四第六帧后脱下 9 号装备并投头。
        (1094, 4) => Some((30540, "monster/skeleton/particle/", &["head"], [73,0,86], 5)),
        // 7DE38B → +2D4 复制 ThrowWeb，第四帧后交给 +2CC。
        (_, 2) if native_rtti::atlas(id) => Some((30110,"monster/magma/particle/",&["throwweb"],[65,0,50],4)),
        (_, 0) if native_rtti::araclotho(id) => Some((
            30100,
            "passiveobject/common/particle/",
            &["missilegerocenter", "missilegeroleft", "missilegeroright"],
            [60, 0, 30],
            2,
        )),
        (_, 1) if native_rtti::araclotho(id) => Some((
            30200,
            "monster/spider/particle/",
            &["bossmissile1", "bossmissile3"],
            [60, 0, 30],
            0,
        )),
        (50073, 5) | (50074 | 50075, 4) | (50076, 8) => Some((
            30402,
            "monster/skeleton/particle/",
            &["rollingboneup", "rollingbonedown"],
            [0; 3],
            2,
        )),
        (50096, 2) => Some((
            343,
            "monster/dingo_humpri/particle/",
            &[
                "minecenter",
                "mineleft",
                "mineright",
                "minelongleft",
                "minelongright",
            ],
            [30, 0, 100],
            3,
        )),
        _ => None,
    };
    if let Some((index, root, names, offset, frame)) = group {
        for name in names {
            let obj = Projectile::load(pvf, index, &format!("{root}{name}.ptl"))?;
            let yaw = obj.initial_yaw()?;
            add(obj, offset, frame.saturating_sub(1), yaw)?;
        }
    }
    match (id, slot) {
        (_, 2 | 3) if get_up::can_jump(id) => {
            // 6CAB56 的 FE72A0 是 CNHunterMaster。其余来源保持 AlexSpittle.atk。
            let spit = Projectile::load_with_attack(pvf, 30003,
                "monster/hunter/particle/hunterspittle.ptl", get_up::hunter_master(id).then_some(0))?;
            // 81C0BB、81C12F…81C1D8，单发与三连发均按当前帧判等。
            let frames: &[(usize, i16)] = if slot == 2 {
                &[(6, 0)]
            } else {
                &[(8, 0), (10, 45), (12, 320)]
            };
            for &(frame, yaw) in frames {
                add(spit.clone(), [70, 0, 50], frame - 1, yaw)?;
            }
        }
        // 8079E3 逐个复制五份相同的 PTL，速度和角度由控制者独立取样。
        (32,1)=>{
            let bullet=Projectile::load(pvf,30002,"monster/golem/particle/stgolembullet.ptl")?;
            for _ in 0..5 {add(bullet.clone(),[85,0,55],2,0)?;}
        }
        // 807910 在第三帧通过 +2CC 发射一颗青铜弹。
        (34 | 61124, 1) => add(Projectile::load(pvf,30009,"monster/new_golem/particle/brgolembullet.ptl")?,[85,0,55],2,0)?,
        (31 | 50008, 1) => add(Projectile::load(pvf,30027,if id==31 {"monster/golem/particle/stonelaser.ptl"}else{"monster/new_golem/particle/stonelaser.ptl"})?,[90,0,60],2,0)?,
        (50008, 3) => add(
            Projectile::load(pvf, 30026, "monster/new_golem/particle/stoneblade.ptl")?,
            [70, 0, 135],
            6,
            0,
        )?,
        (50004, 3) => add(
            Projectile::load(pvf, 30023, "monster/goblin/particle/aimingbomb.ptl")?,
            [0, 0, 60],
            2,
            0,
        )?,

        (_, 2) if native_rtti::evil_eye(id) => {
            for suffix in ["center", "centerleft", "centerright", "left", "right"] {
                let path =
                    format!("passiveobject/monster/evileye/particle/missilegero{suffix}.ptl");
                let obj = Projectile::load(pvf, 30302, &path)?;
                let angle = obj.initial_yaw()?;
                add(obj, [60, 0, 98], 4, angle)?;
            }
        }
        // 84EE10 严格大于帧 2 时首次进入 +6F0。84E770 使用共用冰弹粒子和施术者朝向。
        (_, 0) if native_rtti::sharedo(id) => add(
            Projectile::load(pvf, 30058, "passiveobject/common/particle/icemissile.ptl")?,
            [20, 0, 60],
            2,
            0,
        )?,
        (50062, 0 | 1) => {
            let star = Projectile::load(pvf, 30079, "monster/goblin/particle/suriken.ptl")?;
            if slot == 0 {
                // 84EC00、84ECC0、84ED80。一次抽取整组，四枚共享同一原点。
                for yaw in [0, 90, 180, 270, 45, 135, 225, 315] {
                    add(star.clone(), [20, 0, 60], 2, yaw)?;
                }
                let rock =
                    Projectile::load(pvf, 30065, "passiveobject/common/particle/redrock.ptl")?;
                for yaw in [310, 340, 20, 50] {
                    add(rock.clone(), [20, 0, 50], 2, yaw)?;
                }
            } else {
                // 84EAF0。第 3 帧开始，每隔两帧发射四枚。
                for n in 0..24 {
                    add(star.clone(), [20, 0, 60], 2 + n / 4 * 2, (n * 15) as i16)?;
                }
            }
        }
        (50062, 2) => add(
            Projectile::load(pvf, 30077, "monster/goblin/particle/aimingbomb.ptl")?,
            [20, 0, 60],
            2,
            0,
        )?,
        _ => (),
    }
    Ok(())
}

/// 静止对象按原编号预加载，单次创建时再写入地图相关参数。
pub(super) fn stationary(pvf: &Archive, id: u16) -> Result<BTreeMap<u16, Arc<ObjectDefinition>>> {
    let mut result = BTreeMap::new();
    if native_rtti::hollow_eye(id) {
        result.insert(30005, ObjectDefinition::load(pvf, 30005)?.into());
    }
    if native_rtti::evil_eye(id) {
        for index in [30305, 48029, 30301] {
            result.insert(index, ObjectDefinition::load(pvf, index.into())?.into());
        }
    }
    if id==60011 {result.insert(40002,ObjectDefinition::load(pvf,40002)?.into());}
    // 8483B0 的 +3058 与 848820 覆盖后的编号分别经过 848E21 创建。
    if native_rtti::goblin_suicide(id) {
        result.insert(30055, ObjectDefinition::load(pvf, 30055)?.into());
    }
    if native_rtti::krazy_ivan(id) {
        result.insert(40008,ObjectDefinition::load(pvf,40008)?.into());
    }
    if id == 17 {
        result.insert(THROWN_BODY, ObjectDefinition::load(pvf, u32::from(THROWN_BODY))?.into());
    }
    if matches!(id, 17 | 1006 | 50073..=50076 | 50095) {
        result.insert(THROW_WARNING, ObjectDefinition::standalone_warning(pvf, 1)?.into());
    }
    for &index in match id {
        500 => &[30051u16,30052][..],
        501 => &[1006u16,1007,30051,30052][..],
        502 => &[30032u16,30033,30051,30052][..],
        50000 => &[261u16][..],
        1006 => &[30505u16][..],
        1038 | 1039 => &[30523u16][..],
        3002 => &[1025u16][..],
        _ if native_rtti::titan(id) => &[48043u16][..],
        _ if native_rtti::hela(id) => &[30320u16][..],
        50004 => &[30043u16][..],
        id if matches!(id, 76 | 78) || native_rtti::tau_beast(id) => &[30022u16][..],
        77 | 61140 => &[30055u16][..],
        3001 => &[30068u16][..],
        3000 => &[48029,46003][..],
        50073 => &[30401][..],
        50096 => &[340][..],
        904 => &[30555][..],
        60021 => &[44001][..],
        60023 => &[30563][..],
        60024 => &[30567][..],
        _ => &[],
    } {
        result.insert(index, ObjectDefinition::load(pvf, index.into())?.into());
    }
    Ok(result)
}

/// 83EC74…83ECCF 只对 X 使用当前朝向，Y 取脚下，Z 传零。收发共用落点。
pub(super) fn tau_impact([x, y, _]: [i32; 3], right: bool) -> [i32; 3] {
    [x + if right { 110 } else { -110 }, y, 0]
}

/// 7FF841、7FFBAD 和 7FFB48 的创建位置。收发两端共用同一份图宽和方向计算。
pub(super) fn placement(
    index: u16,
    [x, y, z]: [i32; 3],
    right: bool,
    map: &CNRDMap,
) -> ([i32; 3], i32) {
    if index == 30305 {
        return ([x, y, z], 0);
    }
    laser_placement([x,y,z],right,map,[85,107])
}

/// 808540、7FF841、831430 先从主体到地图边缘计算整段数，再单独偏移发射点。
pub(super) fn laser_placement([x,y,z]:[i32;3],right:bool,map:&CNRDMap,[dx,dz]:[i32;2])->([i32;3],i32) {
    let distance = if right {
        map.columns() as i32 * 16 - x
    } else {
        x
    };
    (
        [x + if right { dx } else { -dx }, y, z + dz],
        distance.max(0) / 100,
    )
}

impl Monster {
    /// 85087B 同一状态八不会进入 850490。8508B8 和 850951 在模式四复用目标和下标，
    /// 84F073 只给原槽零重置发射开关。两席均须保留已经消费的发射记录。
    pub(super) fn retains_salvo(&self, previous: State) -> bool {
        previous == self.state && self.info.monster_index == 50062
            && matches!(previous, State::Attack(i) if self.data.skills[i].index == 2)
    }

    /// 850730 在进入招式时按房间顺序缓存有效敌人。84FE30 把首发下标清零，无目标则 8508DC 改为原槽零。
    pub(super) fn lock_bomb_target(
        &mut self,
        scene: &[crate::action::Candidate],
        now: i32,
    ) -> Result<()> {
        let Some(me) = self.object_candidate() else {
            return Ok(());
        };
        let subject = crate::action::Subject {
            me,
            objects: scene,
            frame: 0,
            master: me.master,
            hit: None,
            removed: None,
            attacker: None,
        };
        // 8507B7…8507E3 保存指针、截断的角度和距离。目标离场后不可按发射者的新位置重算。
        self.native.aim = subject.enemies().next().map(|t| (
            t.key,
            crate::passive_object::projectile_direction(me.position, t.position) as i16,
            crate::global::motion::GetDistanceObject(me.position, t.position, false),
        ));
        if self.native.aim.is_none()
            && let Some(slot) = self.data.attack_slot(0)
        {
            self.switch(State::Attack(slot), now)?;
        }
        Ok(())
    }

    /// 800162 在状态 17 装入附加槽零，原攻击下标继续用于校验发射。
    pub(super) fn eye_laser(&self) -> bool {
        native_rtti::evil_eye(self.info.monster_index)
            && matches!(self.state,State::Attack(i) if self.data.skills[i].index==1)
    }

    /// 7FF841 先出引导线，7FF92B 再请求状态 17。接收端只消费状态和物件包。
    pub(super) fn eye_frame(
        &mut self,
        map: &CNRDMap,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        now: i32,
        entered: &mut Vec<usize>,
        target: Option<[i32; 3]>,
    ) -> Result<()> {
        let State::Attack(i) = self.state else {
            return Ok(());
        };
        let Some(frame) = GetAnimationFrameIndex(&self.animation) else {
            return Ok(());
        };
        let slot = self.data.skills[i].index;
        let index = match slot {
            0 if frame >= 5 && !self.native.fired => 30305,
            1 if self.attack_motion.extra == Some(0) && !self.native.fired => 30301,
            1 if self.attack_motion.extra.is_none()
                && frame >= 3
                && self.native.guide.is_none() =>
            {
                48029
            }
            1 if self.attack_motion.extra.is_none() && frame >= 8 => {
                self.set_extra(0, now, entered)?;
                self.state_changed = true;
                return Ok(());
            }
            3 if frame >= 5 && !self.native.fired => {
                self.native.fired = true;
                if let Some([x,y,_]) = target {
                    self.native.thunder = Some([x,y]);
                    self.native.sounds.extend(["EYE_APPEAR","BEFORE_THUNDER"]);
                }
                return Ok(());
            }
            _ => return Ok(()),
        };
        let (pos, level) = placement(index, self.position(), self.right, map);
        let def = self.data.attack_motion.stationary[&index].clone();
        let handle = self.native_stationary(
            player,
            party,
            now,
            self.identity(),
            def,
            pos,
            self.right.into(),
            level,
            false,
        )?;
        self.record_eye_stationary(index, handle);
        Ok(())
    }

    /// 7FF8E3、7FFB88 和 7FFC5A 在 4FA918 的控制权检查之外消费发射标记，接管时不补发。
    pub(super) fn record_eye_stationary(&mut self, index: u16, handle: u32) {
        if index == 48029 {
            self.native.sounds.push("STONE_LASER_READY");
            self.native.guide = Some(handle);
        } else {
            if index == 30301 { self.native.sounds.push("STONE_LASER_FIRE"); }
            self.native.fired = true;
        }
    }
}

impl Monster {
    /// 6CB520 取投弹者，6C8923 取地面物件。只由原物件的发布席位分配子对象号。
    pub(super) fn publish_followups(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        now: i32,
    ) -> Result<()> {
        self.publish_followup_range(player, party.summons, party.seat, !party.others.is_empty(), now, false)
    }

    /// 6C9970 的命中派生紧随 13h，先于原投射物 17h。计时派生保持逐帧发布。
    pub(super) fn publish_followup_range(
        &mut self, player: &mut PlayerCharacter, summons: &mut summon::Registry,
        seat:u8, networked:bool, now:i32, after_contact:bool,
    )->Result<()> {
        let master = self.identity();
        for i in 0..self.objects.instances.len() {
            let o = &mut self.objects.instances[i];
            if (o.definition.index==30360)!=after_contact {continue;}
            let Some(parent) = o.peer_id.filter(|id| self.objects.published.contains(id)) else {
                continue;
            };
            let Some((def, level)) = o.followup(true) else {
                continue;
            };
            let (owner, direction) = followup_source(def.index, o.motion.right, (!self.acknowledged).then_some(master), parent);
            let pos = o.position();
            o.finish_followup()?;
            let start=summons.created.len();
            self.publish_stationary(player,summons,seat,networked,now,owner,def,pos,direction,level,false)?;
            if after_contact {summons.contact_creations.extend(summons.created.drain(start..));}
        }
        Ok(())
    }
}
impl Battle {
    /// 只从仍存活的原对象取定义，校验发射席位、坐标、等级和一次性标志。
    pub fn receive_followup(
        &mut self,
        sender: u16,
        p: &dnf_protocol::peer::StationaryObjectPacket<0>,
        now: i32,
    ) -> Result<bool> {
        let Some(seat) = self.roster.members.iter().position(|v| *v == Some(sender)) else {
            return Ok(false);
        };
        if sender == self.local_actor()
            || p.identity[0] != dnf_protocol::peer::passive_network(seat as u8)
            || p.identity[1] == u16::MAX
            || self.has_object(p.identity)
        {
            return Ok(false);
        }
        for m in &mut self.monsters {
            let master = m.identity();
            for o in &mut m.objects.instances {
                let Some(parent) = o.peer_id.filter(|id| id[0] == p.identity[0]) else {
                    continue;
                };
                if p.index == 30391 && p.owner == Some(master) && p.direction.horizontal() {
                    let pos = p.position.map(i32::from);
                    let Some(def) = o.accept_mirror_spark(pos, p.parameter, now) else {
                        continue;
                    };
                    let attack = m.attack_values();
                    m.objects.create_at_level(
                        def,
                        pos.map(|v| v as f32),
                        p.direction.initial_right(),
                        now,
                        p.parameter,
                    )?;
                    let child = m
                        .objects
                        .instances
                        .last_mut()
                        .context("missing MagicMirrorSpark")?;
                    child.receive_projectile(p.identity);
                    child.inherit_monster(&attack);
                    return Ok(true);
                }
                let Some((def, level)) = o.followup(false) else {
                    continue;
                };
                let (owner, direction) = followup_source(def.index, o.motion.right, (!m.acknowledged).then_some(master), parent);
                if o.dead
                    || p.direction != direction
                    || Some(owner) != p.owner
                    || def.index != u32::from(p.index)
                    || level != p.parameter
                    || o.position() != p.position.map(i32::from)
                {
                    continue;
                }
                o.finish_followup()?;
                m.install_stationary(p, def, now)?;
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// 60D664 的地雷使用方向 4，6CB520 和 6C07C0 由投放者按当前弹体朝向创建。
fn followup_source(
    index: u32,
    right: bool,
    master: Option<[u16; 2]>,
    parent: [u16; 2],
) -> ([u16; 2], dnf_protocol::peer::ObjectDirection) {
    match index {
        40002 => (parent, dnf_protocol::peer::ObjectDirection::Neutral),
        30008 | 30024 | 30078 | 30371 | 30044 | 30045 | 30361 => (master.unwrap_or(parent), right.into()),
        _ => (parent, true.into()),
    }
}

impl Monster {
    /// +2CC 的收发共用原槽已装载的投射物。堕落守护者的派生实现直接复用 MOB 投掷资料。
    pub(super) fn uses_particle_packet(&self, i: usize) -> bool {
        let skill = &self.data.skills[i];
        !skill.throws.is_empty() && (skill.particle_packet || self.fallen_guardian())
    }

    /// 803F60、804050、7DA375 和 7EA50E。只在实际到达发射帧时取当前目标位置。
    pub(super) fn derived_frame(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        now: i32,
        target: [i32; 3],
    ) -> Result<()> {
        let State::Attack(i) = self.state else {
            return Ok(());
        };
        let frame = GetAnimationFrameIndex(&self.animation).unwrap_or_default();
        let id = self.info.monster_index;
        let slot = self.data.skills[i].index;
        let [x, y, z] = self.position();
        let [tx, ty, _] = target;
        let dir = if self.right { 1 } else { -1 };
        let n = self.attack_motion.emitted;
        if (id,slot)==(900,1) && n==0 && frame>=2 {
            self.hodor_boost(now);
            self.attack_motion.emitted+=1;
        }
        // 8398F0 和 839A10。冰针按目标当前位置铺开，第二组同帧四个预警。
        match (id, slot) {
            (_, 1) if native_rtti::keraha(id) && n < 4 && frame == 3 + n * 2 => {
                self.native
                    .markers
                    .push([tx + dir * (n as i32 - 2) * 100, ty]);
                self.attack_motion.emitted += 1;
            }
            (_, 2) if native_rtti::keraha(id) && n == 0 => {
                self.native.markers.extend(sorceress::cross([tx, ty]));
                self.attack_motion.emitted = 4;
            }
            // 852830 选择同一条 Y 线，851BC0 每次以施法者 X 为基准向前扩展。
            (_, 1) if self.data.attack_motion.kinol.is_some() && n < 4 && frame == 3 + n => {
                let line = *self.attack_motion.line.get_or_insert_with(|| {
                    ty + (player.runtime.damage.random_value() % 100) as i32 - 50
                });
                self.native
                    .markers
                    .push([x + dir * (n as i32 + 1) * 80, line]);
                self.attack_motion.emitted += 1;
            }
            // 851CF0 以原角度步长依次旋转，X 轴再做两倍伸展。
            (_, 2) if self.data.attack_motion.kinol.is_some() && n < 8 && frame == 2 + n => {
                let (sin, cos) = (n as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
                self.native.markers.push([
                    2 * ((x as f32 + 85. * sin) as i32) - x,
                    (y as f32 - 85. * cos) as i32,
                ]);
                self.attack_motion.emitted += 1;
            }
            _ => (),
        }
        let (index, level, count) = match (id, slot) {
            // 83EC8F 的控制权检查只包围 4FA3A0，震屏与声音各端独立执行。
            (_, 0) if native_rtti::tau_beast(id) && n == 0 && frame == 4 => (30022, 0, 1),
            (_, 2) if native_rtti::titan(self.info.monster_index) && n == 0 && frame == 11 => (48043, 0, 1),
            (50004, 4) if n == 0 && IsEnd(&self.animation) => (30043, 0, 1),
            (3001, 2) if n < 4 && frame == 2 + n => (30068, 10, n + 1),
            (3001, 3) if n == 0 => (30068, 10, 3),
            (50073, 4) if n == 0 && frame >= 2 => (30401, 0, 1),
            (50096, 1) if n == 0 && frame >= 5 => (340, self.data.attack_motion.mine_level, 1),
            _ => return Ok(()),
        };
        let def = self.data.attack_motion.stationary[&index].clone();
        for j in n..count {
            let pos = match (id, slot) {
                (_, 0) if index == 30022 => tau_impact([x, y, z], self.right),
                (50004, 4) => [x + dir * 30, y, z],
                (3001, 2) => [tx + dir * (j as i32 - 2) * 40, ty, 0],
                (3001, 3) => [
                    tx + if j == 1 { 0 } else { -30 * dir },
                    ty + (j as i32 - 1) * 30,
                    0,
                ],
                (50073, 4) => [x + dir * 60, y, z + 50],
                _ => [x, y, z],
            };
            self.native_stationary(
                player,
                party,
                now,
                self.identity(),
                def.clone(),
                pos,
                if index==30068 {dnf_protocol::peer::ObjectDirection::Neutral}else{self.right.into()},
                level,
                false,
            )?;
        }
        self.attack_motion.emitted = count;
        Ok(())
    }
}

/// 845D1F、845D5E、845E7A 的动作派生特效。在加载模板时解析原文件。
pub(super) fn effects(pvf: &Archive, id: u16) -> Result<Vec<(String, Arc<AnimationClip>)>> {
    let mut clips = Vec::new();
    if id == 15 {
        for name in [
            "ef_earthquake",
            "ef_earthquakestrong",
            "tangasaxeafterimage",
        ] {
            let path = format!("monster/tau/tangasanimation/{name}.ani");
            let ani = Animation::parse_for_playback(&pvf.read(&path)?)?;
            clips.push((path, AnimationClip::from_animation(&ani)?.into()));
        }
    }
    // 7DA179、7DA1F8、7DA257 从各自的动画目录建立两个一次性动画。
    if let Some(name) = match id {
        50073 => Some("hyde"),
        50074 => Some("szak"),
        50075 => Some("zakasiya"),
        50076 => Some("culad"),
        _ => None,
    } {
        let path = format!("monster/skeleton/animation_{name}skeleton/effect_burrowup.ani");
        let ani = Animation::parse_for_playback(&pvf.read(&path)?)?;
        clips.push((path, AnimationClip::from_animation(&ani)?.into()));
        for part in ["floor", "loop"] {
            let path =
                format!("monster/skeleton/animation_{name}skeleton/effect_summonbone{part}.ani");
            let ani = Animation::parse_for_playback(&pvf.read(&path)?)?;
            clips.push((path, AnimationClip::from_animation(&ani)?.into()));
        }
    }
    Ok(clips)
}

impl Monster {
    /// 845C96、845E15，两次独立的 51F090 以绝对位置登记，斧影反向绘制。
    pub(super) fn derived_effects(&mut self, player: &mut PlayerCharacter, now: i32) -> Result<()> {
        let (State::Attack(i), Some(frame)) = (self.state, GetAnimationFrameIndex(&self.animation))
        else {
            return Ok(());
        };
        let slot = self.data.skills[i].index;
        // 83EBDF…83ED04 的 +300C 独立于 15h 创建计数，观察端先收到冲击波也要震屏。
        if native_rtti::tau_beast(self.info.monster_index) && !self.native.fired {
            let shake = match (slot, frame) {
                (0, 4) => {
                    self.native.sounds.push("TAU_GROUND_HIT");
                    [2, 500]
                }
                (2, 1) => [5, GetDelaySum(&self.animation)],
                _ => return Ok(()),
            };
            self.native.fired = true;
            self.objects.outputs.push((0, self.position(), self.right, crate::action::Command::Shake(shake)));
            return Ok(());
        }
        let effects = &self.data.attack_motion.effects;
        if effects.is_empty() {
            return Ok(());
        }
        if self.info.monster_index != 15 {
            // 7DAD65 经 7D9E50 单独登记现身动画，不能与召骨的两层混播。
            let [(path, clip), effects @ ..] = effects.as_slice() else {
                return Ok(());
            };
            if std::mem::take(&mut self.attack_motion.emerging) {
                let [x, y, _] = self.position();
                player
                    .particles
                    .animation(path, clip, [x, y, 0], now)?
                    .motion
                    .right = self.right;
            }
            if matches!(
                (self.info.monster_index, slot),
                (50073, 5) | (50074 | 50075, 4) | (50076, 8)
            ) && frame >= 1
                && !self.native.fired
            {
                let [x, y, _] = self.position();
                for (path, clip) in effects {
                    player
                        .particles
                        .animation(
                            path,
                            clip,
                            [x + if self.right { 50 } else { -50 }, y, 0],
                            now,
                        )?
                        .motion
                        .right = self.right;
                }
                self.native.fired = true;
            }
            return Ok(());
        }
        if !matches!(slot, 2 | 3) {
            return Ok(());
        }
        let [x, y, z] = self.position();
        let dir = if self.right { 1 } else { -1 };
        let (n, point, face) = match frame {
            2 if self.attack_motion.emitted == 0 => {
                (slot - 2, [x + dir * 55, y, z + 195], self.right)
            }
            4.. if self.attack_motion.emitted < 2 => (2, [x - dir * 196, y, z + 21], !self.right),
            _ => return Ok(()),
        };
        let (path, clip) = &self.data.attack_motion.effects[n];
        player
            .particles
            .animation(path, clip, point, now)?
            .motion
            .right = face;
        self.attack_motion.emitted = if n == 2 { 2 } else { 1 };
        Ok(())
    }
}

impl Battle {
    /// 60F920 给出直径 600 和敌对标志 1。6B6EFA 用地面距离比较半径，827F00 则只比较队伍。
    pub(super) fn resolve_disenchant(&mut self, player: &mut PlayerCharacter) -> Result<()> {
        for i in 0..self.monsters.len() {
            let source = &mut self.monsters[i];
            let center = source.native.disenchant.take();
            if center.is_none() {
                if !native_rtti::soul_eter(source.info.monster_index)
                    || source.attack_motion.emitted > 0
                    || !GetAnimationFrameIndex(&source.animation).is_some_and(|n| n >= 8)
                {
                    continue;
                }
                let State::Attack(s) = source.state else {
                    continue;
                };
                match source.data.skills[s].index {
                    3 => {
                        source.attack_motion.emitted = 1;
                        let point = source.position();
                        for actor in std::iter::once(&mut *player).chain(self.apcs.iter_mut()
                            .filter(|a| !a.acknowledged && !a.unsummoning()).map(|a| &mut a.player)) {
                            for o in &mut actor.objects.instances {
                                if o.ghost_contains(point) { o.destroy()?; }
                            }
                        }
                        continue;
                    }
                    2 => source.attack_motion.emitted = 1,
                    _ => continue,
                }
            }
            let in_range =
                |point| center.is_none_or(|pos| crate::global::motion::GetDistanceObject(pos, point, false) <= 600 / 2);
            if source.enemy_of_character(player, player.runtime.combat_team())
                && !player.runtime.hp.dead
                && in_range(player.runtime.position())
            {
                player.disenchant()?;
            }
            for apc in &mut self.apcs {
                if !apc.acknowledged
                    && !apc.unsummoning()
                    && source.enemy_of_character(&apc.player, apc.team)
                    && in_range(apc.player.runtime.position())
                {
                    apc.player.disenchant()?;
                }
            }
            let (before, rest) = self.monsters.split_at_mut(i);
            let (source, after) = rest.split_first_mut().expect("current monster");
            for other in before.iter_mut().chain(after) {
                if source.opposes(other) && in_range(other.position()) {
                    other.disenchant();
                }
            }
        }
        Ok(())
    }
}

impl Monster {
    /// 6CEAA7 复用敌我关系，观察者换招后仍按原发射席位创建 30391。
    pub(super) fn advance_mirrors(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        now: i32,
    ) -> Result<()> {
        let me = self.instance_candidate();
        let mut shots = Vec::new();
        let scene = crate::action::Subject {
            me,
            objects: player.objects.action_scene(),
            frame: 0,
            master: me.master,
            hit: None,
            removed: None,
            attacker: None,
        };
        for o in &mut self.objects.instances {
            let local = o.peer_id.is_some_and(|id| self.objects.published.contains(&id));
            shots.extend(o.mirror_sparks(&scene, local));
        }
        for (def, pos, right, amount) in shots {
            self.native_stationary(
                player,
                party,
                now,
                self.identity(),
                def,
                pos,
                right.into(),
                amount,
                false,
            )?;
        }
        Ok(())
    }
}
