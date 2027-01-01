use crate::shell_scripts::CloseBehavior;

#[derive(Debug, Clone, Default)]
pub struct CloseState {
    pub close_confirmed: bool,
    pub exit_in_progress: bool,
    pub exit_dialog_open: bool,
    pub page_loaded: bool,
    pub exit_request_seq: u64,
    pub page_exit_acked: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct CloseInput {
    pub tray_available: bool,
    pub close_behavior: CloseBehavior,
    pub active_session_count: Option<u64>,
    pub from_tray_quit: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseDecision {
    AllowClose,
    IgnoreAndShow,
    HideToTray,
    DirectExit,
    AskPage { active_session_count: u64 },
    AskNative,
}

/// Decide whether a `RunEvent::ExitRequested` event (such as macOS `Cmd+Q`,
/// application menu Quit, or Dock Quit) should be intercepted and routed through
/// `handle_close_request(..., true)` instead of terminating immediately.
///
/// Explicit programmatic exits (`code.is_some()`, e.g. `app.exit(0)` from
/// `perform_exit`), already-confirmed exits, or in-flight update shutdowns are
/// allowed through untouched.
pub fn should_intercept_exit_request(
    code: Option<i32>,
    exit_requested: bool,
    shutdown_started: bool,
    close_confirmed: bool,
) -> bool {
    code.is_none() && !exit_requested && !shutdown_started && !close_confirmed
}

impl CloseState {
    /// Evaluate what the shell should do for a window close or tray quit request.
    /// Does not mutate state; callers transition explicitly after executing the decision.
    pub fn decide(&self, input: CloseInput) -> CloseDecision {
        if self.close_confirmed {
            return CloseDecision::AllowClose;
        }
        if self.exit_in_progress || self.exit_dialog_open {
            return CloseDecision::IgnoreAndShow;
        }
        if !input.from_tray_quit
            && input.tray_available
            && input.close_behavior == CloseBehavior::MinimizeToTray
        {
            return CloseDecision::HideToTray;
        }

        let must_ask_on_window_close = !input.from_tray_quit
            && input.tray_available
            && input.close_behavior == CloseBehavior::Ask;
        if !must_ask_on_window_close && input.active_session_count == Some(0) {
            return CloseDecision::DirectExit;
        }

        if self.page_loaded {
            if let Some(count) = input.active_session_count {
                return CloseDecision::AskPage {
                    active_session_count: count,
                };
            }
        }

        CloseDecision::AskNative
    }

    pub fn mark_page_loaded(&mut self) {
        self.page_loaded = true;
    }

    pub fn mark_dialog_open(&mut self) {
        self.exit_dialog_open = true;
    }

    /// Begin a page-handled exit confirmation request via native Tauri event and return a
    /// monotonic sequence token used to guard the fallback-to-native timeout watchdog.
    pub fn begin_page_exit_request(&mut self) -> u64 {
        self.exit_request_seq = self.exit_request_seq.wrapping_add(1);
        self.exit_dialog_open = true;
        self.page_exit_acked = false;
        self.exit_request_seq
    }

    /// Record that the page received `conflua-request-desktop-exit` and took ownership of
    /// displaying the exit confirmation dialog.
    pub fn ack_page_exit_request(&mut self) {
        if self.exit_dialog_open && !self.close_confirmed && !self.exit_in_progress {
            self.page_exit_acked = true;
        }
    }

    /// Return `true` when the page did not acknowledge `seq` before the fallback timeout
    /// and no other transition (cancel, confirm, or native confirm) has occurred.
    pub fn should_fallback_to_native_after_timeout(&self, seq: u64) -> bool {
        self.exit_request_seq == seq
            && self.exit_dialog_open
            && !self.page_exit_acked
            && !self.close_confirmed
            && !self.exit_in_progress
    }

    pub fn cancel_dialog(&mut self) {
        if !self.exit_in_progress {
            self.exit_dialog_open = false;
            self.page_exit_acked = false;
        }
    }

    pub fn begin_native_confirm(&mut self) -> bool {
        if self.close_confirmed || self.exit_in_progress {
            return false;
        }
        self.exit_in_progress = true;
        self.exit_dialog_open = true;
        self.page_exit_acked = false;
        true
    }

    pub fn end_native_confirm(&mut self) {
        self.exit_in_progress = false;
        self.exit_dialog_open = false;
        self.page_exit_acked = false;
    }

    pub fn mark_confirmed(&mut self) -> bool {
        if self.close_confirmed {
            return false;
        }
        self.close_confirmed = true;
        self.exit_in_progress = false;
        self.exit_dialog_open = false;
        self.page_exit_acked = false;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loaded_state() -> CloseState {
        let mut s = CloseState::default();
        s.mark_page_loaded();
        s
    }

    #[test]
    fn minimizes_to_tray_only_when_available_and_not_from_tray_quit() {
        let state = loaded_state();
        assert_eq!(
            state.decide(CloseInput {
                tray_available: true,
                close_behavior: CloseBehavior::MinimizeToTray,
                active_session_count: Some(3),
                from_tray_quit: false,
            }),
            CloseDecision::HideToTray
        );
        assert_eq!(
            state.decide(CloseInput {
                tray_available: false,
                close_behavior: CloseBehavior::MinimizeToTray,
                active_session_count: Some(0),
                from_tray_quit: false,
            }),
            CloseDecision::DirectExit
        );
        assert_eq!(
            state.decide(CloseInput {
                tray_available: true,
                close_behavior: CloseBehavior::MinimizeToTray,
                active_session_count: Some(2),
                from_tray_quit: true,
            }),
            CloseDecision::AskPage {
                active_session_count: 2
            }
        );
    }

    #[test]
    fn ask_behavior_prompts_on_window_close_with_tray_and_direct_exits_otherwise() {
        let state = loaded_state();
        assert_eq!(
            state.decide(CloseInput {
                tray_available: true,
                close_behavior: CloseBehavior::Ask,
                active_session_count: Some(0),
                from_tray_quit: false,
            }),
            CloseDecision::AskPage {
                active_session_count: 0
            }
        );
        assert_eq!(
            state.decide(CloseInput {
                tray_available: true,
                close_behavior: CloseBehavior::Ask,
                active_session_count: Some(2),
                from_tray_quit: false,
            }),
            CloseDecision::AskPage {
                active_session_count: 2
            }
        );
        assert_eq!(
            state.decide(CloseInput {
                tray_available: true,
                close_behavior: CloseBehavior::Ask,
                active_session_count: Some(0),
                from_tray_quit: true,
            }),
            CloseDecision::DirectExit
        );
        assert_eq!(
            state.decide(CloseInput {
                tray_available: false,
                close_behavior: CloseBehavior::Ask,
                active_session_count: Some(0),
                from_tray_quit: false,
            }),
            CloseDecision::DirectExit
        );
    }

    #[test]
    fn exit_behavior_direct_exits_when_idle_and_asks_with_active_sessions() {
        let state = loaded_state();
        assert_eq!(
            state.decide(CloseInput {
                tray_available: true,
                close_behavior: CloseBehavior::Exit,
                active_session_count: Some(0),
                from_tray_quit: false,
            }),
            CloseDecision::DirectExit
        );
        assert_eq!(
            state.decide(CloseInput {
                tray_available: true,
                close_behavior: CloseBehavior::Exit,
                active_session_count: Some(5),
                from_tray_quit: false,
            }),
            CloseDecision::AskPage {
                active_session_count: 5
            }
        );
    }

    #[test]
    fn falls_back_to_native_confirm_when_unloaded_or_unknown_count() {
        let unloaded = CloseState::default();
        assert_eq!(
            unloaded.decide(CloseInput {
                tray_available: true,
                close_behavior: CloseBehavior::Exit,
                active_session_count: Some(2),
                from_tray_quit: false,
            }),
            CloseDecision::AskNative
        );
        let loaded = loaded_state();
        assert_eq!(
            loaded.decide(CloseInput {
                tray_available: true,
                close_behavior: CloseBehavior::Exit,
                active_session_count: None,
                from_tray_quit: false,
            }),
            CloseDecision::AskNative
        );
    }

    #[test]
    fn respects_in_progress_dialog_open_and_confirmed_guards() {
        let mut state = loaded_state();
        state.mark_dialog_open();
        assert_eq!(
            state.decide(CloseInput {
                tray_available: true,
                close_behavior: CloseBehavior::MinimizeToTray,
                active_session_count: Some(0),
                from_tray_quit: false,
            }),
            CloseDecision::IgnoreAndShow
        );
        state.cancel_dialog();
        assert_eq!(
            state.decide(CloseInput {
                tray_available: true,
                close_behavior: CloseBehavior::Exit,
                active_session_count: Some(0),
                from_tray_quit: false,
            }),
            CloseDecision::DirectExit
        );
        assert!(state.mark_confirmed());
        assert!(!state.mark_confirmed());
        assert_eq!(
            state.decide(CloseInput {
                tray_available: true,
                close_behavior: CloseBehavior::Ask,
                active_session_count: Some(2),
                from_tray_quit: false,
            }),
            CloseDecision::AllowClose
        );
    }

    #[test]
    fn intercepts_external_exit_request_only_when_not_already_confirmed_or_exiting() {
        assert!(should_intercept_exit_request(None, false, false, false));
        assert!(!should_intercept_exit_request(Some(0), false, false, false));
        assert!(!should_intercept_exit_request(Some(1), false, false, false));
        assert!(!should_intercept_exit_request(None, true, false, false));
        assert!(!should_intercept_exit_request(None, false, true, false));
        assert!(!should_intercept_exit_request(None, false, false, true));
    }

    #[test]
    fn page_exit_ack_and_timeout_fallback_handle_all_transitions() {
        // Unacknowledged request falls back to native confirm on timeout.
        let mut state = loaded_state();
        let seq1 = state.begin_page_exit_request();
        assert!(state.should_fallback_to_native_after_timeout(seq1));

        // Page ack suppresses fallback timeout.
        state.ack_page_exit_request();
        assert!(!state.should_fallback_to_native_after_timeout(seq1));

        // Cancelling resets dialog and suppresses stale timeout.
        state.cancel_dialog();
        assert!(!state.should_fallback_to_native_after_timeout(seq1));

        // Starting a new request invalidates earlier seq and falls back unless cancelled/confirmed.
        let seq2 = state.begin_page_exit_request();
        assert_ne!(seq1, seq2);
        assert!(!state.should_fallback_to_native_after_timeout(seq1));
        assert!(state.should_fallback_to_native_after_timeout(seq2));

        // Immediate native confirm fallback (e.g. page called cancel_exit(fallbackNative=true))
        // suppresses duplicate watchdog fallback.
        assert!(state.begin_native_confirm());
        assert!(!state.should_fallback_to_native_after_timeout(seq2));
        state.end_native_confirm();
        assert!(!state.should_fallback_to_native_after_timeout(seq2));

        // Confirmed exit suppresses watchdog fallback.
        let seq3 = state.begin_page_exit_request();
        state.mark_confirmed();
        assert!(!state.should_fallback_to_native_after_timeout(seq3));
    }
}
