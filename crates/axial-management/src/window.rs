use super::Rect;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CloseMode {
    Request,
    Disconnect,
    Kill,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WindowAction {
    Close(CloseMode),
    Minimize,
    Restore,
    Maximize,
    Fullscreen,
}

/// Maximize and fullscreen share one restore rectangle until both are cleared.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fill {
    pub restore: Rect,
    pub maximized: bool,
    pub fullscreen: bool,
}

impl Fill {
    pub fn moved(self, from: Rect, to: Rect) -> Option<Self> {
        let [x, y] = [0, 1].map(|i| {
            let origin = i128::from(self.restore.origin()[i]) + i128::from(to.origin()[i])
                - i128::from(from.origin()[i]);
            i64::try_from(origin).ok()
        });
        Some(Self {
            restore: Rect::new([x?, y?], self.restore.size())?,
            ..self
        })
    }
}

#[derive(Clone, Copy)]
pub enum WindowChange {
    Close(CloseMode),
    Minimized(bool),
    Fill {
        maximized: Option<bool>,
        fullscreen: Option<bool>,
    },
}

impl WindowAction {
    pub fn change(self, current: Option<Fill>, minimized: bool) -> WindowChange {
        use WindowChange::*;
        match self {
            Self::Close(mode) => Close(mode),
            Self::Minimize => Minimized(true),
            Self::Restore if minimized => Minimized(false),
            Self::Restore => Fill {
                maximized: Some(false),
                fullscreen: Some(false),
            },
            Self::Maximize => Fill {
                maximized: Some(!current.is_some_and(|f| f.maximized && !f.fullscreen)),
                fullscreen: Some(false),
            },
            Self::Fullscreen => Fill {
                maximized: None,
                fullscreen: Some(!current.is_some_and(|f| f.fullscreen)),
            },
        }
    }
}

impl WindowChange {
    /// Preview and commit use the same World geometry. Repeated requests
    /// keep the window in place even if another seat has moved its camera.
    pub fn target(
        self,
        current: Option<Fill>,
        rect: Rect,
        full: impl FnOnce() -> Option<Rect>,
    ) -> Option<(Rect, Option<Fill>)> {
        let Self::Fill {
            maximized,
            fullscreen,
        } = self
        else {
            return Some((rect, current));
        };
        let maximized = maximized.unwrap_or_else(|| current.is_some_and(|f| f.maximized));
        let fullscreen = fullscreen.unwrap_or_else(|| current.is_some_and(|f| f.fullscreen));
        let restore = current.map_or(rect, |f| f.restore);
        if !maximized && !fullscreen {
            return Some((restore, None));
        }
        let target = if current.is_some_and(|f| f.fullscreen == fullscreen) {
            rect
        } else {
            full()?
        };
        Some((
            target,
            Some(Fill {
                restore,
                maximized,
                fullscreen,
            }),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fullscreen_move_translates_the_original_restore_rect_across_maximize() {
        let original = Rect::new([-120, 135], [360, 270]).expect("valid rectangle");
        let view = Rect::new([0; 2], [1920, 1080]).expect("valid viewport");
        let toggle = |action: WindowAction, fill, rect| {
            action
                .change(fill, false)
                .target(fill, rect, || Some(view))
                .expect("fits")
        };
        let (_, max) = toggle(WindowAction::Maximize, None, original);
        let (r, state) = toggle(WindowAction::Fullscreen, max, view);
        let delta = [120, -135];
        let moved = r.translated(delta).expect("in bounds");
        let state = state.expect("fullscreen").moved(r, moved);
        let repeated = WindowChange::Fill {
            maximized: None,
            fullscreen: Some(true),
        };
        assert_eq!(
            repeated.target(state, moved, || panic!("already fullscreen")),
            Some((moved, state))
        );
        let (_, max) = toggle(WindowAction::Fullscreen, state, moved);
        assert!(max.is_some_and(|f| f.maximized && !f.fullscreen));
        assert_eq!(
            toggle(WindowAction::Maximize, max, view),
            (original.translated(delta).expect("in bounds"), None)
        );
    }
}
