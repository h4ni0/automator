use crate::{
    state::{
        ActiveModal, AppState, SettingsTab, format_duration, live_elapsed_seconds, status_label_ar,
    },
    theme,
    views::icon_btn,
};
use automator_core::models::RunStatus;
use rune::{Cursor, Direction, El, ScrollSpec, col, el, icon, row, text};

pub fn main_board(s: &AppState) -> El {
    row()
        .key("main-board")
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .gap(20.0)
        .child(tests_column(s))
        .child(column_divider())
        .child(active_column(s))
        .child(column_divider())
        .child(results_column(s))
}

fn column_divider() -> El {
    el().w(1.0).h_full().fill(theme::column_divider())
}

// ---------- Column 1 (Right in RTL): الاختبارات ----------

fn tests_column(s: &AppState) -> El {
    let header = row()
        .w_full()
        .px(4.0)
        .justify_between()
        .center_y()
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(text("الاختبارات").font(theme::t_heading()).color(theme::text_primary()))
                .child(
                    text(s.tests.len().to_string())
                        .font(theme::t_caption())
                        .color(theme::text_muted()),
                ),
        )
        .child(
            row()
                .key("btn-new-test")
                .px(10.0)
                .py(5.0)
                .gap(5.0)
                .center_y()
                .cursor(Cursor::Pointer)
                .radius(theme::RADIUS_SM)
                .fill(theme::brand_soft())
                .hover(theme::brand_soft_hover())
                .on_press(|s: &mut AppState| s.open_test_editor(None))
                .child(icon(&theme::ICON_PLUS, 13.0).color(theme::brand()))
                .child(text("اختبار جديد").font(theme::t_label()).color(theme::brand())),
        );

    let mut list = col()
        .key("tests-list")
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .gap(4.0)
        .scroll(ScrollSpec { stick_bottom: false });

    if s.tests.is_empty() {
        list = list.child(empty_hint("لا توجد اختبارات بعد — أضف أول اختبار"));
    } else {
        for (idx, t) in s.tests.iter().enumerate() {
            let tid_edit = t.id.clone();
            let tid_play = t.id.clone();
            let tid_queue = t.id.clone();
            let is_selected = idx == s.selected_test_idx;
            let row_el = row()
                .key(format!("test-row-{}", t.id))
                .w_full()
                .px(10.0)
                .py(9.0)
                .gap(8.0)
                .justify_between()
                .center_y()
                .cursor(Cursor::Pointer)
                .radius(theme::RADIUS_SM)
                .fill(if is_selected {
                    theme::surface_2()
                } else {
                    theme::surface_1()
                })
                .hover(theme::surface_hover())
                .on_press(move |s: &mut AppState| {
                    s.selected_test_idx = idx;
                    s.open_test_editor(Some(&tid_edit));
                })
                .child(
                    text(t.display_name.clone())
                        .font(theme::t_body())
                        .color(theme::text_primary())
                        .grow(1.0)
                        .shrink(),
                )
                .child(
                    row()
                        .gap(4.0)
                        .center_y()
                        .child(
                            icon_btn(
                                format!("test-play-{}", t.id),
                                &theme::ICON_PLAY,
                                theme::brand(),
                                theme::brand_soft(),
                                theme::surface_hover(),
                                28.0,
                            )
                            .on_press(move |s: &mut AppState| s.run_test(&tid_play, true)),
                        )
                        .child(
                            icon_btn(
                                format!("test-queue-{}", t.id),
                                &theme::ICON_QUEUE_UP,
                                theme::text_muted(),
                                theme::surface_2(),
                                theme::surface_hover(),
                                28.0,
                            )
                            .on_press(move |s: &mut AppState| s.run_test(&tid_queue, false)),
                        ),
                );
            list = list.child(row_el);
        }
    }

    col()
        .key("col-tests")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .gap(12.0)
        .child(header)
        .child(list)
}

// ---------- Column 2 (Middle): جارٍ العمل عليها + التالي ----------

fn active_column(s: &AppState) -> El {
    let running = s.running_runs();
    let queued = s.queued_runs();

    let running_header = row()
        .w_full()
        .px(4.0)
        .gap(8.0)
        .center_y()
        .child(el().size(7.0, 7.0).radius(2.0).fill(theme::brand()))
        .child(
            text("جارٍ العمل عليها")
                .font(theme::t_heading())
                .color(theme::text_primary()),
        )
        .child(
            text(running.len().to_string())
                .font(theme::t_caption())
                .color(theme::text_muted()),
        );

    let mut running_list = col().key("running-list").w_full().gap(6.0);
    if running.is_empty() {
        running_list = running_list.child(empty_hint("لا توجد اختبارات قيد التنفيذ حالياً"));
    } else {
        for r in running {
            let rid_open = r.id.clone();
            let rid_stop = r.id.clone();
            let elapsed = format_duration(live_elapsed_seconds(r));
            let item = row()
                .key(format!("run-active-{}", r.id))
                .w_full()
                .px(10.0)
                .py(9.0)
                .gap(8.0)
                .justify_between()
                .center_y()
                .cursor(Cursor::Pointer)
                .radius(theme::RADIUS_SM)
                .fill(theme::surface_1())
                .hover(theme::surface_2())
                .on_press(move |s: &mut AppState| {
                    s.active_modal = ActiveModal::RunDetails {
                        run_id: rid_open.clone(),
                        confirm_delete: false,
                    };
                })
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .gap(3.0)
                        .child(
                            text(r.test_display_name.clone())
                                .font(theme::t_body())
                                .color(theme::text_primary()),
                        )
                        .child(
                            row()
                                .gap(8.0)
                                .center_y()
                                .child(model_badge(&r.model_display_name))
                                .child(
                                    text(elapsed)
                                        .font(theme::t_caption())
                                        .color(theme::text_muted()),
                                ),
                        ),
                )
                .child(
                    icon_btn(
                        format!("run-stop-{}", r.id),
                        &theme::ICON_PAUSE,
                        theme::warning(),
                        theme::warning_soft(),
                        theme::surface_hover(),
                        28.0,
                    )
                    .on_press(move |s: &mut AppState| s.stop_run(&rid_stop)),
                );
            running_list = running_list.child(item);
        }
    }

    // Borderless tonal Next / Queue container (zero hard borders)
    let queued_header = row()
        .w_full()
        .px(4.0)
        .gap(8.0)
        .center_y()
        .child(
            text("التالي")
                .font(theme::t_section())
                .color(theme::text_muted()),
        )
        .child(
            text(queued.len().to_string())
                .font(theme::t_caption())
                .color(theme::text_subtle()),
        );

    let mut queued_list = col()
        .key("queued-list")
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .gap(4.0)
        .scroll(ScrollSpec { stick_bottom: false });
    if queued.is_empty() {
        queued_list = queued_list.child(empty_hint("قائمة الانتظار فارغة"));
    } else {
        for r in queued {
            let rid_rm = r.id.clone();
            let item = row()
                .key(format!("run-queued-{}", r.id))
                .w_full()
                .px(10.0)
                .py(8.0)
                .gap(8.0)
                .justify_between()
                .center_y()
                .radius(theme::RADIUS_SM)
                .fill(theme::surface_2())
                .child(
                    row()
                        .gap(8.0)
                        .center_y()
                        .grow(1.0)
                        .shrink()
                        .child(
                            text(r.test_display_name.clone())
                                .font(theme::t_label())
                                .color(theme::text_primary())
                                .grow(1.0)
                                .shrink(),
                        )
                        .child(model_badge(&r.model_display_name)),
                )
                .child(
                    icon_btn(
                        format!("run-dequeue-{}", r.id),
                        &theme::ICON_CLOSE,
                        theme::text_muted(),
                        theme::surface_1(),
                        theme::surface_hover(),
                        24.0,
                    )
                    .on_press(move |s: &mut AppState| s.remove_queued(&rid_rm)),
                );
            queued_list = queued_list.child(item);
        }
    }

    let queued_box = col()
        .key("section-queued")
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .padding(12.0)
        .gap(10.0)
        .radius(theme::RADIUS_MD)
        .fill(theme::surface_1())
        .child(queued_header)
        .child(queued_list);

    col()
        .key("col-active")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .gap(20.0)
        .child(col().w_full().gap(10.0).child(running_header).child(running_list))
        .child(queued_box)
}

// ---------- Column 3 (Left in RTL): انتهت + تحتاج متابعة + الإعدادات ----------

fn results_column(s: &AppState) -> El {
    let done = s.done_runs();
    let attention = s.attention_runs();

    let done_header = row()
        .w_full()
        .px(4.0)
        .gap(8.0)
        .center_y()
        .child(text("انتهت").font(theme::t_heading()).color(theme::text_primary()))
        .child(
            text(done.len().to_string())
                .font(theme::t_caption())
                .color(theme::text_muted()),
        );

    let mut done_list = col()
        .key("done-list")
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .gap(4.0)
        .scroll(ScrollSpec { stick_bottom: false });

    if done.is_empty() {
        done_list = done_list.child(empty_hint("لم تكتمل اختبارات بعد"));
    } else {
        for r in done {
            let rid_open = r.id.clone();
            let rid_kitty = r.id.clone();
            let item = row()
                .key(format!("run-done-{}", r.id))
                .w_full()
                .px(10.0)
                .py(9.0)
                .gap(8.0)
                .justify_between()
                .center_y()
                .cursor(Cursor::Pointer)
                .radius(theme::RADIUS_SM)
                .fill(theme::surface_1())
                .hover(theme::surface_2())
                .on_press(move |s: &mut AppState| {
                    s.active_modal = ActiveModal::RunDetails {
                        run_id: rid_open.clone(),
                        confirm_delete: false,
                    };
                })
                .child(
                    row()
                        .gap(8.0)
                        .center_y()
                        .grow(1.0)
                        .shrink()
                        .child(
                            text(r.test_display_name.clone())
                                .font(theme::t_body())
                                .color(theme::text_primary())
                                .grow(1.0)
                                .shrink(),
                        )
                        .child(model_badge(&r.model_display_name)),
                )
                .child(
                    icon_btn(
                        format!("run-kitty-{}", r.id),
                        &theme::ICON_KITTY,
                        theme::text_muted(),
                        theme::surface_2(),
                        theme::surface_hover(),
                        28.0,
                    )
                    .on_press(move |s: &mut AppState| s.open_in_kitty(&rid_kitty)),
                );
            done_list = done_list.child(item);
        }
    }

    let mut col_el = col()
        .key("col-results")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .gap(16.0)
        .child(
            col()
                .w_full()
                .grow(1.0)
                .shrink()
                .min_h(0.0)
                .gap(10.0)
                .child(done_header)
                .child(done_list),
        );

    // Stopped / Failed / Interrupted section (auto-hidden when empty)
    if !attention.is_empty() {
        let att_header = row()
            .w_full()
            .px(4.0)
            .gap(8.0)
            .center_y()
            .child(el().size(7.0, 7.0).radius(2.0).fill(theme::warning()))
            .child(
                text("تحتاج متابعة")
                    .font(theme::t_section())
                    .color(theme::text_muted()),
            )
            .child(
                text(attention.len().to_string())
                    .font(theme::t_caption())
                    .color(theme::text_subtle()),
            );

        let mut att_list = col()
            .key("attention-list")
            .w_full()
            .max_h(210.0)
            .gap(4.0)
            .scroll(ScrollSpec { stick_bottom: false });

        for r in attention {
            let rid_open = r.id.clone();
            let rid_cont = r.id.clone();
            let status_color = match r.status {
                RunStatus::Failed => theme::danger(),
                _ => theme::warning(),
            };
            let item = row()
                .key(format!("run-att-{}", r.id))
                .w_full()
                .px(10.0)
                .py(8.0)
                .gap(8.0)
                .justify_between()
                .center_y()
                .cursor(Cursor::Pointer)
                .radius(theme::RADIUS_SM)
                .fill(theme::surface_2())
                .hover(theme::surface_hover())
                .on_press(move |s: &mut AppState| {
                    s.active_modal = ActiveModal::RunDetails {
                        run_id: rid_open.clone(),
                        confirm_delete: false,
                    };
                })
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .gap(2.0)
                        .child(
                            text(r.test_display_name.clone())
                                .font(theme::t_label())
                                .color(theme::text_primary()),
                        )
                        .child(
                            row()
                                .gap(6.0)
                                .center_y()
                                .child(model_badge(&r.model_display_name))
                                .child(
                                    text(status_label_ar(r.status))
                                        .font(theme::t_caption())
                                        .color(status_color),
                                ),
                        ),
                )
                .child(
                    row()
                        .key(format!("run-continue-{}", r.id))
                        .px(9.0)
                        .py(5.0)
                        .gap(4.0)
                        .center_y()
                        .cursor(Cursor::Pointer)
                        .radius(theme::RADIUS_SM)
                        .fill(theme::brand_soft())
                        .hover(theme::brand_soft_hover())
                        .on_press(move |s: &mut AppState| s.continue_run(&rid_cont))
                        .child(icon(&theme::ICON_PLAY, 11.0).color(theme::brand()))
                        .child(text("متابعة").font(theme::t_caption()).color(theme::brand())),
                );
            att_list = att_list.child(item);
        }

        col_el = col_el.child(
            col()
                .key("section-attention")
                .w_full()
                .padding(12.0)
                .gap(10.0)
                .radius(theme::RADIUS_MD)
                .fill(theme::surface_1())
                .child(att_header)
                .child(att_list),
        );
    }

    // Bottom-left Settings trigger
    let settings_footer = row().w_full().justify_end().child(
        row()
            .key("btn-settings")
            .px(12.0)
            .py(8.0)
            .gap(7.0)
            .center_y()
            .cursor(Cursor::Pointer)
            .radius(theme::RADIUS_SM)
            .fill(theme::surface_1())
            .hover(theme::surface_2())
            .on_press(|s: &mut AppState| s.open_settings(SettingsTab::General))
            .child(icon(&theme::ICON_SETTINGS, 15.0).color(theme::text_muted()))
            .child(text("الإعدادات").font(theme::t_label()).color(theme::text_muted())),
    );

    col_el.child(settings_footer)
}

fn model_badge(name: &str) -> El {
    el().px(6.0)
        .py(2.0)
        .radius(3.0)
        .fill(theme::surface_2())
        .child(
            text(name.to_string())
                .dir(Direction::Ltr)
                .font(theme::t_caption())
                .color(theme::text_muted()),
        )
}

fn empty_hint(msg: &str) -> El {
    el().w_full()
        .py(18.0)
        .px(8.0)
        .child(text(msg).font(theme::t_caption()).color(theme::text_subtle()))
}
