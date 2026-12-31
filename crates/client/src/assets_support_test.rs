impl Assets {
    /// 离屏回放装入地图前重置本场随机流和毫秒来源，让两次进程可按相同输入比较粒子。
    pub(crate) fn reset_replay_particles(&mut self) {
        self.particle_random = dnf_game::particle_scene::ParticleRandom {
            clock: || 0,
            ..Default::default()
        };
    }
}
