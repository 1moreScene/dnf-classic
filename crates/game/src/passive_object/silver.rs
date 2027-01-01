//! 679B30 的弹体接触。4FA3A0 的创建者取 +2B4，方向和发包控制域仍来自触发物件。
use crate::global::animation::SetfRotateAngle;
use crate::global::object::GetXPos;
use super::temporary::CNTemporaryHitData;
use super::*;
use crate::collision::CollisionBox;
use dnf_protocol::peer::StationaryObjectPacket;

/// 676C73 读取弹体方向，676C90 另取根创建者。子编号始终从原弹控制域分配。
#[derive(Clone, Copy)]
pub(super) struct ImpactSource {
    master: Key,
    owner: Identity,
    network: Option<u16>,
    unpublished: bool,
    right: bool,
}

impl PassiveObject {
    /// 676400、676480 在一次接触内增减 +244。只改本次受击的攻击副本，贯穿、重放和提前返回都不污染弹体。
    pub(crate) fn gunner_bullet_bonus(&self, weapon: Option<u32>, undead: bool) -> i32 {
        if self.gunner_bullet && weapon == Some(31967) && undead { 20 } else { 0 }
    }

    /// 43EE00 经 +198 回溯。没有上级时返回物件自身，不把本机控制者当成创建者。
    fn impact_source(&self) -> ImpactSource {
        let owner = self.attack_root();
        let master = match self.master {
            Some(key @ (Key::Character(_) | Key::Monster(_))) => key,
            _ if owner == self.local_identity() => Key::Passive(self.owner, self.id),
            _ => self.scene.iter().find(|c| c.network == Some(owner))
                .map_or(Key::Character(owner), |c| c.key),
        };
        ImpactSource {master, owner, network: self.peer_id.map(|id| id[0]),
            unpublished: self.creation.is_some(), right:self.motion.right}
    }
}

impl ObjectWorld {
    /// 同帧新生的上级可能尚未进入快照，先在当前登记表核对真实父链。
    pub(super) fn impact_source(&self, object: &PassiveObject) -> ImpactSource {
        let mut source=object.impact_source();
        let mut current=object;
        for _ in 0..self.instances.len() {
            let Some(Key::Passive(owner,id))=current.master else { break };
            if owner!=self.owner {break}
            let Some(parent)=self.instances.iter().find(|o|o.id==id) else {break};
            let root=parent.impact_source();
            source.master=root.master;
            source.owner=root.owner;
            current=parent;
        }
        source
    }

    /// 同一创建者可以同时有多颗弹。逐份比对原 13 的接触资格，完整匹配后才消耗一次。
    pub(super) fn receive_impact<const N:usize,T>(
        &mut self, p:&StationaryObjectPacket<N>, network:u16,
        pending:impl Fn(&PassiveObject,ImpactSource)->Option<T>,
        install:impl FnOnce(&mut Self,usize,ImpactSource,T)->Result<()>,
    )->Result<Option<bool>> {
        let Some(owner)=p.owner else {return Ok(None)};
        let mut recognized=self.owner==Some(owner);
        for (i,o) in self.instances.iter().enumerate() {
            if !o.gunner_contact_pending() || o.peer_id.is_none() {continue}
            let source=self.impact_source(o);
            if source.owner!=owner {
                recognized |= o.peer_id==Some(owner);
                continue;
            }
            recognized=true;
            if !o.remote || source.network!=Some(network) || p.direction!=source.right.into() {continue}
            let Some(hit)=pending(o,source) else {continue};
            if p.identity[0]!=network || p.identity[1]==u16::MAX || p.identity==owner
                || self.instances.iter().any(|o|o.peer_id==Some(p.identity))
                || !self.permits_creation(Some(source.master),u32::from(p.index)) {
                return Ok(Some(false));
            }
            let old=std::mem::replace(&mut self.remote,true);
            let result=install(self,i,source,hit);
            self.remote=old;
            return result.map(|()|Some(true));
        }
        Ok(recognized.then_some(false))
    }
}

/// 675F29 只记一次地形。15h 尚未送达和已经消费的接触不能都当作初始状态。
#[derive(Clone, Copy)]
enum Terrain {
    Flying,
    Recorded([i32; 3]),
    Consumed,
}

pub(super) struct ElementalBullet {
    remaining:i32,
    visible:bool,
    terrain: Terrain,
    bonus: [i32; 2],
    child: Arc<ObjectDefinition>,
    contacts: Vec<Impact>,
}

/// 677380 以弹药类型选取箭尾，普通弹与银弹只在资源上有区别。
pub(super) struct Arrow {
    clip: Arc<EffectClip>,
    direct: bool,
    /// 675F29 只在 +8FC 仍为 -1 时登记第一次位移碰撞，接收席等待 17 时保留该位置。
    pub(super) terrain: bool,
    impact: Option<([i32; 3], Option<(Identity, [i32; 3])>)>,
}

struct Impact {
    target: Identity,
    center: [i32; 3],
    bonus: i16,
    burn: Option<Vec<u8>>,
}

impl PassiveObject {
    /// 677D3B 保存发射时的两个伤害参数，换枪和重装都不能改变已发射的物件。
    pub(crate) fn install_elemental_bullet(&mut self, bonus: [i32; 2], child: Arc<ObjectDefinition>, remaining:i32,visible:bool) {
        match child.index {
            42006=> self.class_sound("R_SILVER_SHOT"),
            42003=> self.class_sound("R_FREEZE_SHOT"),
            _=>{}
        }
        self.gunner_ammo=Some(Box::new(ElementalBullet{bonus,child,remaining,visible,terrain:Terrain::Flying,contacts:Vec::new()}));
    }

    /// 679D9B 区分直接命中与弹体消失，两条路径只创建一份弩箭。
    pub(crate) fn install_arrow(&mut self, clip: Arc<EffectClip>, direct: bool) {
        self.gunner_arrow = Some(Box::new(Arrow {
            clip,
            direct,
            terrain: false,
            impact: None,
        }));
    }

    /// 675F38…675F6B 保存第一次地形碰撞点。6792E0 只允许没有地形碰撞的箭尾附着受体。
    pub(super) fn arrow_terrain(&mut self) -> bool {
        let position = self.position();
        let Some(arrow) = &mut self.gunner_arrow else {
            return false;
        };
        if arrow.direct {
            return false;
        }
        if !arrow.terrain {
            arrow.terrain = true;
            self.motion_emitters.clear();
            arrow.impact = Some((position, None));
        }
        true
    }

    /// 679C74…679F3E 银弹和冰冻弹按 Z、X 取样，爆炎弹直接取中心。STUCK 跳过附加攻击。
    /// 这两步都在武器耐久和 4AA706 贯穿抽样前，不能延迟到创建子物件或受体受击后执行。
    pub(crate) fn bullet_contact(
        &mut self,
        target: Identity,
        base: [i32; 3],
        contact: CollisionBox,
        categories: Option<&[usize]>,
        now: i32,
        mut random: impl FnMut() -> u32,
    ) -> Result<()> {
        if let Some(categories) = categories {
            self.bullet_impact(target, contact, base[1], categories, &mut random);
        }
        let mut position = self.position();
        let Some(arrow) = &mut self.gunner_arrow else {
            return Ok(());
        };
        if arrow.terrain {
            return Ok(());
        }
        if arrow.direct {
            position = contact.center();
            position[1] = base[1];
            for axis in [2, 0] {
                position[axis] += (random() % 6) as i32 - 3;
            }
        }
        arrow.impact = Some((position, Some((target, base))));
        if arrow.direct {
            self.finish_arrow(now)?;
        }
        Ok(())
    }

    /// 67924B、679DCB 发出的 ANI 拥有自己的时钟，复制弹道角并保留相对受体的位移。
    pub(super) fn finish_arrow(&mut self, now: i32) -> Result<()> {
        let x = GetXPos(self);
        let Some(arrow) = &mut self.gunner_arrow else {
            return Ok(());
        };
        if let Some((position, target)) = arrow.impact.take() {
            // 679E47…679E66 的直接箭尾按双方 X 比较，重合时朝左。6792B2 的注销箭尾沿弹道。
            let right = if arrow.direct {
                target.is_some_and(|(_, base)| x < base[0])
            } else {
                self.motion.right
            };
            let mut effect = arrow.clip.CreateDrawOnlyObject(now, position, right)?;
            SetfRotateAngle(
                &mut effect.animation,
                self.gunner_rotation.unwrap_or_default(),
            );
            if let Some((id, base)) = target {
                effect.follow_target = Some(id);
                effect.follow_offset = Some(std::array::from_fn(|i| position[i] - base[i]));
            }
            self.contact_effects.push(effect);
        }
        Ok(())
    }

    /// 679C74 成功且防御应答大于零才处理。676A85 对三类目标只加一次附加列。
    fn bullet_impact(
        &mut self,
        target: Identity,
        contact: CollisionBox,
        y: i32,
        categories: &[usize],
        mut random: impl FnMut() -> u32,
    ) {
        let Some(s) = &mut self.gunner_ammo else {
            return;
        };
        let mut center = contact.center();
        let extra=match s.child.index {
            42006 => categories.iter().any(|&id|matches!(id,7..=9)),
            42003 => categories.iter().any(|&id|matches!(id,0|1)),
            22213 => {
                if s.remaining <= 0 {return;}
                s.remaining-=1;
                categories.iter().any(|&id|matches!(id,2|3|19))
            }
            _=>unreachable!(),
        };
        if s.child.index!=22213 {
            center[1] = y + 1;
            for axis in [2,0] {
                let offset=(random()%60) as i32-30;
                if !self.remote {center[axis]+=offset;}
            }
        }
        let extra=if extra {s.bonus[1]} else {0};
        s.contacts.push(Impact {
            target,
            center,
            bonus: s.bonus[0].wrapping_add(extra) as i16,
            burn: None,
        });
    }

    /// 679C74 和 676E50 未通过防御或次数门时，不进入弹种的 99 读列。
    pub(super) fn current_bullet_contact(&self, target: Identity) -> Option<u32> {
        let s = self.gunner_ammo.as_ref()?;
        (s.contacts.last()?.target == target).then_some(s.child.index)
    }

    /// 676A85 的类别加成和 679C8D 的随机坐标在强化分支也只取一次。
    pub(super) fn take_bullet_impact(&mut self, target: Identity) -> Option<(Arc<ObjectDefinition>, [i32; 3], i16)> {
        let s = self.gunner_ammo.as_mut()?;
        let i = s.contacts.iter().position(|c| c.target == target)?;
        let hit = s.contacts.swap_remove(i);
        Some((s.child.clone(), hit.center, hit.bonus))
    }

    /// 676E50 只给非空受体读取技能。679410 的地形碰撞没有受体，不能追加灼伤。
    pub(super) fn flame_bullet(&self) -> bool {
        self.gunner_ammo.as_ref().is_some_and(|s| s.child.index == 22213)
    }

    /// 676F26…6770AB 命中时写同一个 CNFireExplosion 的加成和异常槽。次数在 bullet_impact 已扣过。
    pub(super) fn reinforce_flame(&mut self, target: Identity, damage: i32, burn: Vec<u8>) {
        if let Some(hit) = self.gunner_ammo.as_mut().and_then(|s| s.contacts.last_mut())
            && hit.target == target && hit.burn.is_none() {
            hit.bonus = hit.bonus.wrapping_add(damage as i16);
            hit.burn = Some(burn);
        }
    }

    /// 676AEC 的女枪被动只从银弹分支取出光属性定点接触。
    pub fn silver_bullet(&self)->bool{
        self.gunner_ammo.as_ref().is_some_and(|s|s.child.index==42006)
    }

    /// 命中回调先判断是否需要执行额外的防御查询。
    pub fn elemental_bullet(&self) -> bool {
        self.gunner_ammo.is_some()
    }
}

impl ObjectWorld {
    /// APC 的 13 与本体共用创建、注销队列。下一次该角色判交只允许命中已指定的目标。
    pub fn queue_bullet_impact(
        &mut self,
        p: &dnf_protocol::peer::HitPacket,
        now: i32,
    ) -> Result<()> {
        let Some(i) = self
            .instances
            .iter()
            .position(|o| o.local_identity() == p.attacker && o.gunner_contact_pending())
        else {
            return Ok(());
        };
        self.queue_bullet_impact_at(i, p.target, now)
    }

    /// 已绑定原碰撞源的练习场命中直接使用所在槽，避免按可能复用的网络编号再次查找。
    pub(super) fn queue_bullet_impact_at(&mut self, i: usize, target: Identity, now: i32) -> Result<()> {
        let mut out = Vec::new();
        self.shoot_gunner_contact(i, target, now, &mut out)?;
        self.contact_messages.extend(out);
        Ok(())
    }

    /// 676A29 在接触时已确定坐标。十八字节主体之后是武器伤害开关和一项带符号短整数。
    pub fn shoot_bullet_impact(
        &mut self,
        source: usize,
        target: Identity,
        now: i32,
        out: &mut Vec<PeerMessage>,
    ) -> Result<Option<usize>> {
        let Some(o) = self.instances.get(source).filter(|o| !o.remote) else {
            return Ok(None);
        };
        let parent = self.impact_source(o);
        let o=&mut self.instances[source];
        if o.flame_bullet() {
            let s = o.gunner_ammo.as_mut().unwrap();
            let Some(i) = s.contacts.iter().position(|c| c.target == target) else {return Ok(None)};
            let hit = s.contacts.swap_remove(i);
            let blast = s.explosion(parent, hit.center, Some(&hit));
            out.extend(self.create_flame(blast,now)?);
            return Ok(None);
        }
        let Some((definition, center, bonus)) = o.take_bullet_impact(target) else {
            return Ok(None);
        };
        let position = center.map(|v| v as i16);
        let mut data = [0; 21];
        data[..18].copy_from_slice(
            &CNTemporaryHitData {
                target,
                contact: CollisionBox {
                    origin: position.map(f32::from),
                    size: [0.; 3],
                },
                reaction: false,
            }
            .encode(),
        );
        data[18] = 1;
        data[19..].copy_from_slice(&bonus.to_le_bytes());
        self.publish_temporary_child(parent, definition, position, 0, &data, now, out).map(Some)
    }

    /// 676C97、6753B1 与 5F69E4 的同一个临时命中工厂。附加数据按创建者提供的实际长度发送。
    pub(super) fn publish_temporary_child(
        &mut self,
        parent: ImpactSource,
        definition: Arc<ObjectDefinition>,
        position: [i16; 3],
        parameter: i32,
        data: &[u8],
        now: i32,
        out: &mut Vec<PeerMessage>,
    ) -> Result<usize> {
        let index = definition.index.try_into()?;
        let i = self.install_temporary_child(
            parent,
            definition,
            position,
            parameter,
            data,
            now,
            parent.network.map(|network| (network, None)),
        )?;
        if let Some(identity) = self.instances[i].peer_id {
            self.published.insert(identity);
            // 已登记对象由 retire_published 负责 17，避免 destroy 再往普通队列补一份。
            self.instances[i].action_requests = Some(Vec::new());
            out.push(
                StationaryObjectPacket {
                    owner: Some(parent.owner),
                    identity,
                    index,
                    parameter,
                    position,
                    direction: parent.right.into(),
                    data: [],
                }
                .message_with_additional_data(data),
            );
        }
        Ok(i)
    }

    /// 4FA3A0 保留调用者传入的根身份，6BE8C0 写入创建参数，6BE9D0 消费同一份接触与异常尾部。
    pub(super) fn install_temporary_child(
        &mut self,
        parent: ImpactSource,
        definition: Arc<ObjectDefinition>,
        position: [i16; 3],
        parameter: i32,
        data: &[u8],
        now: i32,
        binding: Option<(u16, Option<u16>)>,
    ) -> Result<usize> {
        let id = self.stationary_with_binding(
            ObjectSpawn {
                definition,
                level: parameter,
                master: Some(parent.master),
            },
            position.map(i32::from),
            parent.right,
            now,
            binding,
        )?;
        let i = self
            .instances
            .iter()
            .rposition(|o| o.id == id)
            .context("missing temporary bullet contact")?;
        self.instances[i].bind_temporary_contact(data)?;
        Ok(i)
    }

    /// 94500B 只消费已接收的父弹命中，方向、身份、目标、随机区间和弹药倍率必须都匹配。
    pub fn receive_bullet_contact(
        &mut self,
        p: &StationaryObjectPacket<21>,
        network: u16,
        now: i32,
    ) -> Result<Option<bool>> {
        let shot=CNTemporaryHitData::decode(&p.data[..18])?;
        self.receive_impact(p,network,|o,_| {
            let s=o.gunner_ammo.as_ref()?;
            if !matches!(p.index,42003|42006) || p.parameter!=0 || u32::from(p.index)!=s.child.index
                || shot.contact.origin!=p.position.map(f32::from) || shot.contact.size!=[0.;3]
                || p.data[16..19]!=[0,0,1] {return None}
            // X、Z 取父弹命中框的随机偏移。Y 取控制席当时的位置，不取观察席的预测位置。
            let n=s.contacts.iter().position(|hit|hit.target==shot.target
                && hit.bonus.to_le_bytes()==p.data[19..]
                && [0,2].into_iter().all(|a|(-30..30).contains(&p.position[a].wrapping_sub(hit.center[a] as i16))))?;
            Some((n,s.child.clone()))
        }, |world,i,source,(n,definition)| {
            world.install_temporary_child(source,definition,p.position,p.parameter,&p.data,now,Some((network,Some(p.identity[1]))))?;
            world.instances[i].gunner_ammo.as_mut().unwrap().contacts.remove(n);
            Ok(())
        })
    }
}

/// 676E50 每颗弹体独立计数，命中与位移碰撞共用一个上限。22213 自己走 ANI 攻击框。
pub(super) struct Explosion {
    source: ImpactSource,
    definition: Arc<ObjectDefinition>,
    position: [i16; 3],
    data: Vec<u8>,
}

impl ElementalBullet {
    /// 676EBF 无受体时只有尺寸 WORD，普通命中加伤害 WORD，强化命中再加 26 字节灼伤。
    fn explosion(&self, source: ImpactSource, position: [i32; 3], hit: Option<&Impact>) -> Explosion {
        let mut data = 100u16.to_le_bytes().to_vec();
        if let Some(hit) = hit {
            data.extend(hit.bonus.to_le_bytes());
            if let Some(burn) = &hit.burn {
                data.extend_from_slice(burn);
            }
        }
        Explosion {
            source,
            definition: self.child.clone(),
            position: position.map(|v| v as i16),
            data,
        }
    }
}

impl PassiveObject {
    /// 675F29 记录第一次地形碰撞，6793DC 排除指定接触，将高度夹到非负值。
    pub(super) fn flame_terrain(&mut self, mut position: [i32; 3]) {
        if let Some(s) = &mut self.gunner_ammo
            && s.child.index == 22213
            && s.visible
            && s.remaining > 0
            && matches!(s.terrain, Terrain::Flying)
        {
            // 676E5F…676E77 在 4A8E70 判断控制权之前两席均扣次。收到 15h 不再扣。
            s.remaining -= 1;
            position[2] = position[2].max(0);
            s.terrain = Terrain::Recorded(position);
        }
    }

    /// 679410 由创建端在本次地图更新后创建，观察席保留坐标核对 15。
    pub(super) fn take_flame_terrain(&mut self) -> Option<Explosion> {
        if self.remote {
            return None;
        }
        let Terrain::Recorded(position) = self.gunner_ammo.as_ref()?.terrain else {
            return None;
        };
        let source = self.impact_source();
        let s = self.gunner_ammo.as_mut()?;
        s.terrain = Terrain::Consumed;
        Some(s.explosion(source, position, None))
    }
}

impl ObjectWorld {
    /// 677109 使用父弹真实网络域和当前朝向，不提交一次额外的定点命中。
    pub(super) fn create_flame(
        &mut self,
        blast: Explosion,
        now: i32,
    ) -> Result<Option<PeerMessage>> {
        let Explosion {
            source,
            definition,
            position,
            data,
        } = blast;
        let index = definition.index.try_into()?;
        let id = self.stationary_with_binding(
            ObjectSpawn {
                definition,
                level: 0,
                master: Some(source.master),
            },
            position.map(i32::from),
            source.right,
            now,
            source.network.map(|network| (network, None)),
        )?;
        let child = self
            .instances
            .iter_mut()
            .rfind(|o| o.id == id)
            .context("missing flame explosion")?;
        child.apply_creation_data(&data)?;
        let packet = StationaryObjectPacket {
            owner: Some(source.owner),
            identity: child.peer_id.unwrap_or_default(),
            index,
            parameter: 0,
            position,
            direction: source.right.into(),
            data: [],
        };
        let Some(identity) = child.peer_id else {
            // 枪口已经越界时父弹尚未分配网络域。子弹随同一批 15h 取号，再由父弹提交 17h。
            if source.unpublished {
                child.stationary_creation = Some(Box::new(StationaryCreation::Additional(packet, data)));
            }
            return Ok(None);
        };
        self.published.insert(identity);
        child.action_requests = Some(Vec::new());
        Ok(Some(packet.message_with_additional_data(&data)))
    }

    /// 944F66…94500B 接收父弹接触或首次地形，验证次数、创建域、朝向及附加区。
    pub fn receive_flame<const N: usize>(
        &mut self,
        p: &StationaryObjectPacket<N>,
        network: u16,
        now: i32,
    ) -> Result<Option<bool>> {
        self.receive_impact(p,network,|o,source| {
            if o.dead || !o.flame_bullet() || p.index!=22213 || p.parameter!=0 {return None}
            let s=o.gunner_ammo.as_ref()?;
            let hit=s.contacts.iter().position(|c|c.center.map(|v|v as i16)==p.position
                && s.explosion(source,c.center,Some(c)).data==p.data);
            // 676EBF 空受体只写尺寸。4、30 字节必须已有接触，不能借用地形次数。
            if hit.is_none() && (!s.visible || p.position[2]<0 || matches!(s.terrain,Terrain::Consumed)
                || matches!(s.terrain,Terrain::Flying) && s.remaining<=0
                || s.explosion(source,p.position.map(i32::from),None).data!=p.data) {return None}
            Some((hit,s.child.clone()))
        },|world,i,source,(hit,definition)| {
            let id=world.stationary_with_binding(ObjectSpawn {definition,level:0,master:Some(source.master)},
                p.position.map(i32::from),source.right,now,Some((network,Some(p.identity[1]))))?;
            world.instances.iter_mut().rfind(|o|o.id==id).context("missing remote explosion")?
                .apply_creator_data(&p.data,false)?;
            let s=world.instances[i].gunner_ammo.as_mut().unwrap();
            if let Some(n)=hit {s.contacts.remove(n);}
            else {
                // 676E71 只补扣尚未在本机记录地形的次数。
                if matches!(s.terrain,Terrain::Flying) {s.remaining-=1;}
                s.terrain=Terrain::Consumed;
            }
            Ok(())
        })
    }
}
