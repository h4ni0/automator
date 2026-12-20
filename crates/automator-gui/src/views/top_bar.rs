use crate::{
    state::{ActiveModal, AppState},
    theme,
};
use rune::{Cursor, Direction, El, ScrollSpec, col, el, icon, row, text};

pub fn top_bar(s: &AppState) -> El {
    let mut chips = row().gap(6.0).center_y().wrap();

    let active_models = s.active_models();
    if active_models.is_empty() {
        chips = chips.child(
            text("اختر النماذج للتشغيل")
                .font(theme::t_label())
                .color(theme::text_muted()),
        );
    } else {
        for m in active_models {
            let mid = m.id.clone();
            let chip = row()
                .key(format!("chip-{}", m.id))
                .h(30.0)
                .px(10.0)
                .gap(8.0)
                .center_y()
                .radius(theme::RADIUS_SM)
                .fill(theme::surface_2())
                .child(
                    text(m.display_name.clone())
                        .dir(Direction::Ltr)
                        .font(theme::t_label())
                        .color(theme::text_primary()),
                )
                .child(
                    el().key(format!("chip-rm-{}", m.id))
                        .size(18.0, 18.0)
                        .center()
                        .cursor(Cursor::Pointer)
                        .radius(3.0)
                        .hover(theme::surface_hover())
                        .on_press(move |s: &mut AppState| s.toggle_active_model(&mid))
                        .child(icon(&theme::ICON_CLOSE, 12.0).color(theme::text_muted())),
                );
            chips = chips.child(chip);
        }
    }

    // Solid brand `+` button
    let add_btn = el()
        .key("btn-add-model-chip")
        .size(30.0, 30.0)
        .center()
        .cursor(Cursor::Pointer)
        .radius(theme::RADIUS_SM)
        .fill(theme::brand())
        .hover(theme::brand_hover())
        .on_press(|s: &mut AppState| {
            s.model_picker_open = !s.model_picker_open;
        })
        .child(icon(&theme::ICON_PLUS, 15.0).color(theme::brand_fg()));

    let start_group = row().gap(8.0).center_y().child(chips).child(add_btn);

    let running_count = s.running_runs().len();
    let max_conc = s.settings.max_concurrency;
    let concurrency_text = text(format!("نشط {running_count}/{max_conc}"))
        .font(theme::t_caption())
        .color(theme::text_muted());

    let shortcuts_btn = row()
        .key("btn-shortcuts")
        .h(30.0)
        .px(10.0)
        .gap(6.0)
        .center_y()
        .cursor(Cursor::Pointer)
        .radius(theme::RADIUS_SM)
        .fill(theme::surface_1())
        .hover(theme::surface_2())
        .on_press(|s: &mut AppState| {
            s.model_picker_open = false;
            s.active_modal = ActiveModal::Shortcuts;
        })
        .child(text("اضغط").font(theme::t_caption()).color(theme::text_muted()))
        .child(
            el().px(6.0)
                .py(1.0)
                .radius(3.0)
                .fill(theme::surface_2())
                .child(text("؟").font(theme::t_caption()).color(theme::text_primary())),
        )
        .child(
            text("للاختصارات")
                .font(theme::t_caption())
                .color(theme::text_muted()),
        );

    let end_group = row()
        .gap(14.0)
        .center_y()
        .child(concurrency_text)
        .child(shortcuts_btn);

    col()
        .w_full()
        .gap(12.0)
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(start_group)
                .child(end_group),
        )
        .child(el().w_full().h(1.0).fill(theme::hairline()))
}

pub fn model_picker_overlay(s: &AppState) -> El {
    let mut panel = col()
        .key("model-picker-popover")
        .w(290.0)
        .max_h(420.0)
        .padding(10.0)
        .gap(8.0)
        .radius(theme::RADIUS_MD)
        .fill(theme::card())
        .border(1.0, theme::hairline());

    if !s.presets.is_empty() {
        panel = panel.child(
            text("المجموعات")
                .font(theme::t_caption())
                .color(theme::text_muted())
                .px(6.0),
        );
        let mut preset_col = col().gap(3.0);
        for preset in &s.presets {
            let pid = preset.id.clone();
            preset_col = preset_col.child(
                row()
                    .key(format!("pick-preset-{}", preset.id))
                    .w_full()
                    .px(8.0)
                    .py(6.0)
                    .justify_between()
                    .center_y()
                    .cursor(Cursor::Pointer)
                    .radius(theme::RADIUS_SM)
                    .hover(theme::surface_2())
                    .on_press(move |s: &mut AppState| s.apply_preset(&pid))
                    .child(
                        text(preset.name.clone())
                            .font(theme::t_label())
                            .color(theme::text_primary()),
                    )
                    .child(
                        text(format!("{} نماذج", preset.model_ids.len()))
                            .font(theme::t_caption())
                            .color(theme::text_muted()),
                    ),
            );
        }
        panel = panel
            .child(preset_col)
            .child(el().w_full().h(1.0).fill(theme::hairline()));
    }

    panel = panel.child(
        text("النماذج")
            .font(theme::t_caption())
            .color(theme::text_muted())
            .px(6.0),
    );

    let mut models_col = col().gap(3.0).scroll(ScrollSpec { stick_bottom: false });
    if s.models.is_empty() {
        models_col = models_col.child(
            el().px(8.0)
                .py(10.0)
                .cursor(Cursor::Pointer)
                .on_press(|s: &mut AppState| {
                    s.open_settings(crate::state::SettingsTab::Models);
                })
                .child(
                    text("لا توجد نماذج بعد — أضف نموذجاً من الإعدادات")
                        .font(theme::t_caption())
                        .color(theme::brand()),
                ),
        );
    } else {
        for m in &s.models {
            let mid = m.id.clone();
            let active = s.settings.active_model_ids.contains(&m.id);
            let check_box = el()
                .size(16.0, 16.0)
                .center()
                .radius(3.0)
                .fill(if active { theme::brand() } else { theme::surface_2() })
                .child(if active {
                    icon(&theme::ICON_CHECK, 11.0).color(theme::brand_fg())
                } else {
                    el()
                });
            models_col = models_col.child(
                row()
                    .key(format!("pick-model-{}", m.id))
                    .w_full()
                    .px(8.0)
                    .py(6.0)
                    .gap(8.0)
                    .justify_between()
                    .center_y()
                    .cursor(Cursor::Pointer)
                    .radius(theme::RADIUS_SM)
                    .hover(theme::surface_2())
                    .on_press(move |s: &mut AppState| s.toggle_active_model(&mid))
                    .child(
                        row()
                            .gap(8.0)
                            .center_y()
                            .child(check_box)
                            .child(
                                text(m.display_name.clone())
                                    .dir(Direction::Ltr)
                                    .font(theme::t_label())
                                    .color(theme::text_primary()),
                            ),
                    )
                    .child(
                        text(m.tool.as_str())
                            .dir(Direction::Ltr)
                            .font(theme::t_caption())
                            .color(theme::text_subtle()),
                    ),
            );
        }
    }

    panel = panel.child(models_col);

    // Click-outside transparent backdrop positioned under top bar
    el().key("model-picker-backdrop")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .on_press(|s: &mut AppState| s.model_picker_open = false)
        .child(
            el().pin(None, Some(62.0), Some(24.0), None)
                .on_press(|_: &mut AppState| {})
                .child(panel),
        )
}
