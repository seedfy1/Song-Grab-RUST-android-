//! 下载 / 选片状态机：纯数据流转，不碰窗口、不碰进程。

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrabState {
    Idle,
    Resolving,
    Selecting,
    Downloading,
    Metadata,
    Stored,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrabEvent {
    Start,
    Resolved,
    Selected,
    Downloaded,
    MetadataRead,
    Stored,
    Failed,
    Retry,
    Reset,
}

/// 显式转移函数：非法事件保持原状态，不静默跳变。
pub fn next(state: GrabState, event: GrabEvent) -> GrabState {
    match (state, event) {
        (GrabState::Idle, GrabEvent::Start) => GrabState::Resolving,
        (GrabState::Resolving, GrabEvent::Resolved) => GrabState::Selecting,
        (GrabState::Selecting, GrabEvent::Selected) => GrabState::Downloading,
        (GrabState::Downloading, GrabEvent::Downloaded) => GrabState::Metadata,
        (GrabState::Metadata, GrabEvent::MetadataRead) => GrabState::Stored,
        (GrabState::Stored, GrabEvent::Stored) => GrabState::Idle,
        (GrabState::Failed, GrabEvent::Retry) => GrabState::Idle,
        (_, GrabEvent::Failed) => GrabState::Failed,
        (_, GrabEvent::Reset) => GrabState::Idle,
        (other, _) => other,
    }
}

pub fn is_terminal(state: GrabState) -> bool {
    matches!(state, GrabState::Failed | GrabState::Idle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn happy_path_transitions() {
        let mut s = GrabState::Idle;
        s = next(s, GrabEvent::Start);
        assert_eq!(s, GrabState::Resolving);
        s = next(s, GrabEvent::Resolved);
        s = next(s, GrabEvent::Selected);
        s = next(s, GrabEvent::Downloaded);
        s = next(s, GrabEvent::MetadataRead);
        s = next(s, GrabEvent::Stored);
        assert_eq!(s, GrabState::Idle);
    }

    #[test]
    fn failure_and_retry() {
        let s = next(GrabState::Downloading, GrabEvent::Failed);
        assert_eq!(s, GrabState::Failed);
        assert!(is_terminal(s));
        assert_eq!(next(s, GrabEvent::Retry), GrabState::Idle);
    }

    #[test]
    fn illegal_event_keeps_state() {
        assert_eq!(next(GrabState::Idle, GrabEvent::Downloaded), GrabState::Idle);
        assert_eq!(next(GrabState::Resolving, GrabEvent::Reset), GrabState::Idle);
    }
}
