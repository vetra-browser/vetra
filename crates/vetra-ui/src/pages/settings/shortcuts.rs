use super::types::*;
use crate::widgets::{
    AnimatedHorizontalReveal, IconButton, IconGlyph, SELECT_DEFAULT_WIDTH_PX, SelectOption,
    ShortcutActionRow, ShortcutAppendChipSpec, ShortcutBindingChipSpec, ShortcutConflictBanner,
    ShortcutDropdownSpec, ShortcutEmptyChipSpec, UiPalette, build_anchored_select_menu,
};
use gpui::{IntoElement, SharedString, div, prelude::*};
use vetra_core::{
    Language, LinkClickBindings, LinkClickGesture, LinkOpenAction, ShortcutAction,
    ShortcutBindings, ShortcutGroup, format_shortcut_display,
};

#[allow(clippy::too_many_arguments)]
pub(super) fn build_shortcut_action_row(
    action: ShortcutAction,
    bindings: &ShortcutBindings,
    shortcut_edit: &ShortcutEditState,
    language: Language,
    palette: &UiPalette,
    on_start_record: &StartShortcutRecordHandler,
    on_remove: &RemoveShortcutHandler,
    on_reset_action: &ResetShortcutActionHandler,
    on_confirm_conflict: &WindowActionCallback,
    on_cancel_edit: &WindowActionCallback,
) -> ShortcutActionRow {
    let palette = *palette;
    let s = language.strings();
    let key_id = action.config_key();
    let assigned = bindings.shortcuts_for(action);
    let is_default = bindings.is_action_default(action);

    let (is_recording_row, recording_replace_idx) = match shortcut_edit {
        ShortcutEditState::Recording {
            action: rec_action,
            replace_index,
        } if *rec_action == action => (true, *replace_index),
        _ => (false, None),
    };

    let is_recording_append =
        is_recording_row && recording_replace_idx.is_none() && !assigned.is_empty();

    let mut row = ShortcutActionRow::new(
        SharedString::from(format!("shortcut-row-{key_id}")),
        action.title(language),
    )
    .recording_active(is_recording_row)
    .remove_tooltip(s.tooltip_remove)
    .palette(palette);

    if assigned.is_empty() {
        let is_empty_recording = is_recording_row && recording_replace_idx.is_none();
        let label = if is_empty_recording {
            s.settings_shortcut_recording
        } else {
            s.settings_shortcut_not_set
        };
        let cb_start = on_start_record.clone();
        let cb_cancel = on_cancel_edit.clone();
        row = row.empty_chip(ShortcutEmptyChipSpec {
            label: label.into(),
            muted: !is_empty_recording,
            recording: is_empty_recording,
            dropdown: None,
            on_click: Box::new(move |_, window, cx| {
                if is_empty_recording {
                    cb_cancel(window, cx);
                } else {
                    cb_start(&(action, None), window, cx);
                }
            }),
        });
    } else {
        for (idx, canonical) in assigned.iter().enumerate() {
            let is_chip_recording = is_recording_row && recording_replace_idx == Some(idx);
            let label = if is_chip_recording {
                SharedString::from(s.settings_shortcut_recording)
            } else {
                SharedString::from(
                    format_shortcut_display(canonical).unwrap_or_else(|| canonical.clone()),
                )
            };
            let cb_click = on_start_record.clone();
            let cb_cancel = on_cancel_edit.clone();
            let cb_remove = on_remove.clone();

            row = row.binding_chip(ShortcutBindingChipSpec {
                canonical: canonical.clone(),
                label,
                recording: is_chip_recording,
                dropdown: None,
                on_click: Box::new(move |_, window, cx| {
                    if is_chip_recording {
                        cb_cancel(window, cx);
                    } else {
                        cb_click(&(action, Some(idx)), window, cx);
                    }
                }),
                on_remove: Box::new(move |_, window, cx| cb_remove(&(action, idx), window, cx)),
            });
        }
    }

    if is_recording_append {
        let cb_cancel_append = on_cancel_edit.clone();
        row = row.append_chip(ShortcutAppendChipSpec {
            label: s.settings_shortcut_recording.into(),
            on_click: Box::new(move |_, window, cx| cb_cancel_append(window, cx)),
        });
    }

    let is_recording_any_append = is_recording_row && recording_replace_idx.is_none();
    let cb_add = on_start_record.clone();
    let cb_cancel_add = on_cancel_edit.clone();
    row = row.control(
        AnimatedHorizontalReveal::new(
            SharedString::from(format!("shortcut-add-rev-{key_id}")),
            !assigned.is_empty(),
            move || {
                IconButton::new(
                    SharedString::from(format!("shortcut-add-{key_id}")),
                    IconGlyph::Plus,
                )
                .box_size(28.0)
                .icon_size(13.0)
                .palette(palette)
                .tooltip(s.tooltip_add_shortcut)
                .on_click(move |_, window, cx| {
                    if is_recording_any_append {
                        cb_cancel_add(window, cx);
                    } else {
                        cb_add(&(action, None), window, cx);
                    }
                })
            },
        )
        .leading_gap_px(6.0),
    );

    let cb_reset = on_reset_action.clone();
    let reset_btn_id = SharedString::from(format!("shortcut-reset-{key_id}"));
    row = row.end_control(
        AnimatedHorizontalReveal::new(
            SharedString::from(format!("shortcut-reset-rev-{key_id}")),
            !is_default,
            move || {
                IconButton::new(reset_btn_id, IconGlyph::RotateCw)
                    .ghost()
                    .danger_on_hover()
                    .box_size(28.0)
                    .icon_size(13.0)
                    .palette(palette)
                    .tooltip(s.settings_downloads_folder_reset)
                    .on_click(move |_, window, cx| cb_reset(&action, window, cx))
            },
        )
        .leading_gap_px(6.0),
    );

    if let ShortcutEditState::Conflict {
        action: conflict_target,
        conflicting_action,
        pending,
    } = shortcut_edit
        && *conflict_target == action
    {
        let raw_sc = match pending {
            PendingShortcutOp::Assign { shortcut, .. } => shortcut.as_str(),
            PendingShortcutOp::ResetAction {
                conflicting_shortcut,
            } => conflicting_shortcut.as_str(),
        };
        let sc_display = format_shortcut_display(raw_sc).unwrap_or_else(|| raw_sc.to_string());
        let message =
            language.format_shortcut_conflict(&sc_display, conflicting_action.title(language));
        let cb_confirm = on_confirm_conflict.clone();
        let cb_cancel_conflict = on_cancel_edit.clone();
        row = row.conflict(ShortcutConflictBanner {
            message: SharedString::from(message),
            replace_id: SharedString::from(format!("shortcut-conflict-replace-{key_id}")).into(),
            replace_label: s.settings_shortcut_replace.into(),
            on_replace: Box::new(move |_, window, cx| cb_confirm(window, cx)),
            cancel_id: SharedString::from(format!("shortcut-conflict-cancel-{key_id}")).into(),
            cancel_label: s.settings_shortcut_cancel.into(),
            on_cancel: Box::new(move |_, window, cx| cb_cancel_conflict(window, cx)),
        });
    }

    row
}

fn build_link_click_gesture_dropdown(
    action: LinkOpenAction,
    replace_index: Option<usize>,
    assigned: &[LinkClickGesture],
    language: Language,
    on_select: &SelectLinkClickGestureHandler,
    on_dismiss: &LinkClickPickerDismissHandler,
) -> ShortcutDropdownSpec {
    let key_id = action.config_key();
    let slot_tag = match replace_index {
        Some(idx) => format!("chip-{idx}"),
        None => "add".to_string(),
    };
    let current_at_slot = replace_index.and_then(|idx| assigned.get(idx).copied());
    let mut options = Vec::with_capacity(LinkClickGesture::ALL.len());
    for &gesture in LinkClickGesture::ALL {
        let (selected, disabled) = match replace_index {
            Some(_) => {
                let is_current = current_at_slot == Some(gesture);
                let on_other_chip_in_row = !is_current && assigned.contains(&gesture);
                (is_current, on_other_chip_in_row)
            }
            None => {
                let already_on_row = assigned.contains(&gesture);
                (already_on_row, already_on_row)
            }
        };
        let opt_id = SharedString::from(format!(
            "link-open-opt-{key_id}-{slot_tag}-{}",
            gesture.short_key()
        ));
        let cb_select = on_select.clone();
        options.push(
            SelectOption::new(opt_id, gesture.display_label(language), selected)
                .disabled(disabled)
                .on_click(move |_, window, cx| {
                    cb_select(&(action, replace_index, gesture), window, cx);
                }),
        );
    }
    let cb_dismiss = on_dismiss.clone();
    ShortcutDropdownSpec {
        width_px: SELECT_DEFAULT_WIDTH_PX,
        options,
        on_dismiss: Some(Box::new(move |ev, window, cx| cb_dismiss(ev, window, cx))),
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_link_click_action_row(
    action: LinkOpenAction,
    bindings: &LinkClickBindings,
    link_click_edit: &LinkClickEditState,
    language: Language,
    palette: &UiPalette,
    on_toggle_picker: &ToggleLinkClickPickerHandler,
    on_dismiss_picker: &LinkClickPickerDismissHandler,
    on_select_gesture: &SelectLinkClickGestureHandler,
    on_remove: &RemoveLinkClickGestureHandler,
    on_reset_action: &ResetLinkClickActionHandler,
    on_confirm_conflict: &WindowActionCallback,
    on_cancel_edit: &WindowActionCallback,
) -> ShortcutActionRow {
    let palette = *palette;
    let s = language.strings();
    let key_id = action.config_key();
    let assigned = bindings.gestures_for(action);
    let is_default = bindings.is_action_default(action);

    let (is_selecting_row, selecting_replace_idx) = match link_click_edit {
        LinkClickEditState::Selecting {
            action: sel_action,
            replace_index,
        } if *sel_action == action => (true, *replace_index),
        _ => (false, None),
    };

    let mut row = ShortcutActionRow::new(
        SharedString::from(format!("link-open-row-{key_id}")),
        action.title(language),
    )
    .recording_active(is_selecting_row)
    .remove_tooltip(s.tooltip_remove)
    .palette(palette);

    if assigned.is_empty() {
        let is_empty_open = is_selecting_row && selecting_replace_idx.is_none();
        let dropdown = is_empty_open.then(|| {
            build_link_click_gesture_dropdown(
                action,
                None,
                assigned,
                language,
                on_select_gesture,
                on_dismiss_picker,
            )
        });
        let cb_toggle = on_toggle_picker.clone();
        row = row.empty_chip(ShortcutEmptyChipSpec {
            label: s.settings_shortcut_not_set.into(),
            muted: !is_empty_open,
            recording: false,
            dropdown,
            on_click: Box::new(move |_, window, cx| cb_toggle(&(action, None), window, cx)),
        });
    } else {
        for (idx, &gesture) in assigned.iter().enumerate() {
            let is_chip_open = is_selecting_row && selecting_replace_idx == Some(idx);
            let dropdown = is_chip_open.then(|| {
                build_link_click_gesture_dropdown(
                    action,
                    Some(idx),
                    assigned,
                    language,
                    on_select_gesture,
                    on_dismiss_picker,
                )
            });
            let cb_toggle = on_toggle_picker.clone();
            let cb_remove = on_remove.clone();
            row = row.binding_chip(ShortcutBindingChipSpec {
                canonical: gesture.short_key().to_string(),
                label: gesture.display_label(language).into(),
                recording: false,
                dropdown,
                on_click: Box::new(move |_, window, cx| {
                    cb_toggle(&(action, Some(idx)), window, cx);
                }),
                on_remove: Box::new(move |_, window, cx| cb_remove(&(action, idx), window, cx)),
            });
        }
    }

    let can_append = !assigned.is_empty() && assigned.len() < LinkClickGesture::ALL.len();
    let is_add_open = is_selecting_row && selecting_replace_idx.is_none() && can_append;
    let add_dropdown = is_add_open.then(|| {
        build_link_click_gesture_dropdown(
            action,
            None,
            assigned,
            language,
            on_select_gesture,
            on_dismiss_picker,
        )
    });
    let cb_add = on_toggle_picker.clone();
    let add_btn_id = gpui::ElementId::from(SharedString::from(format!("link-open-add-{key_id}")));
    row = row.control(
        AnimatedHorizontalReveal::new(
            SharedString::from(format!("link-open-add-rev-{key_id}")),
            can_append,
            move || {
                let btn = IconButton::new(add_btn_id.clone(), IconGlyph::Plus)
                    .box_size(28.0)
                    .icon_size(13.0)
                    .active(is_add_open)
                    .palette(palette)
                    .tooltip(s.tooltip_add_gesture)
                    .on_click(move |_, window, cx| cb_add(&(action, None), window, cx));
                if let Some(dd) = add_dropdown {
                    div()
                        .relative()
                        .flex_shrink_0()
                        .child(btn)
                        .child(build_anchored_select_menu(
                            &add_btn_id,
                            dd.width_px,
                            &palette,
                            dd.options,
                            dd.on_dismiss,
                        ))
                        .into_any_element()
                } else {
                    btn.into_any_element()
                }
            },
        )
        .leading_gap_px(6.0),
    );

    let cb_reset = on_reset_action.clone();
    let reset_btn_id = SharedString::from(format!("link-open-reset-{key_id}"));
    row = row.end_control(
        AnimatedHorizontalReveal::new(
            SharedString::from(format!("link-open-reset-rev-{key_id}")),
            !is_default,
            move || {
                IconButton::new(reset_btn_id, IconGlyph::RotateCw)
                    .ghost()
                    .danger_on_hover()
                    .box_size(28.0)
                    .icon_size(13.0)
                    .palette(palette)
                    .tooltip(s.settings_downloads_folder_reset)
                    .on_click(move |_, window, cx| cb_reset(&action, window, cx))
            },
        )
        .leading_gap_px(6.0),
    );

    if let LinkClickEditState::Conflict {
        action: conflict_target,
        conflicting_action,
        pending,
    } = link_click_edit
        && *conflict_target == action
    {
        let gesture = match pending {
            PendingLinkClickOp::Assign { gesture, .. } => *gesture,
            PendingLinkClickOp::ResetAction {
                conflicting_gesture,
            } => *conflicting_gesture,
        };
        let message = language.format_shortcut_conflict(
            gesture.display_label(language),
            conflicting_action.title(language),
        );
        let cb_confirm = on_confirm_conflict.clone();
        let cb_cancel = on_cancel_edit.clone();
        row = row.conflict(ShortcutConflictBanner {
            message: SharedString::from(message),
            replace_id: SharedString::from(format!("link-open-conflict-replace-{key_id}")).into(),
            replace_label: s.settings_shortcut_replace.into(),
            on_replace: Box::new(move |_, window, cx| cb_confirm(window, cx)),
            cancel_id: SharedString::from(format!("link-open-conflict-cancel-{key_id}")).into(),
            cancel_label: s.settings_shortcut_cancel.into(),
            on_cancel: Box::new(move |_, window, cx| cb_cancel(window, cx)),
        });
    }

    row
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ShortcutSettingsBlockSpec {
    Tabs {
        direct_group: ShortcutGroup,
        collapsible_group: Option<ShortcutGroup>,
    },
    Flat {
        group: ShortcutGroup,
    },
}

pub(crate) const SHORTCUT_SETTINGS_BLOCKS: &[ShortcutSettingsBlockSpec] = &[
    ShortcutSettingsBlockSpec::Tabs {
        direct_group: ShortcutGroup::Tabs,
        collapsible_group: Some(ShortcutGroup::NumberedTabs),
    },
    ShortcutSettingsBlockSpec::Flat {
        group: ShortcutGroup::Pages,
    },
    ShortcutSettingsBlockSpec::Flat {
        group: ShortcutGroup::Navigation,
    },
    ShortcutSettingsBlockSpec::Flat {
        group: ShortcutGroup::Window,
    },
];

pub(in crate::pages) fn shortcut_group_title(
    group: ShortcutGroup,
    s: &vetra_core::UiStrings,
) -> &'static str {
    match group {
        ShortcutGroup::Tabs => s.settings_shortcuts_group_tabs,
        ShortcutGroup::NumberedTabs => s.settings_shortcuts_group_numbered_tabs,
        ShortcutGroup::Pages => s.settings_shortcuts_group_pages,
        ShortcutGroup::Navigation => s.settings_shortcuts_group_navigation,
        ShortcutGroup::Window => s.settings_shortcuts_group_window,
    }
}
