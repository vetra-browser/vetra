use crate::Language;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Action performed when a user opens a link with a mouse button / modifier combination.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LinkOpenAction {
    BackgroundTab,
    ForegroundTab,
    NewWindow,
}

impl LinkOpenAction {
    pub const ALL: &'static [Self] = &[Self::BackgroundTab, Self::ForegroundTab, Self::NewWindow];

    #[must_use]
    pub const fn config_key(self) -> &'static str {
        match self {
            Self::BackgroundTab => "background_tab",
            Self::ForegroundTab => "foreground_tab",
            Self::NewWindow => "new_window",
        }
    }

    #[must_use]
    pub fn parse_config_key(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "background_tab" | "background-tab" | "background" => Some(Self::BackgroundTab),
            "foreground_tab" | "foreground-tab" | "foreground" | "active_tab" | "active-tab"
            | "active" => Some(Self::ForegroundTab),
            "new_window" | "new-window" | "window" => Some(Self::NewWindow),
            _ => None,
        }
    }

    pub fn parse_optional_config_key(raw: &str) -> Option<Option<Self>> {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") {
            Some(None)
        } else {
            Self::parse_config_key(trimmed).map(Some)
        }
    }

    #[must_use]
    pub const fn default_gestures(self) -> &'static [LinkClickGesture] {
        match self {
            Self::BackgroundTab => &[LinkClickGesture::MiddleClick, LinkClickGesture::CtrlClick],
            Self::ForegroundTab => &[
                LinkClickGesture::ShiftMiddleClick,
                LinkClickGesture::CtrlShiftClick,
            ],
            Self::NewWindow => &[LinkClickGesture::ShiftClick],
        }
    }

    #[must_use]
    pub const fn title(self, language: Language) -> &'static str {
        let s = language.strings();
        match self {
            Self::BackgroundTab => s.link_open_background_tab,
            Self::ForegroundTab => s.link_open_foreground_tab,
            Self::NewWindow => s.link_open_new_window,
        }
    }
}

/// Standard modified link-click gestures customizable by the user across web pages and
/// internal `vetra://` pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LinkClickGesture {
    MiddleClick,
    ShiftMiddleClick,
    CtrlClick,
    ShiftClick,
    CtrlShiftClick,
}

impl LinkClickGesture {
    pub const ALL: &'static [Self] = &[
        Self::MiddleClick,
        Self::ShiftMiddleClick,
        Self::CtrlClick,
        Self::ShiftClick,
        Self::CtrlShiftClick,
    ];

    #[must_use]
    pub const fn config_key(self) -> &'static str {
        match self {
            Self::MiddleClick => "link_middle_click",
            Self::ShiftMiddleClick => "link_shift_middle_click",
            Self::CtrlClick => "link_ctrl_click",
            Self::ShiftClick => "link_shift_click",
            Self::CtrlShiftClick => "link_ctrl_shift_click",
        }
    }

    #[must_use]
    pub fn parse_config_key(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "link_middle_click" => Some(Self::MiddleClick),
            "link_shift_middle_click" => Some(Self::ShiftMiddleClick),
            "link_ctrl_click" => Some(Self::CtrlClick),
            "link_shift_click" => Some(Self::ShiftClick),
            "link_ctrl_shift_click" => Some(Self::CtrlShiftClick),
            _ => None,
        }
    }

    #[must_use]
    pub const fn short_key(self) -> &'static str {
        match self {
            Self::MiddleClick => "middle_click",
            Self::ShiftMiddleClick => "shift_middle_click",
            Self::CtrlClick => "ctrl_click",
            Self::ShiftClick => "shift_click",
            Self::CtrlShiftClick => "ctrl_shift_click",
        }
    }

    #[must_use]
    pub fn parse_token(raw: &str) -> Option<Self> {
        match raw.trim().to_lowercase().as_str() {
            "middle_click" | "middle-click" | "mmb" | "link_middle_click" | "скм" => {
                Some(Self::MiddleClick)
            }
            "shift_middle_click"
            | "shift-middle-click"
            | "shift+middle-click"
            | "shift + middle-click"
            | "shift+mmb"
            | "shift + mmb"
            | "link_shift_middle_click"
            | "shift+скм"
            | "shift + скм" => Some(Self::ShiftMiddleClick),
            "ctrl_click" | "ctrl-click" | "ctrl+click" | "ctrl + click" | "ctrl+lmb"
            | "ctrl + lmb" | "link_ctrl_click" | "ctrl+лкм" | "ctrl + лкм" => {
                Some(Self::CtrlClick)
            }
            "shift_click" | "shift-click" | "shift+click" | "shift + click" | "shift+lmb"
            | "shift + lmb" | "link_shift_click" | "shift+лкм" | "shift + лкм" => {
                Some(Self::ShiftClick)
            }
            "ctrl_shift_click"
            | "ctrl-shift-click"
            | "ctrl+shift+click"
            | "ctrl + shift + click"
            | "ctrl+shift+lmb"
            | "ctrl + shift + lmb"
            | "link_ctrl_shift_click"
            | "ctrl+shift+лкм"
            | "ctrl + shift + лкм" => Some(Self::CtrlShiftClick),
            _ => None,
        }
    }

    #[must_use]
    pub const fn default_action(self) -> LinkOpenAction {
        match self {
            Self::MiddleClick | Self::CtrlClick => LinkOpenAction::BackgroundTab,
            Self::ShiftMiddleClick | Self::CtrlShiftClick => LinkOpenAction::ForegroundTab,
            Self::ShiftClick => LinkOpenAction::NewWindow,
        }
    }

    #[must_use]
    pub const fn display_label(self, language: Language) -> &'static str {
        let s = language.strings();
        match self {
            Self::MiddleClick => s.gesture_link_middle_click_title,
            Self::ShiftMiddleClick => s.gesture_link_shift_middle_click_title,
            Self::CtrlClick => s.gesture_link_ctrl_click_title,
            Self::ShiftClick => s.gesture_link_shift_click_title,
            Self::CtrlShiftClick => s.gesture_link_ctrl_shift_click_title,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkClickBindings {
    background_tab: Vec<LinkClickGesture>,
    foreground_tab: Vec<LinkClickGesture>,
    new_window: Vec<LinkClickGesture>,
}

impl Default for LinkClickBindings {
    fn default() -> Self {
        Self {
            background_tab: LinkOpenAction::BackgroundTab.default_gestures().to_vec(),
            foreground_tab: LinkOpenAction::ForegroundTab.default_gestures().to_vec(),
            new_window: LinkOpenAction::NewWindow.default_gestures().to_vec(),
        }
    }
}

impl LinkClickBindings {
    pub(crate) fn from_explicit_overrides(
        overrides: &[(LinkOpenAction, Vec<LinkClickGesture>)],
    ) -> Self {
        let mut result = Self::default();
        if overrides.is_empty() {
            return result;
        }

        let mut claimed = HashSet::new();
        let mut explicit_actions = HashSet::new();
        let mut deduped: Vec<(LinkOpenAction, Vec<LinkClickGesture>)> =
            Vec::with_capacity(overrides.len());

        for (action, list) in overrides {
            explicit_actions.insert(*action);
            let mut clean = Vec::with_capacity(list.len());
            for &gesture in list {
                if claimed.insert(gesture) {
                    clean.push(gesture);
                }
            }
            deduped.push((*action, clean));
        }

        for &action in LinkOpenAction::ALL {
            if let Some((_, custom)) = deduped.iter().find(|(a, _)| *a == action) {
                result.slot_mut(action).clone_from(custom);
            } else if !explicit_actions.contains(&action) {
                result
                    .slot_mut(action)
                    .retain(|gesture| !claimed.contains(gesture));
            }
        }
        result
    }

    fn slot_mut(&mut self, action: LinkOpenAction) -> &mut Vec<LinkClickGesture> {
        match action {
            LinkOpenAction::BackgroundTab => &mut self.background_tab,
            LinkOpenAction::ForegroundTab => &mut self.foreground_tab,
            LinkOpenAction::NewWindow => &mut self.new_window,
        }
    }

    #[must_use]
    pub fn gestures_for(&self, action: LinkOpenAction) -> &[LinkClickGesture] {
        match action {
            LinkOpenAction::BackgroundTab => &self.background_tab,
            LinkOpenAction::ForegroundTab => &self.foreground_tab,
            LinkOpenAction::NewWindow => &self.new_window,
        }
    }

    #[must_use]
    pub fn action_for(&self, gesture: LinkClickGesture) -> Option<LinkOpenAction> {
        LinkOpenAction::ALL
            .iter()
            .copied()
            .find(|&action| self.gestures_for(action).contains(&gesture))
    }

    /// Sets or clears (`None`) the open action for `gesture`, returning `true` when changed.
    pub fn set_action(
        &mut self,
        gesture: LinkClickGesture,
        action: Option<LinkOpenAction>,
    ) -> bool {
        if self.action_for(gesture) == action {
            return false;
        }
        for &candidate in LinkOpenAction::ALL {
            self.slot_mut(candidate).retain(|&g| g != gesture);
        }
        if let Some(target) = action {
            self.slot_mut(target).push(gesture);
        }
        true
    }

    #[must_use]
    pub fn is_action_default(&self, action: LinkOpenAction) -> bool {
        self.gestures_for(action) == action.default_gestures()
    }

    #[must_use]
    pub fn is_all_default(&self) -> bool {
        LinkOpenAction::ALL
            .iter()
            .copied()
            .all(|action| self.is_action_default(action))
    }

    #[must_use]
    pub fn find_conflict(
        &self,
        target_action: LinkOpenAction,
        gesture: LinkClickGesture,
    ) -> Option<LinkOpenAction> {
        LinkOpenAction::ALL
            .iter()
            .copied()
            .find(|&action| action != target_action && self.gestures_for(action).contains(&gesture))
    }

    /// Assigns `gesture` to `action`, optionally replacing an existing slot.
    ///
    /// # Errors
    ///
    /// Returns `Err(conflicting)` when `gesture` is already bound to another
    /// [`LinkOpenAction`] and `force_steal` is `false`.
    pub fn assign_gesture(
        &mut self,
        action: LinkOpenAction,
        replace_index: Option<usize>,
        gesture: LinkClickGesture,
        force_steal: bool,
    ) -> Result<(), LinkOpenAction> {
        if let Some(conflicting) = self.find_conflict(action, gesture) {
            if !force_steal {
                return Err(conflicting);
            }
            self.slot_mut(conflicting).retain(|&g| g != gesture);
        }

        let slots = self.slot_mut(action);
        if let Some(idx) = replace_index
            && idx < slots.len()
        {
            slots[idx] = gesture;
            let mut i = 0;
            while i < slots.len() {
                if i != idx && slots[i] == gesture {
                    slots.remove(i);
                } else {
                    i += 1;
                }
            }
        } else if !slots.contains(&gesture) {
            slots.push(gesture);
        }
        Ok(())
    }

    pub fn remove_gesture_at(&mut self, action: LinkOpenAction, index: usize) -> bool {
        let slots = self.slot_mut(action);
        if index < slots.len() {
            slots.remove(index);
            true
        } else {
            false
        }
    }

    #[must_use]
    pub fn find_reset_conflict(
        &self,
        action: LinkOpenAction,
    ) -> Option<(LinkClickGesture, LinkOpenAction)> {
        for &default_g in action.default_gestures() {
            if let Some(other) = self.find_conflict(action, default_g) {
                return Some((default_g, other));
            }
        }
        None
    }

    /// Restores `action` to its default gestures.
    ///
    /// # Errors
    ///
    /// Returns `Err((gesture, conflicting))` when one of `action`'s default
    /// gestures is currently bound to another [`LinkOpenAction`] and
    /// `force_steal` is `false`.
    pub fn reset_action(
        &mut self,
        action: LinkOpenAction,
        force_steal: bool,
    ) -> Result<(), (LinkClickGesture, LinkOpenAction)> {
        if !force_steal && let Some(conflict) = self.find_reset_conflict(action) {
            return Err(conflict);
        }
        let defaults = action.default_gestures();
        for &candidate in LinkOpenAction::ALL {
            self.slot_mut(candidate).retain(|g| !defaults.contains(g));
        }
        *self.slot_mut(action) = defaults.to_vec();
        Ok(())
    }

    pub fn reset_all(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_actions_and_localized_gesture_tokens() {
        assert_eq!(
            LinkOpenAction::parse_config_key("background-tab"),
            Some(LinkOpenAction::BackgroundTab)
        );
        assert_eq!(
            LinkOpenAction::parse_config_key("active"),
            Some(LinkOpenAction::ForegroundTab)
        );
        assert_eq!(
            LinkOpenAction::parse_optional_config_key("none"),
            Some(None)
        );
        assert_eq!(LinkOpenAction::parse_optional_config_key(""), Some(None));
        assert_eq!(
            LinkClickGesture::parse_token("скм"),
            Some(LinkClickGesture::MiddleClick)
        );
        assert_eq!(
            LinkClickGesture::parse_token("Ctrl + ЛКМ"),
            Some(LinkClickGesture::CtrlClick)
        );
        assert_eq!(
            LinkClickGesture::parse_token("shift+mmb"),
            Some(LinkClickGesture::ShiftMiddleClick)
        );
        assert_eq!(LinkClickGesture::parse_token("unknown"), None);
    }

    #[test]
    fn explicit_overrides_deduplicate_and_strip_stolen_defaults() {
        let bindings = LinkClickBindings::from_explicit_overrides(&[(
            LinkOpenAction::ForegroundTab,
            vec![
                LinkClickGesture::MiddleClick,
                LinkClickGesture::MiddleClick,
                LinkClickGesture::ShiftClick,
            ],
        )]);
        assert_eq!(
            bindings.gestures_for(LinkOpenAction::ForegroundTab),
            &[LinkClickGesture::MiddleClick, LinkClickGesture::ShiftClick]
        );
        assert_eq!(
            bindings.action_for(LinkClickGesture::MiddleClick),
            Some(LinkOpenAction::ForegroundTab)
        );
        assert_eq!(
            bindings.gestures_for(LinkOpenAction::BackgroundTab),
            &[LinkClickGesture::CtrlClick]
        );
        assert_eq!(bindings.gestures_for(LinkOpenAction::NewWindow), []);
    }

    #[test]
    fn set_action_and_reset_action_detect_and_steal_conflicts() {
        let mut bindings = LinkClickBindings::default();
        assert!(bindings.set_action(
            LinkClickGesture::MiddleClick,
            Some(LinkOpenAction::NewWindow)
        ));
        assert!(!bindings.set_action(
            LinkClickGesture::MiddleClick,
            Some(LinkOpenAction::NewWindow)
        ));
        assert_eq!(
            bindings.reset_action(LinkOpenAction::BackgroundTab, false),
            Err((LinkClickGesture::MiddleClick, LinkOpenAction::NewWindow))
        );
        assert_eq!(
            bindings.reset_action(LinkOpenAction::BackgroundTab, true),
            Ok(())
        );
        assert!(bindings.is_action_default(LinkOpenAction::BackgroundTab));
        assert_eq!(
            bindings.action_for(LinkClickGesture::MiddleClick),
            Some(LinkOpenAction::BackgroundTab)
        );
    }
}
