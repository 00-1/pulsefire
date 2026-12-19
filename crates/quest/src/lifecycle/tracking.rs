//! Valid views can keep drawing during a tracking interruption. A held
//! trigger should survive a flicker in a song, but a frozen menu must
//! never accept a press, including a poll delivered on the next frame.

/// Time before an established tracking loss suspends the app.
pub const HEAD_GRACE_NS: i64 = 150_000_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum HeadTracking {
    /// Some runtimes give valid poses without ever setting TRACKED.
    #[default]
    Unknown,
    Tracked,
    Brief {
        since: i64,
        playing: bool,
    },
    Lost,
}

impl HeadTracking {
    pub(super) fn lost_pose(self) -> bool {
        matches!(self, Self::Brief { .. } | Self::Lost)
    }

    pub(super) fn blocks_input(self) -> bool {
        matches!(self, Self::Brief { playing: false, .. } | Self::Lost)
    }

    pub(super) fn untracked(self, display_ns: i64, suspended: bool, playing: bool) -> Self {
        let since = match self {
            Self::Unknown | Self::Lost => return self,
            Self::Tracked => display_ns,
            Self::Brief { since, .. } => since,
        };
        if suspended || display_ns.saturating_sub(since) >= HEAD_GRACE_NS {
            Self::Lost
        } else {
            Self::Brief { since, playing }
        }
    }
}
