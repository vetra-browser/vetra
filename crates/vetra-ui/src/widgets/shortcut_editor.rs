use gpui::{
    AnyElement, App, Bounds, ClickEvent, Element, ElementId, GlobalElementId, Hsla,
    InspectorElementId, IntoElement, LayoutId, MouseButton, Pixels, SharedString, SpringState,
    Window, div, prelude::*, px,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use super::{
    AnimatedCollapse, AnimatedHorizontalReveal, BoundsProbe, Button, ButtonSize, ClickHandler,
    IconGlyph, UiLabel, UiPalette, VectorIcon,
};
use crate::motion::{
    AutoHeightSpringState, InteractiveMotion, MotionFrame, SPRING_SETTLE_EPSILON, apply_press_tint,
    effects_standard_spring, lerp_hsla, spring_for_duration_ms,
};

pub const SHORTCUT_CHIP_REMOVE_WIDTH_PX: f32 = 24.0;
pub const SHORTCUT_CHIP_OUTER_OVERHEAD_NO_REMOVE_PX: f32 = 22.0;
pub const SHORTCUT_CHIP_OUTER_OVERHEAD_WITH_REMOVE_PX: f32 = 43.0;

pub(crate) fn shortcut_chip_target_outer_width(
    label_width_px: f32,
    recording: bool,
    has_remove_action: bool,
) -> f32 {
    let overhead = if !recording && has_remove_action {
        SHORTCUT_CHIP_OUTER_OVERHEAD_WITH_REMOVE_PX
    } else {
        SHORTCUT_CHIP_OUTER_OVERHEAD_NO_REMOVE_PX
    };
    (label_width_px + overhead).max(overhead)
}

const CHIP_WIDTH_SETTLE_POS_EPSILON_PX: f32 = 0.35;
const CHIP_WIDTH_SETTLE_VEL_EPSILON_PX: f32 = 4.0;

#[derive(Clone, Debug, PartialEq, Eq)]
struct ChipWidthSignature {
    label: SharedString,
    recording: bool,
    has_remove_action: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct ChipWidthSpringState {
    last_sig: Option<ChipWidthSignature>,
    target_outer_w: Option<f32>,
    waiting_for_measure: bool,
    spring: SpringState,
    initialized_spring: bool,
    settled: bool,
    was_animating: bool,
    updated_at: Instant,
}

impl ChipWidthSpringState {
    pub fn new() -> Self {
        Self {
            last_sig: None,
            target_outer_w: None,
            waiting_for_measure: false,
            spring: SpringState::default(),
            initialized_spring: false,
            settled: true,
            was_animating: false,
            updated_at: Instant::now(),
        }
    }

    pub fn step(
        &mut self,
        label: &SharedString,
        recording: bool,
        has_remove_action: bool,
        measured_label_w: Option<f32>,
        now: Instant,
        reduce_motion: bool,
    ) -> (Option<f32>, bool) {
        let sig = ChipWidthSignature {
            label: label.clone(),
            recording,
            has_remove_action,
        };

        if reduce_motion {
            self.last_sig = Some(sig);
            self.waiting_for_measure = false;
            if let Some(lw) = measured_label_w
                && lw > 0.5
            {
                let tw = shortcut_chip_target_outer_width(lw, recording, has_remove_action);
                self.target_outer_w = Some(tw);
                self.spring = SpringState {
                    position: tw,
                    velocity: 0.0,
                };
                self.initialized_spring = true;
            }
            self.settled = true;
            self.was_animating = false;
            self.updated_at = now;
            return (None, true);
        }

        if self.last_sig.is_none() {
            self.last_sig = Some(sig);
            self.waiting_for_measure = false;
            if let Some(lw) = measured_label_w
                && lw > 0.5
            {
                let tw = shortcut_chip_target_outer_width(lw, recording, has_remove_action);
                self.target_outer_w = Some(tw);
                self.spring = SpringState {
                    position: tw,
                    velocity: 0.0,
                };
                self.initialized_spring = true;
            }
            self.settled = true;
            self.was_animating = false;
            self.updated_at = now;
            return (None, true);
        }

        if self.last_sig.as_ref() != Some(&sig) {
            if !self.initialized_spring
                && let (Some(prev_sig), Some(prev_lw)) = (&self.last_sig, measured_label_w)
                && prev_lw > 0.5
            {
                let prev_w = shortcut_chip_target_outer_width(
                    prev_lw,
                    prev_sig.recording,
                    prev_sig.has_remove_action,
                );
                self.spring = SpringState {
                    position: prev_w,
                    velocity: 0.0,
                };
                self.initialized_spring = true;
            }
            self.last_sig = Some(sig);
            if self.initialized_spring {
                self.waiting_for_measure = true;
                self.settled = false;
                self.was_animating = true;
                self.updated_at = now;
                return (Some(self.spring.position.max(1.0)), false);
            }
            self.settled = true;
            self.was_animating = false;
            self.updated_at = now;
            return (None, true);
        }

        if let Some(lw) = measured_label_w
            && lw > 0.5
        {
            let tw = shortcut_chip_target_outer_width(lw, recording, has_remove_action);
            self.target_outer_w = Some(tw);
            if !self.initialized_spring {
                self.spring = SpringState {
                    position: tw,
                    velocity: 0.0,
                };
                self.initialized_spring = true;
            } else if self.settled {
                self.spring.position = tw;
            }
        }
        self.waiting_for_measure = false;

        if !self.settled {
            let Some(target_w) = self.target_outer_w else {
                self.settled = true;
                self.was_animating = false;
                self.updated_at = now;
                return (None, true);
            };
            let raw_dt = now
                .saturating_duration_since(self.updated_at)
                .as_secs_f32()
                .min(0.05);
            let dt = if self.was_animating {
                raw_dt
            } else {
                raw_dt.min(1.0 / 60.0)
            };
            self.updated_at = now;
            let cfg = spring_for_duration_ms(190, 1.0).unwrap_or_else(effects_standard_spring);
            if dt > 0.0 {
                self.spring = cfg.step(self.spring, target_w, dt);
            }
            if (self.spring.position - target_w).abs() <= CHIP_WIDTH_SETTLE_POS_EPSILON_PX
                && self.spring.velocity.abs() <= CHIP_WIDTH_SETTLE_VEL_EPSILON_PX
            {
                self.spring = SpringState {
                    position: target_w,
                    velocity: 0.0,
                };
                self.settled = true;
                self.was_animating = false;
                return (None, true);
            }
            self.was_animating = true;
            return (Some(self.spring.position.max(1.0)), false);
        }

        self.updated_at = now;
        self.was_animating = false;
        (None, true)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ChipSlotKind {
    Empty,
    Binding(String),
    AppendRecording,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ChipSlotRecord {
    pub uid: u64,
    pub kind: ChipSlotKind,
    pub frozen_label: SharedString,
    pub frozen_has_remove: bool,
    pub frozen_muted: bool,
    pub frozen_recording: bool,
    pub animate_on_mount: bool,
    pub closing: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct ShortcutChipSlotReconciler {
    initialized: bool,
    next_uid: u64,
    slots: Vec<ChipSlotRecord>,
}

impl ShortcutChipSlotReconciler {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn slots(&self) -> &[ChipSlotRecord] {
        &self.slots
    }

    fn new_slot(&mut self, kind: ChipSlotKind, animate_on_mount: bool) -> ChipSlotRecord {
        self.next_uid += 1;
        ChipSlotRecord {
            uid: self.next_uid,
            kind,
            frozen_label: SharedString::default(),
            frozen_has_remove: false,
            frozen_muted: false,
            frozen_recording: false,
            animate_on_mount,
            closing: false,
        }
    }

    pub fn prune_settled_closed(&mut self, closed_uids: &[u64]) {
        if !closed_uids.is_empty() {
            self.slots
                .retain(|s| !(s.closing && closed_uids.contains(&s.uid)));
        }
    }

    pub fn update_frozen_visuals(
        &mut self,
        uid: u64,
        label: SharedString,
        has_remove: bool,
        muted: bool,
        recording: bool,
    ) {
        if let Some(slot) = self.slots.iter_mut().find(|s| s.uid == uid) {
            slot.frozen_label = label;
            slot.frozen_has_remove = has_remove;
            slot.frozen_muted = muted;
            slot.frozen_recording = recording;
        }
    }

    pub fn reconcile(&mut self, bindings: &[String], has_append_recording: bool) {
        if !self.initialized {
            self.initialized = true;
            if bindings.is_empty() {
                let s = self.new_slot(ChipSlotKind::Empty, false);
                self.slots.push(s);
            } else {
                for b in bindings {
                    let s = self.new_slot(ChipSlotKind::Binding(b.clone()), false);
                    self.slots.push(s);
                }
                if has_append_recording {
                    let s = self.new_slot(ChipSlotKind::AppendRecording, false);
                    self.slots.push(s);
                }
            }
            return;
        }

        let live_indices: Vec<usize> = self
            .slots
            .iter()
            .enumerate()
            .filter_map(|(i, s)| (!s.closing).then_some(i))
            .collect();

        if bindings.is_empty() {
            if let Some(&empty_idx) = live_indices
                .iter()
                .find(|&&i| self.slots[i].kind == ChipSlotKind::Empty)
            {
                for &i in &live_indices {
                    if i != empty_idx {
                        self.slots[i].closing = true;
                    }
                }
            } else if let Some(&first_binding_idx) = live_indices
                .iter()
                .find(|&&i| matches!(self.slots[i].kind, ChipSlotKind::Binding(_)))
            {
                self.slots[first_binding_idx].kind = ChipSlotKind::Empty;
                for &i in &live_indices {
                    if i != first_binding_idx {
                        self.slots[i].closing = true;
                    }
                }
            } else {
                for &i in &live_indices {
                    self.slots[i].closing = true;
                }
                let s = self.new_slot(ChipSlotKind::Empty, true);
                self.slots.push(s);
            }
            return;
        }

        if live_indices.len() == 1 && self.slots[live_indices[0]].kind == ChipSlotKind::Empty {
            let idx0 = live_indices[0];
            self.slots[idx0].kind = ChipSlotKind::Binding(bindings[0].clone());
            for (insert_at, b) in (idx0 + 1..).zip(bindings.iter().skip(1)) {
                let s = self.new_slot(ChipSlotKind::Binding(b.clone()), true);
                self.slots.insert(insert_at, s);
            }
            if has_append_recording {
                let s = self.new_slot(ChipSlotKind::AppendRecording, true);
                self.slots.push(s);
            }
            return;
        }

        for &i in &live_indices {
            if self.slots[i].kind == ChipSlotKind::Empty {
                self.slots[i].closing = true;
            }
        }

        let live_binding_slots: Vec<usize> = live_indices
            .iter()
            .copied()
            .filter(|&i| matches!(self.slots[i].kind, ChipSlotKind::Binding(_)))
            .collect();
        let live_append_slot: Option<usize> = live_indices
            .iter()
            .copied()
            .find(|&i| self.slots[i].kind == ChipSlotKind::AppendRecording);

        let m = bindings.len();
        let mut target_to_slot: Vec<Option<usize>> = vec![None; m];
        let mut matched_slots: Vec<usize> = Vec::new();

        for (t_idx, b) in bindings.iter().enumerate() {
            if let Some(&s_idx) = live_binding_slots.iter().find(|&&s_idx| {
                !matched_slots.contains(&s_idx)
                    && matches!(&self.slots[s_idx].kind, ChipSlotKind::Binding(c) if c == b)
            }) {
                target_to_slot[t_idx] = Some(s_idx);
                matched_slots.push(s_idx);
            }
        }

        for (t_idx, b) in bindings.iter().enumerate() {
            if target_to_slot[t_idx].is_none()
                && let Some(&s_idx) = live_binding_slots.get(t_idx)
                && !matched_slots.contains(&s_idx)
            {
                self.slots[s_idx].kind = ChipSlotKind::Binding(b.clone());
                target_to_slot[t_idx] = Some(s_idx);
                matched_slots.push(s_idx);
            }
        }

        let mut append_promoted = false;
        if !has_append_recording
            && let Some(append_idx) = live_append_slot
            && let Some(t_idx) = (0..m).rev().find(|&ti| target_to_slot[ti].is_none())
        {
            self.slots[append_idx].kind = ChipSlotKind::Binding(bindings[t_idx].clone());
            target_to_slot[t_idx] = Some(append_idx);
            matched_slots.push(append_idx);
            append_promoted = true;
        }

        for &s_idx in &live_binding_slots {
            if !matched_slots.contains(&s_idx) {
                self.slots[s_idx].closing = true;
            }
        }

        for (t_idx, b) in bindings.iter().enumerate() {
            if target_to_slot[t_idx].is_none() {
                let insert_pos = if t_idx == 0 {
                    0
                } else if let Some(prev_slot_idx) = target_to_slot[t_idx - 1] {
                    prev_slot_idx + 1
                } else {
                    self.slots.len()
                };
                let new_rec = self.new_slot(ChipSlotKind::Binding(b.clone()), true);
                self.slots.insert(insert_pos, new_rec);
                for mapped in target_to_slot.iter_mut().flatten() {
                    if *mapped >= insert_pos {
                        *mapped += 1;
                    }
                }
                target_to_slot[t_idx] = Some(insert_pos);
            }
        }

        let current_live_append = if append_promoted {
            None
        } else {
            self.slots
                .iter()
                .position(|s| !s.closing && s.kind == ChipSlotKind::AppendRecording)
        };

        if has_append_recording {
            if current_live_append.is_none() {
                if let Some(last) = self.slots.last_mut()
                    && last.closing
                    && last.kind == ChipSlotKind::AppendRecording
                {
                    last.closing = false;
                } else {
                    let s = self.new_slot(ChipSlotKind::AppendRecording, true);
                    self.slots.push(s);
                }
            }
        } else if let Some(app_idx) = current_live_append {
            self.slots[app_idx].closing = true;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ShortcutChipVisuals {
    pub bg: Hsla,
    pub fg: Hsla,
    pub outer_border: Hsla,
    pub remove_width_px: f32,
    pub remove_opacity: f32,
}

#[cfg(test)]
pub(crate) fn resolve_shortcut_chip_visuals(
    p: &UiPalette,
    muted: bool,
    has_remove_action: bool,
    frame: MotionFrame,
    change_pulse: f32,
) -> ShortcutChipVisuals {
    resolve_shortcut_chip_visuals_with_menu(p, muted, has_remove_action, false, frame, change_pulse)
}

pub(crate) fn resolve_shortcut_chip_visuals_with_menu(
    p: &UiPalette,
    muted: bool,
    has_remove_action: bool,
    keep_remove_when_active: bool,
    frame: MotionFrame,
    change_pulse: f32,
) -> ShortcutChipVisuals {
    let active_t = frame.active.clamp(0.0, 1.0);
    let hover_t = frame.hover.clamp(0.0, 1.0);
    let pulse_t = change_pulse.clamp(0.0, 1.0);
    let emph = active_t.max(pulse_t * 0.85);
    let border_emph = active_t.max(pulse_t);

    let rec_bg = lerp_hsla(p.control_bg, p.accent_bg, 0.26);
    let rec_hover_bg = lerp_hsla(p.control_hover_bg, p.accent_bg, 0.34);
    let base_fg = if muted {
        lerp_hsla(p.text_muted, p.text_primary, active_t)
    } else {
        p.text_primary
    };

    let idle_bg = lerp_hsla(p.control_bg, p.control_hover_bg, hover_t);
    let active_bg = lerp_hsla(rec_bg, rec_hover_bg, hover_t);
    let bg = apply_press_tint(lerp_hsla(idle_bg, active_bg, emph), frame.press);
    let fg = lerp_hsla(
        lerp_hsla(base_fg, p.text_strong, hover_t),
        p.text_strong,
        emph,
    );
    let outer_border = lerp_hsla(p.control_border, p.accent_border, border_emph);

    let rem_vis = if !has_remove_action {
        0.0
    } else if keep_remove_when_active {
        1.0
    } else {
        (1.0 - active_t).clamp(0.0, 1.0)
    };
    ShortcutChipVisuals {
        bg,
        fg,
        outer_border,
        remove_width_px: SHORTCUT_CHIP_REMOVE_WIDTH_PX * rem_vis,
        remove_opacity: rem_vis,
    }
}

pub(crate) struct ChipValuePulseState {
    last_steady_label: Option<SharedString>,
    spring: SpringState,
    settled: bool,
    was_animating: bool,
    updated_at: Instant,
}

impl ChipValuePulseState {
    pub fn new() -> Self {
        Self {
            last_steady_label: None,
            spring: SpringState::default(),
            settled: true,
            was_animating: false,
            updated_at: Instant::now(),
        }
    }

    pub fn step(
        &mut self,
        label: &SharedString,
        recording: bool,
        now: Instant,
        reduce_motion: bool,
    ) -> (f32, bool) {
        if reduce_motion {
            if recording {
                if self.last_steady_label.is_none() {
                    self.last_steady_label = Some(SharedString::from("__new_append__"));
                }
            } else {
                self.last_steady_label = Some(label.clone());
            }
            self.spring = SpringState::default();
            self.settled = true;
            self.was_animating = false;
            self.updated_at = now;
            return (0.0, true);
        }

        if recording {
            if self.last_steady_label.is_none() {
                self.last_steady_label = Some(SharedString::from("__new_append__"));
            }
        } else {
            match &self.last_steady_label {
                None => {
                    self.last_steady_label = Some(label.clone());
                }
                Some(prev) if prev != label => {
                    self.last_steady_label = Some(label.clone());
                    self.spring = SpringState {
                        position: 1.0,
                        velocity: 0.0,
                    };
                    self.settled = false;
                    self.was_animating = false;
                    self.updated_at = now;
                    return (1.0, false);
                }
                Some(_) => {}
            }
        }

        if !self.settled {
            let raw_dt = now
                .saturating_duration_since(self.updated_at)
                .as_secs_f32()
                .min(0.05);
            let dt = if self.was_animating {
                raw_dt
            } else {
                raw_dt.min(1.0 / 60.0)
            };
            let cfg = effects_standard_spring();
            if dt > 0.0 {
                self.spring = cfg.step(self.spring, 0.0, dt);
            }
            if cfg.is_settled(self.spring, 0.0, SPRING_SETTLE_EPSILON) {
                self.spring = SpringState::default();
                self.settled = true;
            }
        }
        self.updated_at = now;
        self.was_animating = !self.settled;
        (self.spring.position.clamp(0.0, 1.0), self.settled)
    }
}

pub(crate) struct ShortcutRowBorderMotionState {
    recording_spring: SpringState,
    conflict_spring: SpringState,
    was_animating: bool,
    updated_at: Instant,
}

impl ShortcutRowBorderMotionState {
    pub fn new(recording: bool, conflict: bool, now: Instant) -> Self {
        Self {
            recording_spring: SpringState {
                position: if recording { 1.0 } else { 0.0 },
                velocity: 0.0,
            },
            conflict_spring: SpringState {
                position: if conflict { 1.0 } else { 0.0 },
                velocity: 0.0,
            },
            was_animating: false,
            updated_at: now,
        }
    }

    pub fn step(
        &mut self,
        p: &UiPalette,
        recording: bool,
        conflict: bool,
        now: Instant,
        reduce_motion: bool,
    ) -> (Hsla, bool) {
        let rec_target = if recording { 1.0 } else { 0.0 };
        let conf_target = if conflict { 1.0 } else { 0.0 };

        let settled = if reduce_motion {
            self.recording_spring = SpringState {
                position: rec_target,
                velocity: 0.0,
            };
            self.conflict_spring = SpringState {
                position: conf_target,
                velocity: 0.0,
            };
            true
        } else {
            let raw_dt = now
                .saturating_duration_since(self.updated_at)
                .as_secs_f32()
                .min(0.05);
            let dt = if self.was_animating {
                raw_dt
            } else {
                raw_dt.min(1.0 / 60.0)
            };
            let cfg = effects_standard_spring();
            if dt > 0.0 {
                self.recording_spring = cfg.step(self.recording_spring, rec_target, dt);
                self.conflict_spring = cfg.step(self.conflict_spring, conf_target, dt);
            }
            let rec_done = cfg.is_settled(self.recording_spring, rec_target, SPRING_SETTLE_EPSILON);
            if rec_done {
                self.recording_spring = SpringState {
                    position: rec_target,
                    velocity: 0.0,
                };
            }
            let conf_done =
                cfg.is_settled(self.conflict_spring, conf_target, SPRING_SETTLE_EPSILON);
            if conf_done {
                self.conflict_spring = SpringState {
                    position: conf_target,
                    velocity: 0.0,
                };
            }
            rec_done && conf_done
        };
        self.updated_at = now;
        self.was_animating = !settled;

        let conflict_border = lerp_hsla(p.card_border, p.danger_border, 0.65);
        let rec_c = lerp_hsla(
            p.card_border,
            p.accent_border,
            self.recording_spring.position.clamp(0.0, 1.0),
        );
        let c = lerp_hsla(
            rec_c,
            conflict_border,
            self.conflict_spring.position.clamp(0.0, 1.0),
        );
        (c, settled)
    }
}

struct ShortcutChipElementState {
    pulse: ChipValuePulseState,
    width: ChipWidthSpringState,
    label_w_cell: Rc<Cell<Option<f32>>>,
}

pub struct ShortcutChip {
    id: ElementId,
    label: SharedString,
    recording: bool,
    menu_open: bool,
    muted: bool,
    palette: UiPalette,
    remove_tooltip: Option<SharedString>,
    on_click: Option<ClickHandler>,
    on_remove: Option<(ElementId, ClickHandler)>,
}

impl ShortcutChip {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            recording: false,
            menu_open: false,
            muted: false,
            palette: UiPalette::default(),
            remove_tooltip: None,
            on_click: None,
            on_remove: None,
        }
    }

    pub fn recording(mut self, recording: bool) -> Self {
        self.recording = recording;
        self
    }

    pub fn menu_open(mut self, menu_open: bool) -> Self {
        self.menu_open = menu_open;
        self
    }

    pub fn muted(mut self, muted: bool) -> Self {
        self.muted = muted;
        self
    }

    pub fn palette(mut self, palette: UiPalette) -> Self {
        self.palette = palette;
        self
    }

    pub fn remove_tooltip(mut self, text: impl Into<SharedString>) -> Self {
        self.remove_tooltip = Some(text.into());
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }

    pub fn on_remove(
        mut self,
        remove_id: impl Into<ElementId>,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_remove = Some((remove_id.into(), Box::new(handler)));
        self
    }
}

impl Element for ShortcutChip {
    type RequestLayoutState = AnyElement;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let p = self.palette;
        let id = self.id.clone();
        let main_id = ElementId::NamedChild(Arc::new(id.clone()), SharedString::from("main"));
        let label = self.label.clone();
        let recording = self.recording;
        let menu_open = self.menu_open;
        let muted = self.muted;
        let on_click = self.on_click.take();
        let on_remove = self.on_remove.take();
        let remove_tooltip = self.remove_tooltip.clone();
        let has_remove_action = on_remove.is_some();
        let keep_remove_when_active = menu_open && !recording;
        let reduce_motion = cx.reduce_motion();

        window.with_element_state(
            global_id.expect("ShortcutChip has ElementId"),
            |state: Option<ShortcutChipElementState>, window| {
                let now = Instant::now();
                let mut st = state.unwrap_or_else(|| ShortcutChipElementState {
                    pulse: ChipValuePulseState::new(),
                    width: ChipWidthSpringState::new(),
                    label_w_cell: Rc::new(Cell::new(None)),
                });
                let (pulse, pulse_settled) = st.pulse.step(&label, recording, now, reduce_motion);
                let (explicit_outer_w, width_settled) = st.width.step(
                    &label,
                    recording,
                    has_remove_action,
                    st.label_w_cell.get(),
                    now,
                    reduce_motion,
                );
                if !pulse_settled || !width_settled {
                    window.request_animation_frame();
                }

                let cell_probe = st.label_w_cell.clone();
                let motion = InteractiveMotion::new(main_id.clone(), move |frame| {
                    let vis = resolve_shortcut_chip_visuals_with_menu(
                        &p,
                        muted,
                        has_remove_action,
                        keep_remove_when_active,
                        frame,
                        pulse,
                    );
                    let show_rem_slot = vis.remove_width_px > 0.25 && on_remove.is_some();
                    let right_pad = if has_remove_action {
                        if keep_remove_when_active {
                            7.0
                        } else {
                            7.0 + 3.0 * frame.active.clamp(0.0, 1.0)
                        }
                    } else {
                        10.0
                    };

                    let probed_label = BoundsProbe::new(
                        div().flex_shrink_0().child(UiLabel::new(label)),
                        move |b| {
                            let w = f32::from(b.size.width);
                            if w > 0.5 {
                                cell_probe.set(Some(w));
                            }
                        },
                    );

                    let mut btn = div()
                        .id(main_id)
                        .h(px(28.0))
                        .pl(px(10.0))
                        .pr(px(right_pad))
                        .flex()
                        .flex_row()
                        .items_center()
                        .bg(vis.bg)
                        .text_size(px(13.0))
                        .line_height(px(18.0))
                        .text_color(vis.fg);

                    if explicit_outer_w.is_some() {
                        btn = btn.flex_1().min_w(px(0.0)).child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .flex()
                                .flex_row()
                                .items_center()
                                .overflow_hidden()
                                .child(probed_label),
                        );
                    } else {
                        btn = btn
                            .flex_shrink_0()
                            .child(div().flex().flex_row().items_center().child(probed_label));
                    }

                    if show_rem_slot {
                        btn = btn.rounded_l(px(5.0));
                    } else {
                        btn = btn.rounded(px(5.0));
                    }

                    if let Some(handler) = on_click {
                        btn = btn.on_click(handler);
                    }

                    let mut shell = div()
                        .flex_shrink_0()
                        .flex()
                        .flex_row()
                        .items_center()
                        .rounded(px(6.0))
                        .border_1()
                        .border_color(vis.outer_border)
                        .bg(vis.bg)
                        .overflow_hidden()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(btn);

                    if let Some(w_px) = explicit_outer_w {
                        shell = shell.w(px(w_px));
                    }

                    if show_rem_slot && let Some((rem_id, rem_handler)) = on_remove {
                        let rem_tip = remove_tooltip.clone();
                        let rem_btn = InteractiveMotion::new(rem_id.clone(), move |rframe| {
                            let bg = apply_press_tint(
                                lerp_hsla(p.control_bg, p.danger_bg.opacity(0.85), rframe.hover),
                                rframe.press,
                            );
                            let fg = lerp_hsla(p.text_muted, p.text_strong, rframe.hover);
                            let mut rem_el = div()
                                .id(rem_id)
                                .w(px(SHORTCUT_CHIP_REMOVE_WIDTH_PX))
                                .h(px(28.0))
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded_r(px(5.0))
                                .border_l_1()
                                .border_color(p.control_border.opacity(vis.remove_opacity))
                                .bg(bg)
                                .text_color(fg.opacity(vis.remove_opacity))
                                .child(VectorIcon::new(IconGlyph::Close).size(11.0))
                                .on_click(rem_handler);
                            if let Some(tip) = rem_tip {
                                rem_el =
                                    rem_el.tooltip(super::controls::make_icon_tooltip(tip, &p));
                            }
                            rem_el
                        });
                        shell = shell.child(
                            div()
                                .w(px(vis.remove_width_px))
                                .h(px(28.0))
                                .flex_shrink_0()
                                .overflow_hidden()
                                .opacity(vis.remove_opacity)
                                .child(rem_btn),
                        );
                    }

                    shell
                })
                .active(recording || menu_open);

                let mut any = motion.into_any_element();
                let layout_id = any.request_layout(window, cx);
                ((layout_id, any), st)
            },
        )
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        child: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        child: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        child.paint(window, cx);
    }
}

pub struct ShortcutConflictBanner {
    pub message: SharedString,
    pub replace_id: ElementId,
    pub replace_label: SharedString,
    pub on_replace: ClickHandler,
    pub cancel_id: ElementId,
    pub cancel_label: SharedString,
    pub on_cancel: ClickHandler,
}

#[derive(Clone)]
struct CachedConflictVisuals {
    message: SharedString,
    replace_id: ElementId,
    replace_label: SharedString,
    cancel_id: ElementId,
    cancel_label: SharedString,
}

pub struct ShortcutDropdownSpec {
    pub width_px: f32,
    pub options: Vec<super::SelectOption>,
    pub on_dismiss: Option<super::DismissHandler>,
}

pub struct ShortcutBindingChipSpec {
    pub canonical: String,
    pub label: SharedString,
    pub recording: bool,
    pub dropdown: Option<ShortcutDropdownSpec>,
    pub on_click: ClickHandler,
    pub on_remove: ClickHandler,
}

pub struct ShortcutEmptyChipSpec {
    pub label: SharedString,
    pub muted: bool,
    pub recording: bool,
    pub dropdown: Option<ShortcutDropdownSpec>,
    pub on_click: ClickHandler,
}

pub struct ShortcutAppendChipSpec {
    pub label: SharedString,
    pub on_click: ClickHandler,
}

struct ShortcutRowElementState {
    border: ShortcutRowBorderMotionState,
    controls_height: AutoHeightSpringState,
    controls_height_cell: Rc<Cell<Option<f32>>>,
    last_conflict: Option<CachedConflictVisuals>,
    reconciler: ShortcutChipSlotReconciler,
    settled_closed_uids: Rc<RefCell<Vec<u64>>>,
}

#[doc(hidden)]
pub struct ShortcutRowLayoutState {
    child: AnyElement,
    controls_height_cell: Rc<Cell<Option<f32>>>,
    active_target_h: Option<f32>,
    reduce_motion: bool,
}

pub struct ShortcutActionRow {
    id: ElementId,
    title: SharedString,
    recording_active: bool,
    empty_chip: Option<ShortcutEmptyChipSpec>,
    binding_chips: Vec<ShortcutBindingChipSpec>,
    append_chip: Option<ShortcutAppendChipSpec>,
    trailing_controls: Vec<AnyElement>,
    end_controls: Vec<AnyElement>,
    conflict: Option<ShortcutConflictBanner>,
    remove_tooltip: Option<SharedString>,
    palette: UiPalette,
}

impl ShortcutActionRow {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            recording_active: false,
            empty_chip: None,
            binding_chips: Vec::new(),
            append_chip: None,
            trailing_controls: Vec::new(),
            end_controls: Vec::new(),
            conflict: None,
            remove_tooltip: None,
            palette: UiPalette::default(),
        }
    }

    pub fn recording_active(mut self, active: bool) -> Self {
        self.recording_active = active;
        self
    }

    pub fn empty_chip(mut self, spec: ShortcutEmptyChipSpec) -> Self {
        self.empty_chip = Some(spec);
        self
    }

    pub fn binding_chip(mut self, spec: ShortcutBindingChipSpec) -> Self {
        self.binding_chips.push(spec);
        self
    }

    pub fn append_chip(mut self, spec: ShortcutAppendChipSpec) -> Self {
        self.append_chip = Some(spec);
        self
    }

    pub fn control(mut self, element: impl IntoElement) -> Self {
        self.trailing_controls.push(element.into_any_element());
        self
    }

    /// Places a control in a pinned slot at the far right edge of the row, vertically centered
    /// across all wrapped chip lines (used for the per-row Reset button).
    pub fn end_control(mut self, element: impl IntoElement) -> Self {
        self.end_controls.push(element.into_any_element());
        self
    }

    pub fn conflict(mut self, banner: ShortcutConflictBanner) -> Self {
        self.conflict = Some(banner);
        self
    }

    pub fn palette(mut self, palette: UiPalette) -> Self {
        self.palette = palette;
        self
    }

    pub fn remove_tooltip(mut self, text: impl Into<SharedString>) -> Self {
        self.remove_tooltip = Some(text.into());
        self
    }
}

fn render_conflict_banner_box(
    p: &UiPalette,
    cached: CachedConflictVisuals,
    on_replace: Option<ClickHandler>,
    on_cancel: Option<ClickHandler>,
) -> gpui::Div {
    let p = *p;
    let CachedConflictVisuals {
        message,
        replace_id,
        replace_label,
        cancel_id,
        cancel_label,
    } = cached;
    let banner_bg = lerp_hsla(p.card_bg, p.danger_bg, 0.28);
    let banner_border = lerp_hsla(p.card_border, p.danger_border, 0.55);

    let mut replace_btn = Button::new(replace_id, replace_label)
        .primary()
        .size(ButtonSize::Sm)
        .palette(p);
    if let Some(cb) = on_replace {
        replace_btn = replace_btn.on_click(cb);
    }

    let mut cancel_btn = Button::new(cancel_id, cancel_label)
        .size(ButtonSize::Sm)
        .palette(p);
    if let Some(cb) = on_cancel {
        cancel_btn = cancel_btn.on_click(cb);
    }

    div()
        .w_full()
        .px(px(12.0))
        .py(px(8.0))
        .rounded(px(7.0))
        .bg(banner_bg)
        .border_1()
        .border_color(banner_border)
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .flex_1()
                .min_w(px(180.0))
                .text_size(px(14.0))
                .line_height(px(20.0))
                .text_color(p.danger_text)
                .child(message),
        )
        .child(
            div()
                .flex_shrink_0()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(replace_btn)
                .child(cancel_btn),
        )
}

impl Element for ShortcutActionRow {
    type RequestLayoutState = ShortcutRowLayoutState;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let p = self.palette;
        let base_id = self.id.clone();
        let title = self.title.clone();
        let recording_active = self.recording_active;
        let mut empty_chip = self.empty_chip.take();
        let mut binding_specs: Vec<Option<ShortcutBindingChipSpec>> =
            self.binding_chips.drain(..).map(Some).collect();
        let mut append_chip = self.append_chip.take();
        let trailing_controls: Vec<AnyElement> = std::mem::take(&mut self.trailing_controls);
        let end_controls: Vec<AnyElement> = std::mem::take(&mut self.end_controls);
        let conflict = self.conflict.take();
        let remove_tooltip = self.remove_tooltip.clone();
        let has_conflict = conflict.is_some();
        let reduce_motion = cx.reduce_motion();

        let canonical_list: Vec<String> = binding_specs
            .iter()
            .filter_map(|s| s.as_ref().map(|b| b.canonical.clone()))
            .collect();
        let has_append_recording = append_chip.is_some();

        window.with_element_state(
            global_id.expect("ShortcutActionRow has ElementId"),
            |state: Option<ShortcutRowElementState>, window| {
                let now = Instant::now();
                let mut st = state.unwrap_or_else(|| ShortcutRowElementState {
                    border: ShortcutRowBorderMotionState::new(recording_active, has_conflict, now),
                    controls_height: AutoHeightSpringState::new(now),
                    controls_height_cell: Rc::new(Cell::new(None)),
                    last_conflict: None,
                    reconciler: ShortcutChipSlotReconciler::new(),
                    settled_closed_uids: Rc::new(RefCell::new(Vec::new())),
                });

                let (border_color, border_settled) =
                    st.border
                        .step(&p, recording_active, has_conflict, now, reduce_motion);
                let (explicit_controls_h, height_settled) =
                    st.controls_height
                        .step(st.controls_height_cell.get(), now, reduce_motion);
                let active_target_h = st.controls_height.target_height_px();
                if !border_settled || !height_settled {
                    window.request_animation_frame();
                }

                {
                    let mut closed = st.settled_closed_uids.borrow_mut();
                    if !closed.is_empty() {
                        st.reconciler.prune_settled_closed(&closed);
                        closed.clear();
                    }
                }
                st.reconciler
                    .reconcile(&canonical_list, has_append_recording);

                let mut controls_row = div()
                    .w_full()
                    .flex_shrink_0()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .justify_end()
                    .gap_y(px(6.0))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());

                let slot_snapshots: Vec<ChipSlotRecord> = st.reconciler.slots().to_vec();
                for slot in slot_snapshots {
                    let uid = slot.uid;
                    let reveal_id = ElementId::NamedChild(
                        Arc::new(base_id.clone()),
                        SharedString::from(format!("slot-rev-{uid}")),
                    );
                    let chip_id = ElementId::NamedChild(
                        Arc::new(base_id.clone()),
                        SharedString::from(format!("slot-chip-{uid}")),
                    );
                    let rem_id = ElementId::NamedChild(
                        Arc::new(base_id.clone()),
                        SharedString::from(format!("slot-rem-{uid}")),
                    );

                    if !slot.closing {
                        let live_chip: Option<AnyElement> = match &slot.kind {
                            ChipSlotKind::Binding(target_canonical) => {
                                let found = binding_specs.iter_mut().find_map(|opt| {
                                    if opt
                                        .as_ref()
                                        .is_some_and(|s| s.canonical == *target_canonical)
                                    {
                                        opt.take()
                                    } else {
                                        None
                                    }
                                });
                                found.map(|spec| {
                                    st.reconciler.update_frozen_visuals(
                                        uid,
                                        spec.label.clone(),
                                        true,
                                        false,
                                        spec.recording,
                                    );
                                    let mut chip = ShortcutChip::new(chip_id.clone(), spec.label)
                                        .recording(spec.recording)
                                        .menu_open(spec.dropdown.is_some())
                                        .palette(p)
                                        .on_click(spec.on_click)
                                        .on_remove(rem_id, spec.on_remove);
                                    if let Some(ref tip) = remove_tooltip {
                                        chip = chip.remove_tooltip(tip.clone());
                                    }
                                    if let Some(dd) = spec.dropdown {
                                        div()
                                            .relative()
                                            .flex_shrink_0()
                                            .child(chip)
                                            .child(super::build_anchored_select_menu(
                                                &chip_id,
                                                dd.width_px,
                                                &p,
                                                dd.options,
                                                dd.on_dismiss,
                                            ))
                                            .into_any_element()
                                    } else {
                                        chip.into_any_element()
                                    }
                                })
                            }
                            ChipSlotKind::Empty => empty_chip.take().map(|spec| {
                                st.reconciler.update_frozen_visuals(
                                    uid,
                                    spec.label.clone(),
                                    false,
                                    spec.muted,
                                    spec.recording,
                                );
                                let chip = ShortcutChip::new(chip_id.clone(), spec.label)
                                    .muted(spec.muted)
                                    .recording(spec.recording)
                                    .menu_open(spec.dropdown.is_some())
                                    .palette(p)
                                    .on_click(spec.on_click);
                                if let Some(dd) = spec.dropdown {
                                    div()
                                        .relative()
                                        .flex_shrink_0()
                                        .child(chip)
                                        .child(super::build_anchored_select_menu(
                                            &chip_id,
                                            dd.width_px,
                                            &p,
                                            dd.options,
                                            dd.on_dismiss,
                                        ))
                                        .into_any_element()
                                } else {
                                    chip.into_any_element()
                                }
                            }),
                            ChipSlotKind::AppendRecording => append_chip.take().map(|spec| {
                                st.reconciler.update_frozen_visuals(
                                    uid,
                                    spec.label.clone(),
                                    false,
                                    false,
                                    true,
                                );
                                ShortcutChip::new(chip_id, spec.label)
                                    .recording(true)
                                    .palette(p)
                                    .on_click(spec.on_click)
                                    .into_any_element()
                            }),
                        };

                        if let Some(chip_el) = live_chip {
                            controls_row = controls_row.child(
                                AnimatedHorizontalReveal::new(reveal_id, true, move || chip_el)
                                    .leading_gap_px(6.0)
                                    .animate_on_mount(slot.animate_on_mount),
                            );
                        }
                    } else {
                        let closed_sink = st.settled_closed_uids.clone();
                        let frozen_label = slot.frozen_label;
                        let frozen_muted = slot.frozen_muted;
                        let frozen_rec = slot.frozen_recording;
                        let frozen_rem = slot.frozen_has_remove;
                        controls_row = controls_row.child(
                            AnimatedHorizontalReveal::new(reveal_id, false, move || {
                                let mut chip = ShortcutChip::new(chip_id, frozen_label)
                                    .muted(frozen_muted)
                                    .recording(frozen_rec)
                                    .palette(p);
                                if frozen_rem {
                                    chip = chip.on_remove(rem_id, |_, _, _| {});
                                }
                                chip
                            })
                            .leading_gap_px(6.0)
                            .on_settled_closed(move || {
                                closed_sink.borrow_mut().push(uid);
                            }),
                        );
                    }
                }

                for ctrl in trailing_controls {
                    controls_row = controls_row.child(ctrl);
                }

                let height_probe_cell = st.controls_height_cell.clone();
                let probed_controls = BoundsProbe::new(controls_row, move |b| {
                    let h = f32::from(b.size.height);
                    if h > 0.5 {
                        height_probe_cell.set(Some(h));
                    }
                });
                let mut controls_viewport = div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .child(probed_controls);
                if let Some(h_px) = explicit_controls_h {
                    controls_viewport = controls_viewport.h(px(h_px)).overflow_hidden();
                }

                let mut right_side = div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_end()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(controls_viewport);
                for ctrl in end_controls {
                    right_side = right_side.child(ctrl);
                }

                let top_row = div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(14.0))
                    .child(
                        div()
                            .flex_shrink_0()
                            .max_w(px(260.0))
                            .text_size(px(16.0))
                            .line_height(px(22.0))
                            .text_color(p.text_strong)
                            .child(title),
                    )
                    .child(right_side);

                let mut active_handlers: Option<(ClickHandler, ClickHandler)> = None;
                if let Some(banner) = conflict {
                    st.last_conflict = Some(CachedConflictVisuals {
                        message: banner.message,
                        replace_id: banner.replace_id,
                        replace_label: banner.replace_label,
                        cancel_id: banner.cancel_id,
                        cancel_label: banner.cancel_label,
                    });
                    active_handlers = Some((banner.on_replace, banner.on_cancel));
                }

                let conflict_collapse_id = ElementId::NamedChild(
                    Arc::new(base_id.clone()),
                    SharedString::from("conflict-collapse"),
                );
                let mut card = div()
                    .id(base_id)
                    .w_full()
                    .px(px(16.0))
                    .py(px(12.0))
                    .flex()
                    .flex_col()
                    .rounded(px(10.0))
                    .bg(p.card_bg)
                    .border_1()
                    .border_color(border_color)
                    .child(top_row);

                if let Some(cached) = st.last_conflict.clone() {
                    card = card.child(
                        AnimatedCollapse::new(conflict_collapse_id, has_conflict, move || {
                            let (on_rep, on_can) = match active_handlers {
                                Some((r, c)) => (Some(r), Some(c)),
                                None => (None, None),
                            };
                            render_conflict_banner_box(&p, cached, on_rep, on_can)
                        })
                        .top_gap_px(10.0),
                    );
                }

                let mut any = card.into_any_element();
                let layout_id = any.request_layout(window, cx);
                let layout_state = ShortcutRowLayoutState {
                    child: any,
                    controls_height_cell: st.controls_height_cell.clone(),
                    active_target_h,
                    reduce_motion,
                };
                ((layout_id, layout_state), st)
            },
        )
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        state: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        state.child.prepaint(window, cx);
        if AutoHeightSpringState::needs_reframe(
            state.active_target_h,
            state.controls_height_cell.get(),
            state.reduce_motion,
        ) {
            window.request_animation_frame();
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        state: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        state.child.paint(window, cx);
    }
}
