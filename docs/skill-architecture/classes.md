# 0627 类与角色分派索引

[对照说明](README.md) · [检索全部记录](index.html) · [逐项数据](0627-rust.tsv)

## 58 个登记类

类名链接到当前补全声明，编号链接到该条登记。父类仅指脚本侧传入的父类。方法栏依次为直接登记的不同名称数和调用点数，不展开继承或另计脚本构造分派。类的 Rust 入口只展示一个复查起点，具体方法逐项看主表。

| 登记 | 类 | 脚本父类 | 方法名 / 登记 | 字段 | Rust 对照 | 入口 |
|---|---|---|---:|---:|---|---|
| [A1](index.html#A1) | [`CNSkillLoad`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.CNRDSkill.nut#L11) | — | 9 / 9 | 0 | 局部参照 | [`CNSkillLoad`](../../crates/game/src/skill/load.rs#L6) |
| [A11](index.html#A11) | [`CNSkillLoadManager`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.CNRDSkill.nut#L75) | — | 3 / 3 | 0 | 局部参照 | [`SkillEffects`](../../crates/game/src/character/runtime/skill_on.rs#L43) |
| [A15](index.html#A15) | [`AppendageInfo`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.IRDAppendage.nut#L11) | — | 2 / 2 | 5 | 局部参照 | [`AppendageInfo`](../../crates/game/src/action/appendage.rs#L145) |
| [A23](index.html#A23) | [`KeyFrame`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.animation.nut#L11) | — | 1 / 1 | 0 | 局部参照 | [`AnimationFrame`](../../crates/game/src/animation.rs#L25) |
| [A25](index.html#A25) | [`CNTimer`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.CNTimer.nut#L11) | — | 9 / 9 | 0 | 局部参照 | [`CNTimer`](../../crates/game/src/timer.rs#L4) |
| [A35](index.html#A35) | [`EventTimer`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.EventTimer.nut#L11) | — | 15 / 15 | 0 | 局部参照 | [`IntervalTimer`](../../crates/game/src/interval_timer.rs#L4) |
| [A51](index.html#A51) | [`CNRDObject`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.CNRDObject.nut#L11) | — | 42 / 46 | 0 | 分散实现 | [`CharacterRuntime`](../../crates/game/src/character/runtime.rs#L125) |
| [A98](index.html#A98) | [`CNRDItemObject`](../../references/DNF70version-squirrel-api-docs/completions/dnf.class.nut#L11) | CNRDObject | 0 / 0 | 0 | 分散实现 | [`Loot`](../../crates/client/src/dungeon/combat/loot.rs#L12) |
| [A99](index.html#A99) | [`CNRDVirtualCharacter`](../../references/DNF70version-squirrel-api-docs/completions/dnf.class.nut#L16) | CNRDObject | 0 / 0 | 0 | 公共入口 | [`CNRDVirtualCharacter`](../../crates/game/src/virtual_character.rs#L90) |
| [A100](index.html#A100) | [`CNRDObjectManager`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.CNRDObjectManager.nut#L14) | — | 7 / 7 | 0 | 分散实现 | [`ObjectWorld`](../../crates/game/src/passive_object.rs#L3404) |
| [A108](index.html#A108) | [`IRDCollisionObject`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.IRDCollisionObject.nut#L11) | CNRDObject | 28 / 29 | 0 | 分散实现 | [`CollisionBox`](../../crates/game/src/collision.rs#L5) |
| [A138](index.html#A138) | [`IRDActiveObject`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.IRDActiveObject.nut#L11) | IRDCollisionObject | 33 / 35 | 0 | 分散实现 | [`CharacterRuntime`](../../crates/game/src/character/runtime.rs#L125) |
| [A174](index.html#A174) | [`IRDMonster`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.IRDMonster.nut#L11) | IRDActiveObject | 2 / 2 | 0 | 公共入口 | [`Monster`](../../crates/game/src/dungeon/battle.rs#L588) |
| [A177](index.html#A177) | [`CNRDSkillManager`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.CNRDSkillManager.nut#L11) | — | 10 / 10 | 0 | 分散实现 | [`CNRDSkillManager`](../../crates/game/src/skill/input.rs#L10) |
| [A188](index.html#A188) | [`IRDCharacter`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.IRDCharacter.nut#L11) | IRDActiveObject | 50 / 50 | 0 | 分散实现 | [`PlayerCharacter`](../../crates/game/src/jobs/player.rs#L411) |
| [A239](index.html#A239) | [`CNRDSkill`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.CNRDSkill.nut#L103) | — | 12 / 12 | 0 | 公共入口 | [`CNRDSkill`](../../crates/game/src/skill.rs#L522) |
| [A252](index.html#A252) | [`CNLuaAppendage`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.IRDAppendage.nut#L59) | — | 0 / 0 | 0 | 脚本适配 | [`Appendage`](../../crates/game/src/action/appendage.rs#L13) |
| [A253](index.html#A253) | [`CNRDAnimation`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.animation.nut#L22) | — | 44 / 46 | 0 | 公共入口 | [`CNRDAnimation`](../../crates/game/src/animation.rs#L171) |
| [A300](index.html#A300) | [`ParticleInfo`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.CNRDObjectParticleCreater.nut#L11) | — | 0 / 0 | 5 | 局部参照 | [`Generator`](../../crates/game/src/particle_scene.rs#L205) |
| [A306](index.html#A306) | [`CNRDParticleCreater`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.CNRDObjectParticleCreater.nut#L46) | — | 2 / 2 | 0 | 局部参照 | [`MotionEmitter`](../../crates/game/src/particle_scene.rs#L496) |
| [A309](index.html#A309) | [`CNRDObjectParticleCreater`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.CNRDObjectParticleCreater.nut#L66) | CNRDParticleCreater | 1 / 1 | 0 | 局部参照 | [`MotionEmitter`](../../crates/game/src/particle_scene.rs#L496) |
| [A311](index.html#A311) | [`CNRDPassiveObject`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.CNRDPassiveObject.nut#L11) | IRDCollisionObject | 7 / 7 | 0 | 公共入口 | [`PassiveObject`](../../crates/game/src/passive_object.rs#L1305) |
| [A319](index.html#A319) | [`CNRDLuaPassiveObject`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.CNRDPassiveObject.nut#L62) | — | 0 / 0 | 0 | 脚本适配 | [`PassiveObject`](../../crates/game/src/passive_object.rs#L1305) |
| [A320](index.html#A320) | [`CNRDPooledObject`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.CNRDPooledObject.nut#L14) | CNRDObject | 0 / 0 | 0 | 局部参照 | [`WorldAnimation`](../../crates/game/src/passive_object.rs#L896) |
| [A321](index.html#A321) | [`BoundingBox`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.BoundingBox.nut#L14) | — | 4 / 4 | 0 | 局部参照 | [`CollisionBox`](../../crates/game/src/collision.rs#L5) |
| [A330](index.html#A330) | [`AttackInfo`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.AttackInfo.nut#L11) | — | 3 / 3 | 1 | 公共入口 | [`AttackInfo`](../../crates/game/src/attack.rs#L33) |
| [A345](index.html#A345) | [`ObjectAniLayer`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.animation.nut#L371) | — | 0 / 0 | 0 | 分散实现 | [`EffectAnimation`](../../crates/game/src/jobs/player.rs#L74) |
| [A346](index.html#A346) | [`IRDAppendage`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.IRDAppendage.nut#L64) | — | 9 / 9 | 0 | 局部参照 | [`Appendage`](../../crates/game/src/action/appendage.rs#L13) |
| [A356](index.html#A356) | [`CNChangeStatus`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.IRDAppendage.nut#L129) | IRDAppendage | 2 / 2 | 0 | 分散实现 | [`ChangeStatus`](../../crates/pvf/src/equipment/effects.rs#L17) |
| [A359](index.html#A359) | [`CNHpMaxUp`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.IRDAppendage.nut#L149) | IRDAppendage | 0 / 0 | 0 | 局部参照 | [`CharacterAttributes`](../../crates/game/src/character/attributes.rs#L63) |
| [A360](index.html#A360) | [`CNSimpleChangeStatus`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.IRDAppendage.nut#L154) | CNChangeStatus | 2 / 4 | 0 | 分散实现 | [`ChangeStatus`](../../crates/pvf/src/equipment/effects.rs#L17) |
| [A365](index.html#A365) | [`CNAttractionForceAura`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.IRDAppendage.nut#L194) | IRDAppendage | 0 / 0 | 0 | 分散实现 | [`ContactPulls`](../../crates/game/src/character/pull.rs#L22) |
| [A366](index.html#A366) | [`CNRDAuraMaster`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.IRDAppendage.nut#L199) | IRDAppendage | 0 / 0 | 0 | 公共入口 | [`CNAuraChangeStatusMaster`](../../crates/game/src/character/native_aura.rs#L6) |
| [A367](index.html#A367) | [`CNChangeHp`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.IRDAppendage.nut#L204) | IRDAppendage | 0 / 0 | 0 | 局部参照 | [`ChangeHpEffect`](../../crates/game/src/character/equipment_effects.rs#L610) |
| [A368](index.html#A368) | [`CNAuraMasterAttract`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.IRDAppendage.nut#L209) | CNRDAuraMaster | 1 / 1 | 0 | 分散实现 | [`ContactPulls`](../../crates/game/src/character/pull.rs#L22) |
| [A370](index.html#A370) | [`CNSquirrelAuraMaster`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.IRDAppendage.nut#L224) | CNRDAuraMaster | 0 / 0 | 0 | 脚本适配 | [`CNAuraChangeStatusMaster`](../../crates/game/src/character/native_aura.rs#L6) |
| [A371](index.html#A371) | [`CNFlashScreen`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.CNFlashScreen.nut#L11) | CNRDObject | 1 / 1 | 0 | 公共入口 | [`FlashScreen`](../../crates/game/src/character/action_effects.rs#L39) |
| [A373](index.html#A373) | [`CNATSpiralNen`](../../references/DNF70version-squirrel-api-docs/completions/dnf.class.nut#L21) | — | 0 / 0 | 0 | 待核实 | — |
| [A374](index.html#A374) | [`IntVector`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.CSQCommonVarlist.nut#L11) | — | 0 / 0 | 0 | 脚本适配 | [`StateRequest`](../../crates/game/src/character/state_requests.rs#L10) |
| [A375](index.html#A375) | [`CNAimPointMark`](../../references/DNF70version-squirrel-api-docs/completions/dnf.class.nut#L26) | CNRDObject | 0 / 0 | 0 | 局部参照 | [`Sniping`](../../crates/game/src/jobs/gunner/spitfire/niel/mod.rs#L16) |
| [A376](index.html#A376) | [`IRDItem`](../../references/DNF70version-squirrel-api-docs/completions/dnf.class.nut#L31) | — | 0 / 0 | 0 | 局部参照 | [`SkillItemStack`](../../crates/game/src/character/skill_use.rs#L49) |
| [A377](index.html#A377) | [`CNRDDungeon`](../../references/DNF70version-squirrel-api-docs/completions/dnf.class.nut#L36) | — | 0 / 0 | 0 | 分散实现 | [`Room`](../../crates/game/src/dungeon.rs#L243) |
| [A378](index.html#A378) | [`IImage`](../../references/DNF70version-squirrel-api-docs/completions/dnf.class.nut#L41) | — | 0 / 0 | 0 | 公共入口 | [`Sprite`](../../crates/client/src/assets.rs#L31) |
| [A379](index.html#A379) | [`CNImagePackEx`](../../references/DNF70version-squirrel-api-docs/completions/dnf.class.nut#L46) | — | 1 / 1 | 0 | 公共入口 | [`Sprite`](../../crates/client/src/assets.rs#L31) |
| [A381](index.html#A381) | [`CNRDMap`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.CNRDMap.nut#L14) | — | 1 / 1 | 0 | 公共入口 | [`CNRDMap`](../../crates/game/src/world.rs#L50) |
| [A383](index.html#A383) | [`CNRDStage`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.Stage.nut#L13) | — | 3 / 3 | 0 | 分散实现 | [`Room`](../../crates/game/src/dungeon.rs#L243) |
| [A387](index.html#A387) | [`IRDAICharacter`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.IRDAICharacter.nut#L11) | IRDCharacter | 6 / 7 | 0 | 分散实现 | [`Apc`](../../crates/game/src/dungeon/battle/apc.rs#L157) |
| [A395](index.html#A395) | [`AttackInfoPacket`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.AttackInfoPacket.nut#L14) | — | 0 / 0 | 16 | 局部参照 | [`AttackInfo`](../../crates/game/src/attack.rs#L33) |
| [A412](index.html#A412) | [`stBinaryData`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.stBinaryData.nut#L9) | — | 11 / 11 | 0 | 脚本适配 | [`Reader`](../../crates/protocol/src/lib.rs#L133) |
| [A424](index.html#A424) | [`CSQCommonVarlist`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.CSQCommonVarlist.nut#L16) | — | 42 / 42 | 0 | 脚本适配 | — |
| [A467](index.html#A467) | [`CNSquirrelPassiveObject`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.CNRDPassiveObject.nut#L67) | CNRDPassiveObject | 15 / 15 | 2 | 脚本适配 | [`PassiveObject`](../../crates/game/src/passive_object.rs#L1305) |
| [A485](index.html#A485) | [`CNSquirrelAppendage`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.IRDAppendage.nut#L231) | IRDAppendage | 36 / 38 | 1 | 脚本适配 | [`Appendage`](../../crates/game/src/action/appendage.rs#L13) |
| [A525](index.html#A525) | [`CNOcularSpectrum`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.IRDAppendage.nut#L562) | IRDAppendage | 1 / 1 | 0 | 局部参照 | [`Afterimage`](../../crates/game/src/character/action_effects.rs#L82) |
| [A527](index.html#A527) | [`IMouse`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.mouse.nut#L11) | — | 31 / 31 | 0 | 分散实现 | [`mouse`](../../crates/client/src/input.rs#L352) |
| [A559](index.html#A559) | [`IControl`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.IControl.nut#L11) | — | 26 / 26 | 0 | 分散实现 | [`Scene`](../../crates/client/src/scene.rs#L271) |
| [A586](index.html#A586) | [`IRDSQRCharacter`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.IRDSQRCharacter.nut#L11) | IRDCharacter | 206 / 214 | 1 | 分散实现 | [`PlayerCharacter`](../../crates/game/src/jobs/player.rs#L411) |
| [A802](index.html#A802) | [`CNPriest`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.CNPriest.nut#L11) | IRDCharacter | 6 / 6 | 0 | 公共入口 | [`PriestState`](../../crates/game/src/jobs/priest/mod.rs#L14) |
| [A809](index.html#A809) | [`CNAvenger`](../../references/DNF70version-squirrel-api-docs/completions/language.dof.CNPriest.nut#L53) | CNPriest | 170 / 177 | 1 | 待核实 | — |

## 仍由角色层协调的职责

同一职责可能涉及多个受体、不同参数或返回值。这里只合并审阅顺序，逐次调用仍可单独打开。

| 职责 | 调用点 | 入口 | 复用边界 |
|---|---|---|---|
| 房间与重置 | [B51](index.html#B51) [B62](index.html#B62) [B63](index.html#B63) [B72](index.html#B72) [B73](index.html#B73) [B140](index.html#B140) [B141](index.html#B141) [B180](index.html#B180) [B227](index.html#B227) | [`leave_room_objects`](../../crates/game/src/jobs/player/room.rs#L59) | C4 离开房间时撤掉旧受体和待发通知，有库存则保留期限。独立物件由房间负责退出。其他重置与入场职责分开。 |
| 当前技能与子状态 | [A163](index.html#A163) [A189](index.html#A189) [A231](index.html#A231) [A700](index.html#A700) [A701](index.html#A701) [A910](index.html#A910) [A911](index.html#A911) [A1042](index.html#A1042) | [`getCurrentSkillIndex`](../../crates/game/src/character/action_entry.rs#L184) | 攻击子状态和施法技能由入口分别解释，原请求号与动作号不能混用。 |
| 角色装载 | [B4](index.html#B4) [B61](index.html#B61) [B80](index.html#B80) [B81](index.html#B81) | [`load_job_in_mode`](../../crates/game/src/jobs/player/load.rs#L105) | 枪手动作由职业 Actions::load 装载并保留战术实例原归属。角色仍协调共同资源及其他职业的装载，未复刻脚本构造。 |
| 状态进入与解码 | [B79](index.html#B79) [B133](index.html#B133) [B134](index.html#B134) [B231](index.html#B231) | [`receive_state`](../../crates/game/src/jobs/player/state.rs#L51) | 先由所属职业验证再撤旧动作。枪手 28 在此核对参数、技能等级，实际进入普通攻击时仍确认原号。上挑保留普通攻击子状态。未借用 0627 整数返回。 |
| 逐帧与控制端处理 | [B129](index.html#B129) [B130](index.html#B130) [B131](index.html#B131) [B132](index.html#B132) | [`update`](../../crates/game/src/jobs/player/update.rs#L78) | 角色保留时钟和分派顺序。上挑读主体帧，盖波加越过第四帧只按一次开关，C4 分开推进库存期限和独立炸弹。单段近战由职业判定结束方式，公共角色按实际主体结束位请求回站立。 |
| 技能及被动推进 | [B70](index.html#B70) [B71](index.html#B71) [B226](index.html#B226) | [`update`](../../crates/game/src/jobs/player/update.rs#L78) | 斗志之歌独立计时并返回本轮是否成功触发。19h 在观察席登记召唤资格，16h 成功安装后才消费。角色循环仍协调被动检查顺序。 |
| 发动键保持 | [A200](index.html#A200) [A654](index.html#A654) | [`isDownSkillLastKey`](../../crates/game/src/character/charge.rs#L78) | C4 在职业输入处保存实际发动键组，控制席复查整组按键。长按提示复用同一角色时钟。其他技能仍有角色层分派。 |
| 职业特效装载 | [A790](index.html#A790) [A791](index.html#A791) | [`load_skill_instances`](../../crates/game/src/jobs/player/skill_install.rs#L132) | 角色总入口仍持有专属资源分派，按职业收回。 |
| 攻击触发被动 | [B46](index.html#B46) [B221](index.html#B221) | [`body_attack_appendages`](../../crates/game/src/jobs/player.rs#L474) | 被动修正与攻击附加分开检查来源、次数及控制端。 |
| 技能效果通知 | [B48](index.html#B48) [B110](index.html#B110) | [`SkillEffectPacket`](../../crates/protocol/src/peer/combat.rs#L81) | 固定 0、1、2 字节和七种 4 字节通知共用一次角色或在场 APC 查找。按原职业和技能接受条件消费，已拒绝不再换包型。物件、目标表和其他长度独立。职业专用通知先确认发送者，再按本体或 APC 的职业和载荷选择消费者。 |
| 状态进入后 | [B96](index.html#B96) [B97](index.html#B97) | [`finish_state`](../../crates/game/src/jobs/player/state.rs#L390) | 入口后处理与原请求确认有先后，不重复确认。 |
| 退出状态 | [B121](index.html#B121) [B122](index.html#B122) | [`receive_state_entry`](../../crates/game/src/jobs/player/state.rs#L186) | 上挑解除霸体、卸下附层，离开普通攻击时清除实例。缺参重入保留原子状态。盖波加撤开关并保留独立拳，C4 按库存和已附着物决定冷却。 |
| 受体附加命中 | [B171](index.html#B171) [B173](index.html#B173) | [`body_attack_appendages`](../../crates/game/src/jobs/player.rs#L474) | 核实攻击方与受击方的触发顺序及STUCK条件，职业操作从总入口移出。 |
| 预警后生成 | [A1281](index.html#A1281) | [`CreatePassiveObjectAfterWarning`](../../crates/game/src/global/projectile.rs#L64) | 预警和子物件生成须核对来源及次序，不能绕过身份校验。 |
| 技能效果收发 | [B154](index.html#B154) | [`SkillEffectPacket`](../../crates/protocol/src/peer/combat.rs#L81) | 类型化包已存在，按技能号、负载长度、来源与技能阶段的判定仍分布在多处。 |
