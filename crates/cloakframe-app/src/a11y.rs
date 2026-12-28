//! Roles the app's lists need. `egui_extras::Table` gives no table, row or cell roles
//! (egui #8700), so every list is a container with the list role and rows with the item role,
//! named so a screen reader can tell them apart.

use eframe::egui::{self, accesskit::Role};

/// A painted slider still needs a range, adjustable actions and an arrow-key
/// focus lock. Pointer input stays with the canvas that knows its geometry.
pub(crate) fn horizontal_slider(
    ui: &egui::Ui,
    response: &egui::Response,
    label: &str,
    value: u64,
    range: std::ops::RangeInclusive<u64>,
) -> Option<u64> {
    use egui::accesskit::{Action, ActionData};
    let (min, max) = (*range.start(), *range.end());
    let enabled = response.enabled() && ui.memory(|m| m.allows_interaction(ui.layer_id()));
    let focused = response.has_focus() && enabled;
    if focused {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                response.id,
                egui::EventFilter {
                    horizontal_arrows: true,
                    ..Default::default()
                },
            );
        });
    }
    let next = if enabled {
        ui.input(|input| {
            if let Some(target) = input
                .accesskit_action_requests(response.id, Action::SetValue)
                .filter_map(|request| match request.data {
                    Some(ActionData::NumericValue(v)) if v.is_finite() => Some(v.round() as u64),
                    _ => None,
                })
                .last()
            {
                return target.clamp(min, max);
            }
            if focused {
                if input.key_pressed(egui::Key::Home) {
                    return min;
                }
                if input.key_pressed(egui::Key::End) {
                    return max;
                }
            }
            let steps = |action, key| {
                input.num_accesskit_action_requests(response.id, action) as i64
                    + if focused {
                        input.num_presses(key) as i64
                    } else {
                        0
                    }
            };
            let delta = steps(Action::Increment, egui::Key::ArrowRight)
                - steps(Action::Decrement, egui::Key::ArrowLeft);
            value.saturating_add_signed(delta).clamp(min, max)
        })
    } else {
        value
    };
    response.widget_info(|| egui::WidgetInfo::slider(enabled, next as f64, label));
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_min_numeric_value(min as f64);
        node.set_max_numeric_value(max as f64);
        node.set_numeric_value_step(1.);
        if enabled {
            node.add_action(Action::SetValue);
            if next < max {
                node.add_action(Action::Increment);
            }
            if next > min {
                node.add_action(Action::Decrement);
            }
        }
    });
    (next != value).then_some(next)
}

/// Gives the container being built its role and name. Its node has to exist before the widgets
/// inside it, which take the nearest node above them as their parent.
fn mark(ui: &egui::Ui, role: Role, label: &str) {
    ui.ctx().accesskit_node_builder(ui.unique_id(), |node| {
        node.set_role(role);
        node.set_label(label);
    });
}

/// Makes the container being built a list's row, for rows another container lays out, such as
/// a group's frame.
pub fn mark_item(ui: &egui::Ui, label: &str) {
    mark(ui, Role::ListItem, label);
}

pub fn list<R>(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.scope(|ui| {
        mark(ui, Role::List, label);
        add(ui)
    })
    .inner
}

/// A list's row, laid out left to right.
pub fn item<R>(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.horizontal(|ui| {
        mark(ui, Role::ListItem, label);
        add(ui)
    })
    .inner
}

/// A list's row laid out top to bottom, such as a thumbnail over its name.
pub fn item_vertical<R>(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.vertical(|ui| {
        mark(ui, Role::ListItem, label);
        add(ui)
    })
    .inner
}
