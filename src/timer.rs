//! 计时状态机 (F1/F2): 就绪 → 专注中 ⇄ 休息中 → 结束, 暂停/恢复.
//!
//! 纯逻辑模块, 不依赖 GPUI —— 状态迁移、阶段切换、循环计数、进度计算全部可单测.
//! 语义逐条对齐旧实现 (main 分支 `src/stores/timerStore.ts` + `useTimerLogic.ts`):
//! - start: FINISHED 时先全量重置; READY 时置满专注时间进入 FOCUSING; PAUSED 恢复 previous_status;
//! - pause: 仅运行中生效, 快照 previous_status 后置 PAUSED (剩余时间保留);
//! - tick: 每秒一次; remaining<=0 时触发阶段切换, 否则减一 (即 00:00 会停留一秒再切换, 与旧版一致);
//! - 休息结束 current_cycle++, 达 total_cycles → FINISHED.

use std::time::Duration;

/// 运行状态枚举 (文案逐字沿用旧版 `src/types/timer.ts`, F5).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TimerStatus {
    /// 就绪 —— 尚未开始或已重置.
    Ready,
    /// 专注中.
    Focusing,
    /// 休息中.
    Breaking,
    /// 暂停 —— previous_status 记录暂停前阶段 (F1).
    Paused,
    /// 结束 —— 全部循环完成.
    Finished,
}

impl TimerStatus {
    /// 状态展示文案 (F5: 枚举值即中文文案).
    pub fn label(self) -> &'static str {
        match self {
            Self::Ready => "就绪",
            Self::Focusing => "专注中",
            Self::Breaking => "休息中",
            Self::Paused => "暂停",
            Self::Finished => "结束",
        }
    }
}

/// 阶段切换事件 —— tick 的产出, 供视图层挂接通知/提示音 (P1 任务消费; 当前仅日志).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TimerEvent {
    /// 普通倒计时减一, 无阶段变化.
    None,
    /// 专注 → 休息 (旧版: 通知「专注时间结束 / 开始休息 ~」+ focusEnd 音).
    FocusEnd,
    /// 休息 → 专注, 未达循环上限 (旧版: 「休息时间结束 / 开始专注 ~」+ breakEnd 音).
    BreakEnd,
    /// 全部循环完成 (旧版: 「所有循环完成 / 恭喜完成专注~」+ totalCyclesEnd 音).
    AllFinished,
}

/// 计时器运行时状态 + 配置快照.
///
/// 配置字段 (focus/break/cycles) 当前由 AppView 以滑块默认值初始化;
/// 「运行中改配置 clamp」属设置面板联动任务, 届时补充 apply_config.
#[derive(Clone, Copy, Debug)]
pub struct TimerState {
    status: TimerStatus,
    /// 暂停前的阶段快照 (F1); 仅 Paused 时 Some.
    previous_status: Option<TimerStatus>,
    /// 已完成循环数; 每次休息结束 +1 (F2).
    current_cycle: u32,
    remaining_seconds: u32,
    focus_minutes: u32,
    break_minutes: u32,
    total_cycles: u32,
}

impl TimerState {
    /// 以旧版默认配置构造, 初始为 Ready (F7: 25 / 5 / 4).
    pub fn new(focus_minutes: u32, break_minutes: u32, total_cycles: u32) -> Self {
        Self {
            status: TimerStatus::Ready,
            previous_status: None,
            current_cycle: 0,
            remaining_seconds: 0,
            focus_minutes,
            break_minutes,
            total_cycles,
        }
    }

    pub fn status(&self) -> TimerStatus {
        self.status
    }

    pub fn remaining_seconds(&self) -> u32 {
        self.remaining_seconds
    }

    pub fn current_cycle(&self) -> u32 {
        self.current_cycle
    }

    pub fn total_cycles(&self) -> u32 {
        self.total_cycles
    }

    /// 是否处于计时运行中 (Focusing / Breaking) —— 决定 tick 是否生效与按钮形态.
    pub fn is_running(&self) -> bool {
        matches!(self.status, TimerStatus::Focusing | TimerStatus::Breaking)
    }

    /// 开始 / 恢复 (对齐旧版 startTimer):
    /// FINISHED → 先全量重置; READY → 置满专注时间进入 FOCUSING; PAUSED → 恢复原阶段.
    pub fn start(&mut self) {
        if self.status == TimerStatus::Finished {
            self.reset_runtime();
        }
        if self.is_running() {
            return;
        }
        match self.status {
            TimerStatus::Ready => {
                self.remaining_seconds = self.focus_minutes * 60;
                self.status = TimerStatus::Focusing;
            }
            TimerStatus::Paused => {
                if let Some(prev) = self.previous_status.take() {
                    self.status = prev;
                }
            }
            _ => {}
        }
    }

    /// 暂停 (对齐旧版 pauseTimer): 仅运行中生效, 快照当前阶段.
    pub fn pause(&mut self) {
        if self.is_running() {
            self.previous_status = Some(self.status);
            self.status = TimerStatus::Paused;
        }
    }

    /// 重置按钮 (对齐旧版 resetRuntime): 回到就绪, 清空循环与剩余时间.
    pub fn reset(&mut self) {
        self.reset_runtime();
    }

    /// 每秒 tick (对齐旧版 countdownHandler + switchStatus). 返回阶段切换事件.
    pub fn tick(&mut self) -> TimerEvent {
        if !self.is_running() {
            return TimerEvent::None;
        }
        if self.remaining_seconds == 0 {
            return self.switch_status();
        }
        self.remaining_seconds -= 1;
        TimerEvent::None
    }

    /// 阶段切换 (对齐旧版 switchStatus).
    fn switch_status(&mut self) -> TimerEvent {
        match self.status {
            TimerStatus::Focusing => {
                self.status = TimerStatus::Breaking;
                self.remaining_seconds = self.break_minutes * 60;
                TimerEvent::FocusEnd
            }
            TimerStatus::Breaking => {
                self.current_cycle += 1;
                if self.is_all_cycles_finished() {
                    self.status = TimerStatus::Finished;
                    self.remaining_seconds = 0;
                    TimerEvent::AllFinished
                } else {
                    self.status = TimerStatus::Focusing;
                    self.remaining_seconds = self.focus_minutes * 60;
                    TimerEvent::BreakEnd
                }
            }
            _ => TimerEvent::None,
        }
    }

    fn is_all_cycles_finished(&self) -> bool {
        self.current_cycle >= self.total_cycles
    }

    /// 全量重置运行时状态 (保留配置).
    fn reset_runtime(&mut self) {
        self.pause();
        self.status = TimerStatus::Ready;
        self.previous_status = None;
        self.current_cycle = 0;
        self.remaining_seconds = 0;
    }

    /// 运行中改配置 (§5, 对齐旧版 updateConfig):
    /// - 调小专注/休息时间 → 剩余时间 clamp 到新上限 (不延长);
    /// - 循环次数调到小于已完成数 → 立即 FINISHED 并停止 tick.
    ///
    /// 返回是否应停止 tick (即已进入 FINISHED).
    pub fn apply_config(
        &mut self,
        focus_minutes: u32,
        break_minutes: u32,
        total_cycles: u32,
    ) -> bool {
        self.focus_minutes = focus_minutes;
        self.break_minutes = break_minutes;
        self.total_cycles = total_cycles;

        if self.status == TimerStatus::Focusing && self.remaining_seconds > focus_minutes * 60 {
            self.remaining_seconds = focus_minutes * 60;
        }
        if self.status == TimerStatus::Breaking && self.remaining_seconds > break_minutes * 60 {
            self.remaining_seconds = break_minutes * 60;
        }

        // 旧版: currentCycle >= totalCycles 时先 clamp 再置 FINISHED (等价于直接置).
        if self.current_cycle >= total_cycles {
            self.current_cycle = total_cycles;
            self.status = TimerStatus::Finished;
            self.remaining_seconds = 0;
            return true;
        }
        false
    }

    /// 快进 (F18): 仅运行中生效, 剩余时间置为 1s 以便快速测试阶段切换
    /// (对齐旧版 fastForward).
    pub fn fast_forward(&mut self) {
        if self.is_running() {
            self.remaining_seconds = 1;
        }
    }

    /// MM:SS 展示文本 (对齐旧版 formattedTime). Ready/Finished 时为 00:00.
    pub fn formatted_time(&self) -> String {
        let minutes = self.remaining_seconds / 60;
        let seconds = self.remaining_seconds % 60;
        format!("{minutes:02}:{seconds:02}")
    }

    /// x/y 循环计数展示文本 (§5: min(current, total)/total).
    pub fn cycle_text(&self) -> String {
        format!(
            "{}/{}",
            self.current_cycle.min(self.total_cycles),
            self.total_cycles
        )
    }

    /// 动态窗口标题规则 (§5/F12, 逐字对齐旧版 windowTitle computed):
    /// PAUSED→「暂停」; FOCUSING→「专注中 MM:SS」; BREAKING→「休息中 MM:SS」;
    /// 其他 (Ready/Finished)→「lof-timer」.
    pub fn window_title(&self) -> String {
        match self.status {
            TimerStatus::Paused => "暂停".to_string(),
            TimerStatus::Focusing => format!("专注中 {}", self.formatted_time()),
            TimerStatus::Breaking => format!("休息中 {}", self.formatted_time()),
            _ => "lof-timer".to_string(),
        }
    }

    /// 当前阶段进度百分比 0–100 (内圈粗环, F4).
    /// 暂停时按 previous_status 取分母 (§5); remaining<=0 时为 0 (对齐旧版 progress computed).
    pub fn phase_progress(&self) -> f32 {
        if self.remaining_seconds == 0 {
            return 0.;
        }
        let current = match self.status {
            TimerStatus::Paused => self.previous_status.unwrap_or(TimerStatus::Focusing),
            other => other,
        };
        let total_seconds = match current {
            TimerStatus::Breaking => self.break_minutes * 60,
            _ => self.focus_minutes * 60,
        };
        if total_seconds == 0 {
            return 0.;
        }
        let elapsed = total_seconds - self.remaining_seconds;
        (elapsed as f32 / total_seconds as f32) * 100.
    }

    /// 循环总进度百分比 0–100 (外圈细环, F4).
    pub fn cycle_progress(&self) -> f32 {
        if self.total_cycles == 0 {
            return 0.;
        }
        let current = self.current_cycle.min(self.total_cycles);
        (current as f32 / self.total_cycles as f32) * 100.
    }

    /// tick 周期常量 —— 视图层 spawn 定时任务时使用, 保证单一来源.
    pub const TICK_INTERVAL: Duration = Duration::from_secs(1);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 快进 n 秒 (连续 tick).
    fn advance(t: &mut TimerState, n: u32) -> Vec<TimerEvent> {
        (0..n).map(|_| t.tick()).collect()
    }

    #[test]
    fn new_is_ready_with_zero_remaining() {
        let t = TimerState::new(25, 5, 4);
        assert_eq!(t.status(), TimerStatus::Ready);
        assert_eq!(t.remaining_seconds(), 0);
        assert_eq!(t.formatted_time(), "00:00");
        assert_eq!(t.cycle_text(), "0/4");
        assert!(!t.is_running());
    }

    #[test]
    fn start_from_ready_enters_focusing_with_full_focus_time() {
        let mut t = TimerState::new(25, 5, 4);
        t.start();
        assert_eq!(t.status(), TimerStatus::Focusing);
        assert_eq!(t.remaining_seconds(), 25 * 60);
        assert!(t.is_running());
    }

    #[test]
    fn tick_decrements_and_holds_zero_before_switch() {
        // 旧版语义: remaining 减到 0 后停留一秒 (显示 00:00), 下一次 tick 才切换阶段.
        let mut t = TimerState::new(1, 1, 2); // 专注 60s
        t.start();
        let events = advance(&mut t, 60);
        assert!(events.iter().all(|e| *e == TimerEvent::None));
        assert_eq!(t.remaining_seconds(), 0);
        assert_eq!(t.formatted_time(), "00:00");

        // 第 61 次 tick 触发专注 → 休息.
        assert_eq!(t.tick(), TimerEvent::FocusEnd);
        assert_eq!(t.status(), TimerStatus::Breaking);
        assert_eq!(t.remaining_seconds(), 60);
    }

    #[test]
    fn pause_keeps_remaining_and_resumes_previous_phase() {
        let mut t = TimerState::new(25, 5, 4);
        t.start();
        advance(&mut t, 10); // 专注中剩 1500-10s
        t.pause();
        assert_eq!(t.status(), TimerStatus::Paused);
        let remaining = t.remaining_seconds();

        // tick 在暂停时不生效.
        assert_eq!(t.tick(), TimerEvent::None);
        assert_eq!(t.remaining_seconds(), remaining);

        t.start(); // 恢复回专注, 继续倒计时
        assert_eq!(t.status(), TimerStatus::Focusing);
        advance(&mut t, 1);
        assert_eq!(t.remaining_seconds(), remaining - 1);
    }

    #[test]
    fn pause_during_break_resumes_breaking() {
        let mut t = TimerState::new(1, 1, 2);
        t.start();
        advance(&mut t, 61); // 进入休息
        assert_eq!(t.status(), TimerStatus::Breaking);
        t.pause();
        t.start();
        assert_eq!(t.status(), TimerStatus::Breaking);
    }

    #[test]
    fn full_cycle_flow_finishes_after_total_cycles() {
        let mut t = TimerState::new(1, 1, 2); // 专注 60s + 休息 60s × 2 轮
        t.start();
        advance(&mut t, 60); // 专注倒计时到 0
        assert_eq!(t.tick(), TimerEvent::FocusEnd); // → 休息, remaining=60
        advance(&mut t, 60); // 休息倒计时到 0
        assert_eq!(t.tick(), TimerEvent::BreakEnd); // 第 1 轮结束 → 专注
        assert_eq!(t.current_cycle(), 1);
        assert_eq!(t.status(), TimerStatus::Focusing);

        advance(&mut t, 60); // 第 2 轮专注倒计时到 0
        assert_eq!(t.tick(), TimerEvent::FocusEnd); // → 休息
        advance(&mut t, 60);
        // 第 2 轮休息结束: cycle 达到上限 → FINISHED.
        assert_eq!(t.tick(), TimerEvent::AllFinished);
        assert_eq!(t.status(), TimerStatus::Finished);
        assert_eq!(t.remaining_seconds(), 0);
        assert_eq!(t.cycle_text(), "2/2");

        // FINISHED 后 tick 不生效.
        assert_eq!(t.tick(), TimerEvent::None);
    }

    #[test]
    fn start_from_finished_is_full_reset() {
        let mut t = TimerState::new(1, 1, 1);
        t.start();
        advance(&mut t, 122); // 跑完一整轮 → FINISHED
        assert_eq!(t.status(), TimerStatus::Finished);

        t.start(); // §5: 从结束再开始 = 全量重置后进入专注
        assert_eq!(t.status(), TimerStatus::Focusing);
        assert_eq!(t.current_cycle(), 0);
        assert_eq!(t.remaining_seconds(), 60);
    }

    #[test]
    fn reset_returns_to_ready() {
        let mut t = TimerState::new(25, 5, 4);
        t.start();
        advance(&mut t, 10);
        t.reset();
        assert_eq!(t.status(), TimerStatus::Ready);
        assert_eq!(t.remaining_seconds(), 0);
        assert_eq!(t.current_cycle(), 0);
        assert!(!t.is_running());
    }

    #[test]
    fn phase_progress_uses_previous_status_when_paused() {
        // §5: 暂停时进度环按 previousStatus (而非 PAUSED) 计算分母.
        let mut t = TimerState::new(2, 1, 4); // 专注 120s
        t.start();
        advance(&mut t, 30); // 已用 30/120 = 25%
        t.pause();
        assert!((t.phase_progress() - 25.).abs() < f32::EPSILON);

        // 休息阶段暂停: 分母应为休息时间.
        let mut b = TimerState::new(1, 1, 4);
        b.start();
        advance(&mut b, 62); // 第 61 次 tick 切入休息 (剩 60s), 第 62 次减到 59s
        assert_eq!(b.status(), TimerStatus::Breaking);
        b.pause();
        // 休息 60s, 剩 59s → 进度 ≈ 1.67%
        assert!((b.phase_progress() - (1. / 60. * 100.)).abs() < 0.01);
    }

    #[test]
    fn cycle_progress_counts_completed_cycles() {
        let mut t = TimerState::new(1, 1, 4);
        assert_eq!(t.cycle_progress(), 0.);
        t.start();
        advance(&mut t, 122); // 完成第 1 轮 (专注+休息)
        assert!((t.cycle_progress() - 25.).abs() < f32::EPSILON);
    }

    #[test]
    fn fast_forward_only_while_running() {
        // F18: 仅运行中生效, 置剩余 1s.
        let mut t = TimerState::new(25, 5, 4);
        t.fast_forward(); // Ready → 无效果
        assert_eq!(t.remaining_seconds(), 0);

        t.start();
        advance(&mut t, 10);
        t.fast_forward();
        assert_eq!(t.remaining_seconds(), 1);
        advance(&mut t, 2); // 1s 后归零展示, 再下一 tick 切阶段
        assert_eq!(t.status(), TimerStatus::Breaking);
    }

    #[test]
    fn apply_config_clamps_remaining_when_shrunk() {
        // §5: 运行中调小专注时间 → 剩余 clamp 到新上限 (不延长).
        let mut t = TimerState::new(2, 1, 4); // 专注 120s
        t.start();
        advance(&mut t, 30); // 剩 90s
        assert!(!t.apply_config(1, 1, 4)); // 新上限 60s → clamp
        assert_eq!(t.remaining_seconds(), 60);

        // 调大不延长.
        t.apply_config(5, 1, 4);
        assert_eq!(t.remaining_seconds(), 60);
    }

    #[test]
    fn apply_config_clamps_breaking_remaining() {
        let mut t = TimerState::new(1, 1, 4);
        t.start();
        advance(&mut t, 62); // 切入休息后再走 1s → 剩 59s
        assert_eq!(t.status(), TimerStatus::Breaking);
        t.apply_config(1, 1, 4); // 休息上限仍 60s → 不变
        assert_eq!(t.remaining_seconds(), 59);
    }

    #[test]
    fn apply_config_cycles_below_completed_finishes() {
        // §5: 循环次数调到小于已完成数 → 立即 FINISHED 并停止 tick.
        let mut t = TimerState::new(1, 1, 4);
        t.start();
        advance(&mut t, 122); // 完成第 1 轮
        assert_eq!(t.current_cycle(), 1);
        assert!(!t.apply_config(1, 1, 2)); // total=2 > cycle=1 → 继续
        assert_eq!(t.status(), TimerStatus::Focusing);

        assert!(t.apply_config(1, 1, 1)); // total=1 <= cycle=1 → FINISHED
        assert_eq!(t.status(), TimerStatus::Finished);
        assert_eq!(t.remaining_seconds(), 0);
        assert_eq!(t.cycle_text(), "1/1");
    }

    #[test]
    fn apply_config_ready_state_unaffected() {
        // Ready (cycle=0) 下调配置不触发 FINISHED (total >= 1).
        let mut t = TimerState::new(25, 5, 4);
        assert!(!t.apply_config(30, 10, 2));
        assert_eq!(t.status(), TimerStatus::Ready);
    }

    #[test]
    fn window_title_follows_status_rules() {
        // §5/F12: 标题规则逐字对齐旧版.
        let mut t = TimerState::new(25, 5, 4);
        assert_eq!(t.window_title(), "lof-timer"); // Ready

        t.start();
        advance(&mut t, 10);
        assert_eq!(t.window_title(), "专注中 24:50");

        t.pause();
        assert_eq!(t.window_title(), "暂停");
        t.start(); // PAUSED 时 start = 恢复 previous_status (F1)
        assert_eq!(t.window_title(), "专注中 24:50");

        t.fast_forward(); // 剩余置 1s, 快速切入休息阶段
        advance(&mut t, 2);
        assert_eq!(t.status(), TimerStatus::Breaking);
        assert_eq!(t.window_title(), "休息中 05:00");

        // Finished → 默认标题.
        let mut t2 = TimerState::new(1, 1, 1);
        t2.start();
        advance(&mut t2, 122);
        assert_eq!(t2.status(), TimerStatus::Finished);
        assert_eq!(t2.window_title(), "lof-timer");
    }

    #[test]
    fn formatted_time_pads_minutes_and_seconds() {
        let mut t = TimerState::new(25, 5, 4);
        t.start();
        advance(&mut t, 59); // 剩 1500-59 = 1441s = 24:01
        assert_eq!(t.formatted_time(), "24:01");
    }
}
