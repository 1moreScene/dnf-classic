//! 原公共动作状态入口的无窗口探针，输出真实公共移动/物理状态与有序环境事件。
use anyhow::Result;
use dnf_game::{
    character::{
        active_status::ActiveStatus,
        action_entry::{
            ActionEntryEnvironment, ActionEntryRequest, ActionMotion, ActionSound,
            CommonActionState,
        },
        character_entry::{CharacterActionState, CharacterEntryEnvironment, MovementSurface},
        ground_motion::GroundMotionEnvironment,
        movement::MovementDirection,
        movement_control::{MovementControlState, MovementEnvironment},
    },
    jobs::JumpFrames,
    physics::control::PhysicsControlState,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{self, Read};

#[derive(Deserialize)]
struct Case {
    #[serde(default)]
    character: Option<CharacterActionState>,
    actor: CommonActionState,
    movement: MovementControlState,
    physics: PhysicsControlState,
    environment: Value,
    requests: Vec<ActionEntryRequest>,
    #[serde(default)]
    ground_operations: Vec<[MovementDirection; 2]>,
}
struct Environment {
    data: Value,
    body: Option<u32>,
    compound: Option<u32>,
    installed_attack: Option<u32>,
    attack_resets: usize,
    timer_resets: usize,
    calls: Vec<Value>,
}
impl Environment {
    /// 只读取本测试环境给出的字段。
    fn integer(&self, key: &str) -> i32 {
        self.data[key].as_i64().unwrap_or(0) as i32
    }
    /// 动作资源是探针的明确接口，不用名称猜测游戏资源。
    fn resource(&self, motion: ActionMotion, kind: &str) -> Option<u32> {
        self.data["motions"][format!("{motion:?}")][kind]
            .as_u64()
            .map(|value| value as u32)
    }
}
impl MovementEnvironment for Environment {
    /// 原速度属性 getter 边界，实际数值算法另有完整函数比较。
    fn rate_for_source(&mut self, source: i32) -> i32 {
        self.calls.push(json!(["rate", source]));
        self.data["rates"][source.to_string()]
            .as_i64()
            .unwrap_or(1000) as i32
    }
    /// 原主体、复合 ANI 各自收到同一百分比。
    fn set_animation_speed(&mut self, percent: f32) -> Result<()> {
        for present in [self.body.is_some(), self.compound.is_some()] {
            if present {
                self.calls.push(json!(["speed", percent.to_bits()]));
            }
        }
        Ok(())
    }
    /// 原公共输入方向查询。
    fn input_direction(&mut self, axis: usize) -> MovementDirection {
        self.calls.push(json!(["input", axis]));
        serde_json::from_value(self.data["input_directions"][axis].clone()).unwrap()
    }
}
impl ActionEntryEnvironment for Environment {
    /// 状态查询返回实际用例条件，方向设置门使用同一输入。
    fn has_status(&mut self, status: ActiveStatus) -> bool {
        status == ActiveStatus::Hold && self.data["status_16"].as_bool().unwrap_or(false)
    }
    /// 原声音组停止事件。
    fn stop_sound_group(&mut self, group: i32) {
        self.calls.push(json!(["stop_sound", group]));
    }
    /// 原主体资源虚接口。
    fn body_motion(&mut self, motion: ActionMotion, _: i32) -> Option<u32> {
        self.resource(motion, "body")
    }
    /// 原复合资源虚接口。
    fn compound_motion(&mut self, motion: ActionMotion, _: i32) -> Option<u32> {
        self.resource(motion, "compound")
    }
    /// 原主体资源安装边界。
    fn install_body_motion(&mut self, motion: Option<u32>) -> Result<()> {
        self.body = motion;
        self.calls.push(json!(["body", motion]));
        Ok(())
    }
    /// 原复合资源安装边界。
    fn install_compound_motion(&mut self, motion: Option<u32>) -> Result<()> {
        self.compound = motion;
        self.calls.push(json!(["compound", motion]));
        Ok(())
    }
    /// 当前主体存在条件。
    fn has_body_motion(&self) -> bool {
        self.body.is_some()
    }
    /// 当前复合存在条件。
    fn has_compound_motion(&self) -> bool {
        self.compound.is_some()
    }
    /// 原攻击信息 getter。
    fn attack_info(&mut self, motion: ActionMotion, _: i32) -> Option<u32> {
        self.resource(motion, "attack")
    }
    /// 原攻击安装每次调用均触发历史清空，不因相同资源跳过。
    fn install_attack_info(&mut self, attack: Option<u32>) -> Result<()> {
        self.installed_attack = attack;
        self.attack_resets += 1;
        self.calls.push(json!(["attack", attack]));
        Ok(())
    }
    /// 原逐轴修正的浮点返回值。
    fn axis_modifier(&mut self, axis: usize) -> f32 {
        self.data["modifiers"][axis].as_f64().unwrap() as f32
    }
    /// 原职业阶段帧是独立于动画运行时的固定职业数据。
    fn jump_frames(&mut self) -> JumpFrames {
        serde_json::from_value(self.data["jump_frames"].clone()).unwrap()
    }
    /// 原水平朝向输入。
    fn facing(&mut self) -> MovementDirection {
        serde_json::from_value(self.data["facing"].clone()).unwrap()
    }
    /// 原已求值跳跃速度。
    fn jump_speed(&mut self) -> i32 {
        self.integer("jump_speed")
    }
    /// 原已求值重量。
    fn weight(&mut self) -> i32 {
        self.integer("weight")
    }
    /// 原公共重力数值接口边界。
    fn gravity_acceleration(&mut self, fixed: bool) -> Result<i32> {
        self.calls.push(json!(["gravity", fixed]));
        Ok(self.integer(if fixed { "fixed_gravity" } else { "gravity" }))
    }
    /// 原主体时间定位。
    fn seek_body_frame(&mut self, frame: i32) -> Result<()> {
        self.calls.push(json!(["seek_body", frame]));
        Ok(())
    }
    /// 原复合时间定位。
    fn seek_compound_frame(&mut self, frame: i32) -> Result<()> {
        self.calls.push(json!(["seek_compound", frame]));
        Ok(())
    }
    /// 原主体暂停/恢复。
    fn pause_body_motion(&mut self, paused: bool) -> Result<()> {
        self.calls.push(json!(["pause_body", paused]));
        Ok(())
    }
    /// 原复合暂停/恢复。
    fn pause_compound_motion(&mut self, paused: bool) -> Result<()> {
        self.calls.push(json!(["pause_compound", paused]));
        Ok(())
    }
    /// 原重建并开始主体动画。
    fn restart_body_motion(&mut self) -> Result<()> {
        self.calls.push(json!(["restart_body"]));
        Ok(())
    }
    /// 原动作声音接口。
    fn play_action_sound(&mut self, sound: ActionSound) {
        self.calls.push(json!(["sound", sound]));
    }
    /// 原当前攻击声音。
    fn play_attack_sound(&mut self, sound: &str) {
        self.calls.push(json!(["attack_sound", sound]));
    }
    /// 原站立高度约束。
    fn standing_height_constraint(&mut self) -> i32 {
        self.integer("height_constraint")
    }
    /// 原站立高度目标。
    fn standing_height_target(&mut self) -> i32 {
        self.integer("height_target")
    }
    /// 原场景指针存在标记。
    fn has_scene(&self) -> bool {
        self.data["scene"].as_bool().unwrap_or(false)
    }
    /// 原落地对象创建边界。
    fn emit_landing_effect(&mut self) -> Result<()> {
        self.calls.push(json!(["landing_effect"]));
        Ok(())
    }
    /// 原从受击恢复的场景通知。
    fn notify_damage_recovery(&mut self) {
        self.calls.push(json!(["damage_recovery"]));
    }
    /// 原对象状态时钟重置。
    #[allow(non_snake_case)]
    fn ResetStateTimer(&mut self) {
        self.timer_resets += 1;
        self.calls.push(json!(["state_timer"]));
    }
    /// 原按槽位顺序通知，指定槽回调可修改已写入的状态以核对后续跟踪分支。
    fn state_entered(
        &mut self,
        slot: usize,
        state: dnf_game::character::state::CharacterState,
        actor: &mut CommonActionState,
    ) {
        if self.data["event_slots"]
            .as_array()
            .is_some_and(|values| values.contains(&json!(slot)))
        {
            self.calls.push(json!(["state_event", slot, state]));
            if let Some(value) = self.data["event_state"].as_u64() {
                actor.state = dnf_game::character::state::CharacterState::from_native(value as i32);
            }
            if let Some(value) = self.data["event_waiting"].as_bool() {
                actor.waiting = value;
            }
        }
    }
}
impl CharacterEntryEnvironment for Environment {
    /// 本地身份与控制权分别提供。
    fn is_local_actor(&self) -> bool {
        self.data["local"].as_bool().unwrap_or(false)
    }
    /// 原奔跑退出的公共界面反馈。
    fn notify_running_ended(&mut self) {
        self.calls.push(json!(["running_ended"]));
    }
    /// 原场景地面上下文。
    fn running_surface(&mut self) -> Result<MovementSurface> {
        Ok(serde_json::from_value(self.data["surface"].clone())?)
    }
    /// 原奔跑循环资源和声音组。
    fn play_running_loop(&mut self, resource: &str) {
        self.calls.push(json!(["run_loop", resource]));
    }
    /// 冲刺攻击只播放声明的声音，不把声音名硬编码到通用动作。
    fn play_dash_attack_sound(&mut self) {
        self.calls.push(json!(["dash_attack_sound"]));
    }
    /// 此探针提供原资源接口的时间，真实动画时间另以 AD6F00 全函数比较。
    fn dash_attack_deceleration_time(&mut self) -> Result<i32> {
        self.calls.push(json!(["dash_frame_time"]));
        Ok(self.integer("dash_deceleration_time"))
    }
    /// 原场景内 Waiting 主体是独立 getter。
    fn scene_waiting_body_motion(&mut self) -> Option<u32> {
        self.data["scene_waiting_body"]
            .as_u64()
            .map(|value| value as u32)
    }
    /// 场景类别由原对象上下文提供，不读取角色等待标记替代。
    fn scene_kind(&mut self) -> i32 {
        self.integer("scene_kind")
    }
    /// 原仅重建，不启动主体。
    fn reset_body_motion(&mut self) -> Result<()> {
        self.calls.push(json!(["reset_body"]));
        Ok(())
    }
    /// 允许刷新接口保留回调改变状态的能力，完整允许函数另有原机器码比较。
    fn refresh_skill_availability(&mut self, actor: &mut CommonActionState) -> Result<()> {
        self.calls.push(json!(["refresh_skills"]));
        if let Some(state) = self.data["refresh_state"].as_u64() {
            actor.state = dnf_game::character::state::CharacterState::from_native(state as i32);
        }
        Ok(())
    }
    /// 角色层只通知前十九槽；回调事件之后不再逐槽重检当前状态。
    fn character_state_event(&mut self, slot: usize, actor: &mut CommonActionState) {
        if self.data["event_slots"]
            .as_array()
            .is_some_and(|slots| slots.contains(&json!(slot)))
        {
            self.calls.push(json!(["character_event", slot]));
            if let Some(state) = self.data["character_event_state"].as_u64() {
                actor.state = dnf_game::character::state::CharacterState::from_native(state as i32);
            }
        }
    }
    /// 临时等级清理后的重算接口。
    fn recalculate_skill_levels(&mut self) -> Result<()> {
        self.calls.push(json!(["recalculate_skills"]));
        Ok(())
    }
}
impl GroundMotionEnvironment for Environment {
    /// 当前复合实例身份保持在同一环境对象中。
    fn current_compound_motion(&self) -> Option<u32> {
        self.compound
    }
    /// 记录原复合定位边界，时间轴本身另由原 ANI 比较验证。
    fn reset_compound_motion(&mut self) -> Result<()> {
        self.calls.push(json!(["reset_compound"]));
        Ok(())
    }
    /// 明确场景上下文，不按职业或动作名猜测地面。
    fn walking_surface(&mut self) -> Result<MovementSurface> {
        Ok(serde_json::from_value(self.data["surface"].clone())?)
    }
    /// 保留原声音组的开始输出。
    fn play_walking_loop(&mut self, resource: &str) {
        self.calls.push(json!(["walk_loop", resource]));
    }
}
/// 按序执行原入口请求，返回每一步实际公共状态和输出调用。
fn main() -> Result<()> {
    let mut raw = String::new();
    io::stdin().read_to_string(&mut raw)?;
    let cases: Vec<Case> = serde_json::from_str(&raw)?;
    let mut output = Vec::new();
    for mut case in cases {
        let body = case.environment["body"].as_u64().map(|value| value as u32);
        let compound = case.environment["compound"]
            .as_u64()
            .map(|value| value as u32);
        let mut environment = Environment {
            data: case.environment,
            body,
            compound,
            installed_attack: None,
            attack_resets: 0,
            timer_resets: 0,
            calls: Vec::new(),
        };
        let mut trace = Vec::new();
        for request in case.requests {
            environment.calls.clear();
            let accepted = if let Some(character) = &mut case.character {
                character.enter_action(
                    &mut case.actor,
                    request,
                    &mut case.movement,
                    &mut case.physics,
                    &mut environment,
                )?
            } else {
                case.actor.enter_action(
                    request,
                    &mut case.movement,
                    &mut case.physics,
                    &mut environment,
                )?
            };
            trace.push(json!({"accepted":accepted,"actor":case.actor,"movement":case.movement,"physics":{"state":case.physics,"velocity_bits":case.physics.axes.map(|axis|axis.velocity.to_bits())},"body":environment.body,"compound":environment.compound,"installed_attack":environment.installed_attack,"attack_resets":environment.attack_resets,"timer_resets":environment.timer_resets,"calls":environment.calls}));
            if let Some(character) = &case.character {
                trace.last_mut().unwrap()["character"] = json!(character);
            }
        }
        for directions in case.ground_operations {
            environment.calls.clear();
            case.movement.directions = directions;
            case.actor.update_ground_motion(
                directions,
                &mut case.movement,
                &mut case.physics,
                &mut environment,
            )?;
            trace.push(json!({"waiting":case.actor.waiting,"movement":case.movement,"physics":{"state":case.physics,"velocity_bits":case.physics.axes.map(|axis|axis.velocity.to_bits())},"body":environment.body,"compound":environment.compound,"calls":environment.calls}));
        }
        output.push(trace);
    }
    println!("{}", serde_json::to_string(&output)?);
    Ok(())
}
