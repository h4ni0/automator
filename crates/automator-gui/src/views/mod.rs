pub mod board;
pub mod modals;
pub mod top_bar;

use crate::{
    state::{ActiveModal, AppState},
    theme,
};
use rune::{Cursor, Cx, Direction, El, Key, KeyEvent, Tx, col, el, row, text};

pub fn root_view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    cx.zoom(s.settings.ui_zoom);

    let mut shell = col()
        .key("automator-root")
        .dir(Direction::Rtl)
        .w_full()
        .h_full()
        .fill(theme::bg())
        .px(24.0)
        .py(18.0)
        .gap(16.0)
        .child(top_bar::top_bar(s))
        .child(board::main_board(s));

    // Model / Preset picker dropdown overlay
    if s.model_picker_open {
        shell = shell.child(top_bar::model_picker_overlay(s));
    }

    // Active modal overlay
    if !matches!(s.active_modal, ActiveModal::None) {
        shell = shell.child(modals::active_modal_overlay(s));
    }

    // Minimal brand toast
    if let Some(msg) = &s.toast {
        shell = shell.child(
            el().key("toast-wrap")
                .pin(Some(24.0), None, None, Some(18.0))
                .child(
                    row()
                        .px(14.0)
                        .py(8.0)
                        .gap(10.0)
                        .center_y()
                        .cursor(Cursor::Pointer)
                        .radius(theme::RADIUS_SM)
                        .fill(theme::brand())
                        .on_press(|s: &mut AppState| s.toast = None)
                        .child(text(msg.clone()).font(theme::t_label()).color(theme::brand_fg())),
                ),
        );
    }

    shell
}

pub fn handle_global_key(s: &mut AppState, ev: &KeyEvent, _tx: &mut Tx) -> bool {
    // Global zoom shortcuts work everywhere (even inside modals)
    let is_cmd = ev.mods.cmd || ev.mods.ctrl;
    match &ev.key {
        Key::Command('+') | Key::Command('=') => {
            s.zoom_in();
            return true;
        }
        Key::Command('-') | Key::Command('_') => {
            s.zoom_out();
            return true;
        }
        Key::Command('0') => {
            s.zoom_reset();
            return true;
        }
        Key::Text(c) if is_cmd && (c == "+" || c == "=") => {
            s.zoom_in();
            return true;
        }
        Key::Text(c) if is_cmd && (c == "-" || c == "_") => {
            s.zoom_out();
            return true;
        }
        Key::Text(c) if is_cmd && c == "0" => {
            s.zoom_reset();
            return true;
        }
        _ => {}
    }

    if ev.key == Key::Escape {
        if !matches!(s.active_modal, ActiveModal::None) {
            s.active_modal = ActiveModal::None;
            return true;
        }
        if s.model_picker_open {
            s.model_picker_open = false;
            return true;
        }
        if s.toast.is_some() {
            s.toast = None;
            return true;
        }
        return false;
    }

    // Don't hijack navigation/letter keys while a modal with text inputs is open
    if !matches!(s.active_modal, ActiveModal::None) {
        return false;
    }

    match &ev.key {
        Key::Down => {
            if !s.tests.is_empty() {
                s.selected_test_idx = (s.selected_test_idx + 1).min(s.tests.len() - 1);
            }
            true
        }
        Key::Up => {
            s.selected_test_idx = s.selected_test_idx.saturating_sub(1);
            true
        }
        Key::Enter => {
            if let Some(t) = s.tests.get(s.selected_test_idx).cloned() {
                s.open_test_editor(Some(&t.id));
                true
            } else {
                false
            }
        }
        Key::Text(c) if c == "j" || c == "J" => {
            if !s.tests.is_empty() {
                s.selected_test_idx = (s.selected_test_idx + 1).min(s.tests.len() - 1);
            }
            true
        }
        Key::Text(c) if c == "k" || c == "K" => {
            s.selected_test_idx = s.selected_test_idx.saturating_sub(1);
            true
        }
        Key::Text(c) if c == "?" || c == "؟" => {
            s.model_picker_open = false;
            s.active_modal = ActiveModal::Shortcuts;
            true
        }
        Key::Text(c) if c == "n" || c == "N" || c == "ى" => {
            s.open_test_editor(None);
            true
        }
        Key::Text(c) if c == "m" || c == "M" || c == "ة" => {
            s.model_picker_open = !s.model_picker_open;
            true
        }
        Key::Text(c) if c == "," || c == "و" => {
            s.open_settings(crate::state::SettingsTab::General);
            true
        }
        _ => false,
    }
}

pub fn icon_btn(
    key: impl Into<String>,
    ic: &'static rune::Icon,
    fg: rune::Color,
    bg: rune::Color,
    hover_bg: rune::Color,
    size: f32,
) -> El {
    el().key(key.into())
        .size(size, size)
        .center()
        .cursor(Cursor::Pointer)
        .radius(theme::RADIUS_SM)
        .fill(bg)
        .hover(hover_bg)
        .child(rune::icon(ic, 14.0).color(fg))
}

pub fn text_btn(
    key: impl Into<String>,
    label: impl Into<String>,
    fg: rune::Color,
    bg: rune::Color,
    hover_bg: rune::Color,
) -> El {
    el().key(key.into())
        .px(12.0)
        .py(7.0)
        .center()
        .cursor(Cursor::Pointer)
        .radius(theme::RADIUS_SM)
        .fill(bg)
        .hover(hover_bg)
        .child(text(label.into()).font(theme::t_label()).color(fg))
}
