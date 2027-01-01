use super::super::*;

impl VetraWindow {
    pub(in crate::window) fn apply_toolbar_reorder_in_panel(
        &mut self,
        panel: ChromePanel,
        next_keys: Vec<ToolbarItemKey>,
        dragged_new_index: Option<usize>,
    ) {
        if self
            .settings
            .panels
            .get(panel)
            .is_some_and(|p| p.edge.is_vertical())
        {
            *self.panel_items_mut(panel) = next_keys.into_iter().map(|k| k.item).collect();
            return;
        }
        let panel_id = self
            .settings
            .panels
            .get(panel)
            .map_or("panel", |p| p.id.as_str());
        let gap_px = self
            .stylesheet
            .resolve(Some(panel_id), &["panel"])
            .gap
            .unwrap_or(6.0)
            .max(0.0);
        let old_keys = self.global_panel_keys(panel);
        let old_bounds: Vec<(ToolbarItemKey, f32, f32)> = old_keys
            .iter()
            .copied()
            .filter_map(|key| {
                self.toolbar
                    .item_bounds
                    .get(&key)
                    .and_then(|slot| *slot.borrow())
                    .map(|b| (key, f32::from(b.origin.x), f32::from(b.size.width)))
            })
            .collect();
        let dragged_key = dragged_new_index.and_then(|idx| next_keys.get(idx).copied());
        let predicted = predict_toolbar_slot_lefts_by_key(&next_keys, &old_bounds, gap_px);
        if !predicted.is_empty() {
            for (key, new_left, new_width) in predicted {
                if let Some(&(_, old_left, _)) =
                    old_bounds.iter().find(|(b_key, _, _)| *b_key == key)
                    && dragged_key != Some(key)
                {
                    let delta = old_left - new_left;
                    if delta.abs() > 0.1 {
                        self.toolbar
                            .slide_offsets
                            .entry(key)
                            .or_default()
                            .add_delta(delta);
                    }
                }
                if let Some(slot) = self.toolbar.item_bounds.get(&key) {
                    let prev_y = slot.borrow().map(|b| b.origin.y).unwrap_or_else(|| px(0.0));
                    let prev_h = slot
                        .borrow()
                        .map(|b| b.size.height)
                        .unwrap_or_else(|| px(0.0));
                    *slot.borrow_mut() = Some(Bounds::new(
                        point(px(new_left), prev_y),
                        size(px(new_width), prev_h),
                    ));
                }
            }
            self.toolbar.slide_last_step = None;
        }
        *self.panel_items_mut(panel) = next_keys.into_iter().map(|k| k.item).collect();
    }

    fn update_panel_bounds_and_slides(
        &mut self,
        order: &[ToolbarItemKey],
        old_bounds: &[(ToolbarItemKey, f32, f32)],
        lookup_bounds: &[(ToolbarItemKey, f32, f32)],
        gap_px: f32,
        skip_slide: Option<ToolbarItemKey>,
    ) {
        let predicted = predict_toolbar_slot_lefts_by_key(order, lookup_bounds, gap_px);
        for (key, new_left, new_width) in predicted {
            if let Some(&(_, old_left, _)) = old_bounds.iter().find(|(b_key, _, _)| *b_key == key)
                && skip_slide != Some(key)
            {
                let delta = old_left - new_left;
                if delta.abs() > 0.1 {
                    self.toolbar
                        .slide_offsets
                        .entry(key)
                        .or_default()
                        .add_delta(delta);
                }
            }
            if let Some(slot) = self.toolbar.item_bounds.get(&key) {
                let prev_y = slot.borrow().map(|b| b.origin.y).unwrap_or_else(|| px(0.0));
                let prev_h = slot
                    .borrow()
                    .map(|b| b.size.height)
                    .unwrap_or_else(|| px(0.0));
                *slot.borrow_mut() = Some(Bounds::new(
                    point(px(new_left), prev_y),
                    size(px(new_width), prev_h),
                ));
            }
        }
    }

    pub(super) fn remove_panel_item_with_slides(&mut self, panel: ChromePanel, index: usize) {
        let Some(panel_cfg) = self.settings.panels.get(panel) else {
            return;
        };
        if index >= panel_cfg.items.len() {
            return;
        }
        if !panel_cfg.edge.is_vertical() {
            let panel_id = panel_cfg.id.clone();
            let gap_px = self
                .stylesheet
                .resolve(Some(panel_id.as_str()), &["panel"])
                .gap
                .unwrap_or(6.0)
                .max(0.0);
            let old_keys = self.global_panel_keys(panel);
            let old_bounds = self.collect_panel_item_bounds(&old_keys);
            let mut next_keys = old_keys;
            let removed_key = next_keys.remove(index);
            self.update_panel_bounds_and_slides(
                &next_keys,
                &old_bounds,
                &old_bounds,
                gap_px,
                Some(removed_key),
            );
            self.toolbar.slide_offsets.remove(&removed_key);
            self.toolbar.slide_last_step = None;
        }
        self.settings.panels[panel].items.remove(index);
    }

    pub(in crate::window) fn apply_toolbar_panel_transfer(
        &mut self,
        source_panel: ChromePanel,
        source_index: usize,
        target_panel: ChromePanel,
        insert_idx: usize,
    ) -> usize {
        let panel_gap_and_pl = |panel: ChromePanel| {
            let panel_id = self
                .settings
                .panels
                .get(panel)
                .map_or("panel", |p| p.id.as_str());
            let st = self.stylesheet.resolve(Some(panel_id), &["panel"]);
            (
                st.gap.unwrap_or(6.0).max(0.0),
                st.padding.map_or(8.0, |p| p.left.max(0.0)),
            )
        };
        let (source_gap, _) = panel_gap_and_pl(source_panel);
        let (target_gap, target_pl) = panel_gap_and_pl(target_panel);

        let old_source_keys = self.global_panel_keys(source_panel);
        let old_target_keys = self.global_panel_keys(target_panel);
        let Some(&dragged_key) = old_source_keys.get(source_index) else {
            return insert_idx;
        };

        let old_source_bounds = self.collect_panel_item_bounds(&old_source_keys);
        let old_target_bounds = self.collect_panel_item_bounds(&old_target_keys);
        let dragged_width = self
            .toolbar
            .item_bounds
            .get(&dragged_key)
            .and_then(|slot| *slot.borrow())
            .map_or(32.0, |b| f32::from(b.size.width));

        let mut next_source_keys = old_source_keys;
        let removed = next_source_keys.remove(source_index);
        let mut next_target_keys = old_target_keys;
        let clamped_idx = insert_idx.min(next_target_keys.len());
        next_target_keys.insert(clamped_idx, removed);

        let source_is_vertical = self
            .settings
            .panels
            .get(source_panel)
            .is_some_and(|p| p.edge.is_vertical());
        let target_is_vertical = self
            .settings
            .panels
            .get(target_panel)
            .is_some_and(|p| p.edge.is_vertical());

        if !source_is_vertical {
            self.update_panel_bounds_and_slides(
                &next_source_keys,
                &old_source_bounds,
                &old_source_bounds,
                source_gap,
                Some(dragged_key),
            );
        }

        if !target_is_vertical {
            let mut target_lookup_bounds = old_target_bounds.clone();
            if !target_lookup_bounds
                .iter()
                .any(|(k, _, _)| *k == dragged_key)
            {
                let seed_left = old_target_bounds
                    .iter()
                    .map(|(_, left, _)| *left)
                    .fold(f32::INFINITY, f32::min);
                let seed_x = if seed_left.is_finite() {
                    seed_left
                } else {
                    target_pl
                };
                target_lookup_bounds.push((dragged_key, seed_x, dragged_width));
            }
            self.update_panel_bounds_and_slides(
                &next_target_keys,
                &old_target_bounds,
                &target_lookup_bounds,
                target_gap,
                Some(dragged_key),
            );
        }

        self.toolbar.slide_last_step = None;
        *self.panel_items_mut(source_panel) =
            next_source_keys.into_iter().map(|k| k.item).collect();
        *self.panel_items_mut(target_panel) =
            next_target_keys.into_iter().map(|k| k.item).collect();
        clamped_idx
    }
}
