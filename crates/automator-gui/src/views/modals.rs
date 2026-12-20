use crate::{
    log_format,
    state::{
        ActiveModal, AppState, EnvironmentForm, ModelForm, PresetForm, SettingsModalState,
        SettingsTab, TestEditorForm, format_duration, live_elapsed_seconds, status_label_ar,
    },
    theme,
    views::text_btn,
};
use automator_core::models::{RunStatus, Tool};
use rune::{Cursor, Direction, El, ScrollSpec, TextEdit, col, el, icon, row, text, text_input};
use rune_kit::{Kit, Markdown};

pub fn active_modal_overlay(s: &AppState) -> El {
    let is_compact = matches!(s.active_modal, ActiveModal::Shortcuts);
    let dialog = match &s.active_modal {
        ActiveModal::None => return el(),
        ActiveModal::TestEditor(form) => test_editor_modal(s, form),
        ActiveModal::RunDetails {
            run_id,
            confirm_delete,
        } => run_details_modal(s, run_id, *confirm_delete),
        ActiveModal::Settings(st) => settings_modal(s, st),
        ActiveModal::Shortcuts => shortcuts_modal(),
    };

    let backdrop = el()
        .key("modal-backdrop")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .fill(theme::backdrop())
        .on_press(|s: &mut AppState| s.active_modal = ActiveModal::None);

    if is_compact {
        backdrop
            .center()
            .child(el().on_press(|_: &mut AppState| {}).child(dialog))
    } else {
        // Large responsive modals occupying ~90% of the viewport
        backdrop.child(
            el().pin(Some(42.0), Some(28.0), Some(42.0), Some(28.0))
                .on_press(|_: &mut AppState| {})
                .child(dialog),
        )
    }
}

fn modal_header(title: &str) -> El {
    col()
        .w_full()
        .child(
            row()
                .w_full()
                .px(22.0)
                .py(14.0)
                .justify_between()
                .center_y()
                .child(text(title).font(theme::t_title()).color(theme::text_primary()))
                .child(
                    el().key("modal-esc")
                        .px(9.0)
                        .py(4.0)
                        .cursor(Cursor::Pointer)
                        .radius(theme::RADIUS_SM)
                        .fill(theme::surface_1())
                        .hover(theme::surface_2())
                        .on_press(|s: &mut AppState| s.active_modal = ActiveModal::None)
                        .child(
                            text("Esc")
                                .dir(Direction::Ltr)
                                .font(theme::t_caption())
                                .color(theme::text_muted()),
                        ),
                ),
        )
        .child(el().w_full().h(1.0).fill(theme::hairline()))
}

fn field_label(label: &str) -> El {
    text(label)
        .font(theme::t_caption())
        .color(theme::text_muted())
}

fn styled_input(
    key: &str,
    edit: &TextEdit,
    placeholder: &str,
    ltr: bool,
    multiline_h: Option<f32>,
) -> El {
    let style = if ltr { theme::t_mono() } else { theme::t_body() };
    let mut ti = text_input(edit, style)
        .key(key)
        .label(placeholder)
        .placeholder(placeholder, theme::text_subtle())
        .color(theme::text_primary())
        .w_full()
        .px(10.0)
        .py(8.0)
        .radius(theme::RADIUS_SM)
        .fill(theme::surface_1());
    if ltr {
        ti = ti.dir(Direction::Ltr);
    }
    if let Some(h) = multiline_h {
        ti = ti.min_h(h);
    } else {
        ti = ti.single_line().h(36.0);
    }
    ti
}

// ---------- 1. Test Customization Modal (صفحة تخصيص الاختبار) ----------

fn test_editor_modal(s: &AppState, form: &TestEditorForm) -> El {
    let title = if form.editing_id.is_some() {
        "صفحة تخصيص الاختبار"
    } else {
        "اختبار جديد"
    };

    let name_in = styled_input(
        "field-test-name",
        &form.name,
        "مثال: اختبار الويب (5 تصاميم)",
        false,
        None,
    )
    .on_edit(|s: &mut AppState| match &mut s.active_modal {
        ActiveModal::TestEditor(f) => &mut f.name,
        _ => unreachable!(),
    });

    let slug_in = styled_input(
        "field-test-slug",
        &form.slug,
        "web-5-designs",
        true,
        None,
    )
    .on_edit(|s: &mut AppState| match &mut s.active_modal {
        ActiveModal::TestEditor(f) => &mut f.slug,
        _ => unreachable!(),
    });

    // Environment picker chips
    let mut env_row = row().gap(6.0).wrap();
    for env in &s.environments {
        let eid = env.id.clone();
        let selected = form.environment_id.as_deref() == Some(env.id.as_str());
        env_row = env_row.child(
            el().key(format!("pick-env-{}", env.id))
                .px(11.0)
                .py(6.0)
                .cursor(Cursor::Pointer)
                .radius(theme::RADIUS_SM)
                .fill(if selected {
                    theme::brand()
                } else {
                    theme::surface_1()
                })
                .hover(if selected {
                    theme::brand_hover()
                } else {
                    theme::surface_2()
                })
                .on_press(move |s: &mut AppState| {
                    if let ActiveModal::TestEditor(f) = &mut s.active_modal {
                        f.environment_id = Some(eid.clone());
                    }
                })
                .child(text(env.name.clone()).font(theme::t_label()).color(
                    if selected {
                        theme::brand_fg()
                    } else {
                        theme::text_primary()
                    },
                )),
        );
    }

    let prompt_in = styled_input(
        "field-test-prompt",
        &form.prompt,
        "اكتب الموجّه الذي سيُرسل لجميع النماذج…",
        false,
        Some(240.0),
    )
    .on_edit(|s: &mut AppState| match &mut s.active_modal {
        ActiveModal::TestEditor(f) => &mut f.prompt,
        _ => unreachable!(),
    });

    let pre_in = styled_input(
        "field-test-pre",
        &form.pre_steps,
        "أمر واحد في كل سطر (اختياري)",
        true,
        Some(74.0),
    )
    .on_edit(|s: &mut AppState| match &mut s.active_modal {
        ActiveModal::TestEditor(f) => &mut f.pre_steps,
        _ => unreachable!(),
    });

    let post_in = styled_input(
        "field-test-post",
        &form.post_steps,
        "أمر واحد في كل سطر (اختياري)",
        true,
        Some(74.0),
    )
    .on_edit(|s: &mut AppState| match &mut s.active_modal {
        ActiveModal::TestEditor(f) => &mut f.post_steps,
        _ => unreachable!(),
    });

    let body = col()
        .w_full()
        .padding(22.0)
        .gap(16.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .child(
            row()
                .w_full()
                .gap(14.0)
                .child(
                    col()
                        .grow(1.0)
                        .gap(5.0)
                        .child(field_label("اسم الاختبار"))
                        .child(name_in),
                )
                .child(
                    col()
                        .grow(1.0)
                        .gap(5.0)
                        .child(field_label("معرّف المجلد (test-id)"))
                        .child(slug_in),
                ),
        )
        .child(
            col()
                .w_full()
                .gap(6.0)
                .child(field_label("البيئة"))
                .child(env_row),
        )
        .child(
            col()
                .w_full()
                .gap(5.0)
                .child(field_label("الموجّه"))
                .child(prompt_in),
        )
        .child(
            row()
                .w_full()
                .gap(14.0)
                .child(
                    col()
                        .grow(1.0)
                        .gap(5.0)
                        .child(field_label("أوامر قبل التنفيذ"))
                        .child(pre_in),
                )
                .child(
                    col()
                        .grow(1.0)
                        .gap(5.0)
                        .child(field_label("أوامر بعد التنفيذ"))
                        .child(post_in),
                ),
        );

    let mut footer_left = row().gap(8.0);
    if form.editing_id.is_some() {
        footer_left = footer_left.child(
            text_btn(
                "btn-delete-test",
                "حذف الاختبار",
                theme::danger(),
                theme::danger_soft(),
                theme::surface_hover(),
            )
            .on_press(|s: &mut AppState| s.delete_editing_test()),
        );
    }

    let footer = row()
        .w_full()
        .px(22.0)
        .py(13.0)
        .justify_between()
        .center_y()
        .fill(theme::surface_1())
        .child(footer_left)
        .child(
            row()
                .gap(8.0)
                .child(
                    text_btn(
                        "btn-cancel-test",
                        "إلغاء",
                        theme::text_muted(),
                        theme::surface_2(),
                        theme::surface_hover(),
                    )
                    .on_press(|s: &mut AppState| s.active_modal = ActiveModal::None),
                )
                .child(
                    text_btn(
                        "btn-save-test",
                        "حفظ",
                        theme::brand_fg(),
                        theme::brand(),
                        theme::brand_hover(),
                    )
                    .on_press(|s: &mut AppState| s.save_test_editor()),
                ),
        );

    col()
        .key("modal-test-editor")
        .w_full()
        .h_full()
        .radius(theme::RADIUS_LG)
        .fill(theme::card())
        .border(1.0, theme::hairline())
        .child(modal_header(title))
        .child(body.grow(1.0).shrink().min_h(0.0))
        .child(footer)
}

// ---------- 2. Run Details Modal (معلومات الاختبار) ----------

fn run_details_modal(s: &AppState, run_id: &str, confirm_delete: bool) -> El {
    let Some(run) = s.runs.iter().find(|r| r.id == run_id) else {
        return col()
            .w_full()
            .h_full()
            .radius(theme::RADIUS_LG)
            .fill(theme::card())
            .border(1.0, theme::hairline())
            .child(modal_header("معلومات الاختبار"))
            .child(
                el().padding(22.0).child(
                    text("لم يتم العثور على هذا التشغيل.")
                        .font(theme::t_body())
                        .color(theme::text_muted()),
                ),
            );
    };

    let (badge_bg, badge_fg) = match run.status {
        RunStatus::Done => (theme::success_soft(), theme::success()),
        RunStatus::Running => (theme::brand_soft(), theme::brand()),
        RunStatus::Failed => (theme::danger_soft(), theme::danger()),
        _ => (theme::warning_soft(), theme::warning()),
    };

    let duration_str = if run.status == RunStatus::Running {
        format_duration(live_elapsed_seconds(run))
    } else {
        run.duration_seconds
            .map(format_duration)
            .unwrap_or_else(|| "—".into())
    };

    let cost_str = run
        .cost_usd
        .map(|c| format!("${c:.4}"))
        .unwrap_or_else(|| "—".into());

    let fmt_opt = |v: Option<u64>| v.map(format_number).unwrap_or_else(|| "—".into());

    let stats_row_1 = row()
        .w_full()
        .gap(8.0)
        .child(stat_tile("الحالة", status_label_ar(run.status), badge_fg, badge_bg, false))
        .child(stat_tile(
            "المدة",
            &duration_str,
            theme::text_primary(),
            theme::surface_1(),
            false,
        ))
        .child(stat_tile(
            "التكلفة",
            &cost_str,
            theme::brand(),
            theme::surface_1(),
            true,
        ))
        .child(stat_tile(
            "إجمالي الرموز",
            &fmt_opt(run.total_tokens),
            theme::text_primary(),
            theme::surface_1(),
            true,
        ));

    let stats_row_2 = row()
        .w_full()
        .gap(8.0)
        .child(stat_tile(
            "إدخال",
            &fmt_opt(run.input_tokens),
            theme::text_muted(),
            theme::surface_1(),
            true,
        ))
        .child(stat_tile(
            "قراءة الكاش",
            &fmt_opt(run.cache_read_tokens),
            theme::text_muted(),
            theme::surface_1(),
            true,
        ))
        .child(stat_tile(
            "إخراج",
            &fmt_opt(run.output_tokens),
            theme::text_muted(),
            theme::surface_1(),
            true,
        ))
        .child(stat_tile(
            "تفكير",
            &fmt_opt(run.reasoning_tokens),
            theme::text_muted(),
            theme::surface_1(),
            true,
        ));

    // Rich Markdown + ANSI-cleaned + stream-json decoded log viewer
    let raw_log = s.read_run_log(run);
    let md_log = log_format::format_log_as_markdown(&raw_log);
    let mut kit = Kit::neutral(true);
    kit.c.bg_accent = theme::brand();
    kit.c.text_accent = theme::brand();
    kit.c.border_focus = theme::brand();
    kit.c.text_base = theme::text_primary();
    kit.c.text_muted = theme::text_muted();
    kit.c.layer_01 = theme::surface_1();
    kit.c.layer_02 = theme::surface_2();
    kit.c.layer_03 = theme::surface_hover();

    let rendered_md = Markdown::new(&md_log).build(&kit);

    let log_box = col()
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(260.0)
        .padding(16.0)
        .radius(theme::RADIUS_MD)
        .fill(theme::bg())
        .border(1.0, theme::hairline())
        .scroll(ScrollSpec { stick_bottom: run.status == RunStatus::Running })
        .child(
            el().dir(Direction::Ltr)
                .w_full()
                .child(rendered_md),
        );

    let mut body = col()
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .padding(22.0)
        .gap(12.0)
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(
                    text(run.test_display_name.clone())
                        .font(theme::t_heading())
                        .color(theme::text_primary()),
                )
                .child(
                    row()
                        .gap(8.0)
                        .center_y()
                        .child(
                            text(run.model_display_name.clone())
                                .dir(Direction::Ltr)
                                .font(theme::t_label())
                                .color(theme::text_primary()),
                        )
                        .child(
                            el().px(7.0)
                                .py(2.0)
                                .radius(3.0)
                                .fill(theme::surface_2())
                                .child(
                                    text(run.tool.as_str())
                                        .dir(Direction::Ltr)
                                        .font(theme::t_caption())
                                        .color(theme::brand()),
                                ),
                        ),
                ),
        )
        .child(stats_row_1)
        .child(stats_row_2)
        .child(
            row()
                .w_full()
                .padding(10.0)
                .gap(20.0)
                .wrap()
                .radius(theme::RADIUS_SM)
                .fill(theme::surface_1())
                .child(
                    row()
                        .gap(6.0)
                        .child(field_label("المسار:"))
                        .child(
                            text(if run.project_dir.is_empty() {
                                "—"
                            } else {
                                &run.project_dir
                            })
                            .dir(Direction::Ltr)
                            .font(theme::t_mono())
                            .color(theme::text_primary()),
                        ),
                )
                .child(
                    row()
                        .gap(6.0)
                        .child(field_label("معرّف الجلسة:"))
                        .child(
                            text(run.native_session_id.as_deref().unwrap_or("—"))
                                .dir(Direction::Ltr)
                                .font(theme::t_mono())
                                .color(theme::text_muted()),
                        ),
                ),
        );

    if let Some(err) = &run.error {
        body = body.child(
            el().w_full()
                .padding(10.0)
                .radius(theme::RADIUS_SM)
                .fill(theme::danger_soft())
                .child(text(err.clone()).font(theme::t_label()).color(theme::danger())),
        );
    }

    body = body
        .child(field_label("سجل التنفيذ"))
        .child(log_box);

    // Action bar
    let rid1 = run.id.clone();
    let rid2 = run.id.clone();
    let rid3 = run.id.clone();
    let rid4 = run.id.clone();
    let rid5 = run.id.clone();

    let mut primary_actions = row().gap(8.0).wrap();
    primary_actions = primary_actions.child(
        row()
            .key("btn-run-kitty")
            .px(12.0)
            .py(7.0)
            .gap(6.0)
            .center_y()
            .cursor(Cursor::Pointer)
            .radius(theme::RADIUS_SM)
            .fill(theme::surface_2())
            .hover(theme::surface_hover())
            .on_press(move |s: &mut AppState| s.open_in_kitty(&rid1))
            .child(icon(&theme::ICON_KITTY, 13.0).color(theme::brand()))
            .child(
                text("فتح في Kitty")
                    .font(theme::t_label())
                    .color(theme::text_primary()),
            ),
    );

    if run.native_session_id.is_some() {
        primary_actions = primary_actions.child(
            text_btn(
                "btn-run-reopen",
                "فتح الجلسة الأصلية",
                theme::text_primary(),
                theme::surface_2(),
                theme::surface_hover(),
            )
            .on_press(move |s: &mut AppState| s.reopen_native_session(&rid2)),
        );
    }

    if run.status.needs_attention() {
        primary_actions = primary_actions.child(
            text_btn(
                "btn-run-continue",
                "متابعة الجلسة",
                theme::brand_fg(),
                theme::brand(),
                theme::brand_hover(),
            )
            .on_press(move |s: &mut AppState| {
                s.active_modal = ActiveModal::None;
                s.continue_run(&rid3);
            }),
        );
    }

    if run.status != RunStatus::Running {
        primary_actions = primary_actions.child(
            text_btn(
                "btn-run-retry",
                "إعادة المحاولة",
                theme::text_primary(),
                theme::surface_2(),
                theme::surface_hover(),
            )
            .on_press(move |s: &mut AppState| s.retry_run(&rid4)),
        );
    }

    let delete_btn = if run.status == RunStatus::Running {
        el()
    } else if confirm_delete {
        text_btn(
            "btn-run-delete-confirm",
            "تأكيد الحذف النهائي",
            rune::Color::WHITE,
            theme::danger(),
            theme::danger_soft(),
        )
        .on_press(move |s: &mut AppState| s.delete_run(&rid5))
    } else {
        text_btn(
            "btn-run-delete",
            "حذف",
            theme::danger(),
            theme::danger_soft(),
            theme::surface_hover(),
        )
        .on_press(move |s: &mut AppState| {
            if let ActiveModal::RunDetails { confirm_delete, .. } = &mut s.active_modal {
                *confirm_delete = true;
            }
        })
    };

    let footer = row()
        .w_full()
        .px(22.0)
        .py(13.0)
        .justify_between()
        .center_y()
        .fill(theme::surface_1())
        .child(primary_actions)
        .child(delete_btn);

    col()
        .key("modal-run-details")
        .w_full()
        .h_full()
        .radius(theme::RADIUS_LG)
        .fill(theme::card())
        .border(1.0, theme::hairline())
        .child(modal_header("معلومات الاختبار"))
        .child(body)
        .child(footer)
}

fn format_number(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}

fn stat_tile(label: &str, value: &str, fg: rune::Color, bg: rune::Color, ltr: bool) -> El {
    let mut val = text(value.to_string()).font(theme::t_label()).color(fg);
    if ltr {
        val = val.dir(Direction::Ltr);
    }
    col()
        .grow(1.0)
        .px(12.0)
        .py(9.0)
        .gap(3.0)
        .radius(theme::RADIUS_SM)
        .fill(bg)
        .child(text(label).font(theme::t_caption()).color(theme::text_muted()))
        .child(val)
}

// ---------- 3. Settings Modal (الإعدادات) ----------

fn settings_modal(s: &AppState, st: &SettingsModalState) -> El {
    let tabs = [
        (SettingsTab::General, "عام والأسعار"),
        (SettingsTab::Models, "النماذج"),
        (SettingsTab::Presets, "المجموعات"),
        (SettingsTab::Environments, "البيئات"),
    ];

    let mut tab_bar = row().w_full().px(22.0).gap(6.0);
    for (tab, label) in tabs {
        let active = st.tab == tab;
        tab_bar = tab_bar.child(
            el().key(format!("settings-tab-{tab:?}"))
                .px(12.0)
                .py(10.0)
                .cursor(Cursor::Pointer)
                .on_press(move |s: &mut AppState| {
                    if let ActiveModal::Settings(st) = &mut s.active_modal {
                        st.tab = tab;
                    }
                })
                .child(
                    col()
                        .gap(6.0)
                        .child(text(label).font(theme::t_label()).color(if active {
                            theme::text_primary()
                        } else {
                            theme::text_muted()
                        }))
                        .child(el().w_full().h(2.0).fill(if active {
                            theme::brand()
                        } else {
                            rune::Color::TRANSPARENT
                        })),
                ),
        );
    }

    let content = match st.tab {
        SettingsTab::General => settings_general_tab(s, st),
        SettingsTab::Models => settings_models_tab(s, st),
        SettingsTab::Presets => settings_presets_tab(s, st),
        SettingsTab::Environments => settings_envs_tab(s, st),
    };

    col()
        .key("modal-settings")
        .w_full()
        .h_full()
        .radius(theme::RADIUS_LG)
        .fill(theme::card())
        .border(1.0, theme::hairline())
        .child(modal_header("الإعدادات"))
        .child(tab_bar)
        .child(el().w_full().h(1.0).fill(theme::hairline()))
        .child(
            content
                .grow(1.0)
                .shrink()
                .min_h(0.0)
                .scroll(ScrollSpec { stick_bottom: false }),
        )
}

fn settings_general_tab(s: &AppState, st: &SettingsModalState) -> El {
    let root_in = styled_input("set-root", &st.benchmarks_root, "~/benchmarks", true, None)
        .on_edit(|s: &mut AppState| match &mut s.active_modal {
            ActiveModal::Settings(st) => &mut st.benchmarks_root,
            _ => unreachable!(),
        });
    let conc_in = styled_input("set-conc", &st.max_concurrency, "4", true, None)
        .on_edit(|s: &mut AppState| match &mut s.active_modal {
            ActiveModal::Settings(st) => &mut st.max_concurrency,
            _ => unreachable!(),
        });
    let term_in = styled_input("set-term", &st.terminal_cmd, "kitty", true, None)
        .on_edit(|s: &mut AppState| match &mut s.active_modal {
            ActiveModal::Settings(st) => &mut st.terminal_cmd,
            _ => unreachable!(),
        });

    let last_sync = s
        .settings
        .pricing_last_synced_at
        .as_deref()
        .unwrap_or("لم يتم التحديث بعد");

    col()
        .w_full()
        .padding(22.0)
        .gap(16.0)
        .child(
            col()
                .w_full()
                .gap(5.0)
                .child(field_label("مجلد الاختبارات الجذري"))
                .child(root_in),
        )
        .child(
            row()
                .w_full()
                .gap(14.0)
                .child(
                    col()
                        .grow(1.0)
                        .gap(5.0)
                        .child(field_label("الحد الأقصى للتشغيل المتزامن"))
                        .child(conc_in),
                )
                .child(
                    col()
                        .grow(1.0)
                        .gap(5.0)
                        .child(field_label("الطرفية الافتراضية"))
                        .child(term_in),
                ),
        )
        .child(
            row().w_full().justify_end().child(
                text_btn(
                    "btn-save-general",
                    "حفظ الإعدادات",
                    theme::brand_fg(),
                    theme::brand(),
                    theme::brand_hover(),
                )
                .on_press(|s: &mut AppState| s.save_general_settings()),
            ),
        )
        .child(el().w_full().h(1.0).fill(theme::hairline()))
        .child(
            row()
                .w_full()
                .padding(14.0)
                .justify_between()
                .center_y()
                .radius(theme::RADIUS_MD)
                .fill(theme::surface_1())
                .child(
                    col()
                        .gap(4.0)
                        .child(
                            text("أسعار النماذج (models.dev)")
                                .font(theme::t_heading())
                                .color(theme::text_primary()),
                        )
                        .child(
                            text(format!(
                                "آخر تحديث: {last_sync} · {} نموذجاً محفوظاً محلياً",
                                s.pricing_cache_count
                            ))
                            .font(theme::t_caption())
                            .color(theme::text_muted()),
                        ),
                )
                .child(
                    row()
                        .key("btn-sync-pricing")
                        .px(12.0)
                        .py(8.0)
                        .gap(6.0)
                        .center_y()
                        .cursor(Cursor::Pointer)
                        .radius(theme::RADIUS_SM)
                        .fill(if s.pricing_syncing {
                            theme::surface_2()
                        } else {
                            theme::brand()
                        })
                        .hover(theme::brand_hover())
                        .on_press(|s: &mut AppState| s.trigger_pricing_sync())
                        .child(icon(&theme::ICON_REFRESH, 14.0).color(theme::brand_fg()))
                        .child(
                            text(if s.pricing_syncing {
                                "جارٍ التحديث…"
                            } else {
                                "تحديث الأسعار الآن"
                            })
                            .font(theme::t_label())
                            .color(theme::brand_fg()),
                        ),
                ),
        )
}

fn settings_models_tab(s: &AppState, st: &SettingsModalState) -> El {
    if let Some(form) = &st.model_form {
        return model_form_view(form);
    }

    let mut list = col().w_full().padding(22.0).gap(10.0).child(
        row()
            .w_full()
            .justify_between()
            .center_y()
            .child(
                text(format!("النماذج ({})", s.models.len()))
                    .font(theme::t_heading())
                    .color(theme::text_primary()),
            )
            .child(
                text_btn(
                    "btn-add-model-form",
                    "إضافة نموذج جديد",
                    theme::brand_fg(),
                    theme::brand(),
                    theme::brand_hover(),
                )
                .on_press(|s: &mut AppState| {
                    if let ActiveModal::Settings(st) = &mut s.active_modal {
                        st.model_form = Some(ModelForm::empty());
                    }
                }),
            ),
    );

    if s.models.is_empty() {
        list = list.child(
            text("لا توجد نماذج مضافة بعد.")
                .font(theme::t_caption())
                .color(theme::text_muted()),
        );
    } else {
        for m in &s.models {
            let m_clone = m.clone();
            let mid_del = m.id.clone();
            let pricing_note = if let Some(p) = &m.manual_pricing {
                format!(
                    "${:.2} / ${:.2} · يدوي",
                    p.input_per_million, p.output_per_million
                )
            } else if let Ok(Some(p)) = s.db.lookup_pricing(&m.provider, &m.model_id) {
                format!(
                    "${:.2} / ${:.2} · models.dev",
                    p.input_per_million, p.output_per_million
                )
            } else {
                "بدون تسعير".into()
            };
            list = list.child(
                row()
                    .key(format!("set-model-{}", m.id))
                    .w_full()
                    .px(14.0)
                    .py(11.0)
                    .justify_between()
                    .center_y()
                    .radius(theme::RADIUS_SM)
                    .fill(theme::surface_1())
                    .child(
                        col()
                            .gap(2.0)
                            .child(
                                text(m.display_name.clone())
                                    .dir(Direction::Ltr)
                                    .font(theme::t_label())
                                    .color(theme::text_primary()),
                            )
                            .child(
                                text(format!(
                                    "{} · {}/{} · {}",
                                    m.tool.as_str(),
                                    m.provider,
                                    m.model_id,
                                    pricing_note
                                ))
                                .dir(Direction::Ltr)
                                .font(theme::t_caption())
                                .color(theme::text_muted()),
                            ),
                    )
                    .child(
                        row()
                            .gap(6.0)
                            .child(
                                text_btn(
                                    format!("edit-model-{}", m.id),
                                    "تعديل",
                                    theme::text_primary(),
                                    theme::surface_2(),
                                    theme::surface_hover(),
                                )
                                .on_press(move |s: &mut AppState| {
                                    if let ActiveModal::Settings(st) = &mut s.active_modal {
                                        st.model_form = Some(ModelForm::from_model(&m_clone));
                                    }
                                }),
                            )
                            .child(
                                text_btn(
                                    format!("del-model-{}", m.id),
                                    "حذف",
                                    theme::danger(),
                                    theme::danger_soft(),
                                    theme::surface_hover(),
                                )
                                .on_press(move |s: &mut AppState| {
                                    let _ = s.db.delete_model(&mid_del);
                                    s.reload_all();
                                    s.set_toast("تم حذف النموذج");
                                }),
                            ),
                    ),
            );
        }
    }
    list
}

fn model_form_view(form: &ModelForm) -> El {
    let mut tool_row = row().gap(6.0).wrap();
    for t in Tool::ALL {
        let active = form.tool == t;
        tool_row = tool_row.child(
            el().key(format!("tool-opt-{}", t.as_str()))
                .px(11.0)
                .py(6.0)
                .cursor(Cursor::Pointer)
                .radius(theme::RADIUS_SM)
                .fill(if active {
                    theme::brand()
                } else {
                    theme::surface_1()
                })
                .hover(if active {
                    theme::brand_hover()
                } else {
                    theme::surface_2()
                })
                .on_press(move |s: &mut AppState| {
                    if let ActiveModal::Settings(st) = &mut s.active_modal {
                        if let Some(f) = &mut st.model_form {
                            f.tool = t;
                        }
                    }
                })
                .child(
                    text(t.as_str())
                        .dir(Direction::Ltr)
                        .font(theme::t_label())
                        .color(if active {
                            theme::brand_fg()
                        } else {
                            theme::text_primary()
                        }),
                ),
        );
    }

    let search_in = styled_input(
        "mdl-cat-search",
        &form.catalog_query,
        "ابحث في models.dev (مثال: claude-opus أو gemini)…",
        false,
        None,
    )
    .on_edit(|s: &mut AppState| match &mut s.active_modal {
        ActiveModal::Settings(st) => &mut st.model_form.as_mut().unwrap().catalog_query,
        _ => unreachable!(),
    })
    .on_submit(|s: &mut AppState, _| {
        let query = match &s.active_modal {
            ActiveModal::Settings(st) => st
                .model_form
                .as_ref()
                .map(|f| f.catalog_query.text.clone())
                .unwrap_or_default(),
            _ => String::new(),
        };
        let results = s.db.search_pricing_cache(&query, 6).unwrap_or_default();
        if let ActiveModal::Settings(st) = &mut s.active_modal {
            if let Some(f) = &mut st.model_form {
                f.catalog_results = results;
            }
        }
    });

    let mut catalog_list = col().gap(3.0);
    for entry in &form.catalog_results {
        let e_clone = entry.clone();
        catalog_list = catalog_list.child(
            row()
                .w_full()
                .px(8.0)
                .py(6.0)
                .justify_between()
                .cursor(Cursor::Pointer)
                .radius(theme::RADIUS_SM)
                .fill(theme::surface_2())
                .hover(theme::surface_hover())
                .on_press(move |s: &mut AppState| {
                    if let ActiveModal::Settings(st) = &mut s.active_modal {
                        if let Some(f) = &mut st.model_form {
                            f.display_name = TextEdit::new(&e_clone.display_name);
                            f.provider = TextEdit::new(&e_clone.provider);
                            f.model_id = TextEdit::new(&e_clone.model_id);
                            f.slug = TextEdit::new(&automator_core::paths::slugify(
                                &e_clone.display_name,
                            ));
                            f.catalog_results.clear();
                        }
                    }
                })
                .child(
                    text(format!("{}/{}", entry.provider, entry.model_id))
                        .dir(Direction::Ltr)
                        .font(theme::t_caption())
                        .color(theme::text_primary()),
                )
                .child(
                    text(format!(
                        "${:.2} / ${:.2}",
                        entry.pricing.input_per_million, entry.pricing.output_per_million
                    ))
                    .dir(Direction::Ltr)
                    .font(theme::t_caption())
                    .color(theme::text_muted()),
                ),
        );
    }

    let name_in = styled_input("mdl-name", &form.display_name, "Opus 5.5", true, None)
        .on_edit(|s: &mut AppState| match &mut s.active_modal {
            ActiveModal::Settings(st) => &mut st.model_form.as_mut().unwrap().display_name,
            _ => unreachable!(),
        });
    let slug_in = styled_input("mdl-slug", &form.slug, "opus-5-5", true, None)
        .on_edit(|s: &mut AppState| match &mut s.active_modal {
            ActiveModal::Settings(st) => &mut st.model_form.as_mut().unwrap().slug,
            _ => unreachable!(),
        });
    let prov_in = styled_input("mdl-prov", &form.provider, "anthropic", true, None)
        .on_edit(|s: &mut AppState| match &mut s.active_modal {
            ActiveModal::Settings(st) => &mut st.model_form.as_mut().unwrap().provider,
            _ => unreachable!(),
        });
    let id_in = styled_input("mdl-id", &form.model_id, "claude-opus-5-5", true, None)
        .on_edit(|s: &mut AppState| match &mut s.active_modal {
            ActiveModal::Settings(st) => &mut st.model_form.as_mut().unwrap().model_id,
            _ => unreachable!(),
        });
    let effort_in = styled_input("mdl-effort", &form.effort, "high / xhigh (اختياري)", true, None)
        .on_edit(|s: &mut AppState| match &mut s.active_modal {
            ActiveModal::Settings(st) => &mut st.model_form.as_mut().unwrap().effort,
            _ => unreachable!(),
        });

    let p_in = styled_input("mdl-pin", &form.price_in, "إدخال / 1M", true, None)
        .on_edit(|s: &mut AppState| match &mut s.active_modal {
            ActiveModal::Settings(st) => &mut st.model_form.as_mut().unwrap().price_in,
            _ => unreachable!(),
        });
    let p_out = styled_input("mdl-pout", &form.price_out, "إخراج / 1M", true, None)
        .on_edit(|s: &mut AppState| match &mut s.active_modal {
            ActiveModal::Settings(st) => &mut st.model_form.as_mut().unwrap().price_out,
            _ => unreachable!(),
        });
    let p_cr = styled_input("mdl-pcr", &form.price_cache_r, "قراءة كاش / 1M", true, None)
        .on_edit(|s: &mut AppState| match &mut s.active_modal {
            ActiveModal::Settings(st) => &mut st.model_form.as_mut().unwrap().price_cache_r,
            _ => unreachable!(),
        });
    let p_cw = styled_input("mdl-pcw", &form.price_cache_w, "كتابة كاش / 1M", true, None)
        .on_edit(|s: &mut AppState| match &mut s.active_modal {
            ActiveModal::Settings(st) => &mut st.model_form.as_mut().unwrap().price_cache_w,
            _ => unreachable!(),
        });

    col()
        .w_full()
        .padding(22.0)
        .gap(12.0)
        .child(
            col()
                .gap(5.0)
                .child(field_label("بحث سريع في models.dev"))
                .child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .child(search_in.grow(1.0))
                        .child(
                            text_btn(
                                "mdl-cat-search-btn",
                                "بحث",
                                theme::text_primary(),
                                theme::surface_2(),
                                theme::surface_hover(),
                            )
                            .on_press(|s: &mut AppState| {
                                let query = match &s.active_modal {
                                    ActiveModal::Settings(st) => st
                                        .model_form
                                        .as_ref()
                                        .map(|f| f.catalog_query.text.clone())
                                        .unwrap_or_default(),
                                    _ => String::new(),
                                };
                                let results =
                                    s.db.search_pricing_cache(&query, 6).unwrap_or_default();
                                if let ActiveModal::Settings(st) = &mut s.active_modal {
                                    if let Some(f) = &mut st.model_form {
                                        f.catalog_results = results;
                                    }
                                }
                            }),
                        ),
                )
                .child(catalog_list),
        )
        .child(col().gap(5.0).child(field_label("الأداة")).child(tool_row))
        .child(
            row()
                .w_full()
                .gap(12.0)
                .child(col().grow(1.0).gap(4.0).child(field_label("الاسم الظاهر")).child(name_in))
                .child(col().grow(1.0).gap(4.0).child(field_label("مجلد النموذج (slug)")).child(slug_in)),
        )
        .child(
            row()
                .w_full()
                .gap(12.0)
                .child(col().grow(1.0).gap(4.0).child(field_label("المزوّد")).child(prov_in))
                .child(col().grow(1.0).gap(4.0).child(field_label("معرّف النموذج")).child(id_in)),
        )
        .child(
            row()
                .w_full()
                .gap(12.0)
                .center_y()
                .child(col().grow(1.0).gap(4.0).child(field_label("مستوى التفكير / effort")).child(effort_in))
                .child(
                    row()
                        .key("mdl-auto-approve")
                        .px(12.0)
                        .py(8.0)
                        .gap(8.0)
                        .center_y()
                        .cursor(Cursor::Pointer)
                        .radius(theme::RADIUS_SM)
                        .fill(if form.auto_approve {
                            theme::brand_soft()
                        } else {
                            theme::surface_1()
                        })
                        .hover(if form.auto_approve {
                            theme::brand_soft_hover()
                        } else {
                            theme::surface_2()
                        })
                        .on_press(|s: &mut AppState| {
                            if let ActiveModal::Settings(st) = &mut s.active_modal {
                                if let Some(f) = &mut st.model_form {
                                    f.auto_approve = !f.auto_approve;
                                }
                            }
                        })
                        .child(
                            text(if form.auto_approve {
                                "تخطي طلبات الأذونات: مفعّل"
                            } else {
                                "تخطي طلبات الأذونات: معطّل"
                            })
                            .font(theme::t_label())
                            .color(if form.auto_approve {
                                theme::brand()
                            } else {
                                theme::text_muted()
                            }),
                        ),
                ),
        )
        .child(
            col()
                .gap(5.0)
                .child(field_label("تسعير يدوي اختياري (اتركه فارغاً لاستخدام models.dev)"))
                .child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .child(p_in.grow(1.0))
                        .child(p_out.grow(1.0))
                        .child(p_cr.grow(1.0))
                        .child(p_cw.grow(1.0)),
                ),
        )
        .child(
            row()
                .w_full()
                .justify_end()
                .gap(8.0)
                .child(
                    text_btn(
                        "mdl-cancel",
                        "إلغاء",
                        theme::text_muted(),
                        theme::surface_2(),
                        theme::surface_hover(),
                    )
                    .on_press(|s: &mut AppState| {
                        if let ActiveModal::Settings(st) = &mut s.active_modal {
                            st.model_form = None;
                        }
                    }),
                )
                .child(
                    text_btn(
                        "mdl-save",
                        "حفظ النموذج",
                        theme::brand_fg(),
                        theme::brand(),
                        theme::brand_hover(),
                    )
                    .on_press(|s: &mut AppState| s.save_model_form()),
                ),
        )
}

fn settings_presets_tab(s: &AppState, st: &SettingsModalState) -> El {
    if let Some(form) = &st.preset_form {
        let name_in = styled_input("prs-name", &form.name, "النماذج الرائدة", false, None)
            .on_edit(|s: &mut AppState| match &mut s.active_modal {
                ActiveModal::Settings(st) => &mut st.preset_form.as_mut().unwrap().name,
                _ => unreachable!(),
            });
        let mut chips = row().gap(6.0).wrap();
        for m in &s.models {
            let mid = m.id.clone();
            let sel = form.selected_model_ids.contains(&m.id);
            chips = chips.child(
                el().px(10.0)
                    .py(6.0)
                    .cursor(Cursor::Pointer)
                    .radius(theme::RADIUS_SM)
                    .fill(if sel { theme::brand() } else { theme::surface_1() })
                    .hover(if sel {
                        theme::brand_hover()
                    } else {
                        theme::surface_2()
                    })
                    .on_press(move |s: &mut AppState| {
                        if let ActiveModal::Settings(st) = &mut s.active_modal {
                            if let Some(f) = &mut st.preset_form {
                                if let Some(pos) =
                                    f.selected_model_ids.iter().position(|x| x == &mid)
                                {
                                    f.selected_model_ids.remove(pos);
                                } else {
                                    f.selected_model_ids.push(mid.clone());
                                }
                            }
                        }
                    })
                    .child(
                        text(m.display_name.clone())
                            .dir(Direction::Ltr)
                            .font(theme::t_label())
                            .color(if sel {
                                theme::brand_fg()
                            } else {
                                theme::text_primary()
                            }),
                    ),
            );
        }
        return col()
            .w_full()
            .padding(22.0)
            .gap(12.0)
            .child(col().gap(5.0).child(field_label("اسم المجموعة")).child(name_in))
            .child(col().gap(6.0).child(field_label("النماذج")).child(chips))
            .child(
                row()
                    .w_full()
                    .justify_end()
                    .gap(8.0)
                    .child(
                        text_btn(
                            "prs-cancel",
                            "إلغاء",
                            theme::text_muted(),
                            theme::surface_2(),
                            theme::surface_hover(),
                        )
                        .on_press(|s: &mut AppState| {
                            if let ActiveModal::Settings(st) = &mut s.active_modal {
                                st.preset_form = None;
                            }
                        }),
                    )
                    .child(
                        text_btn(
                            "prs-save",
                            "حفظ المجموعة",
                            theme::brand_fg(),
                            theme::brand(),
                            theme::brand_hover(),
                        )
                        .on_press(|s: &mut AppState| s.save_preset_form()),
                    ),
            );
    }

    let mut list = col().w_full().padding(22.0).gap(10.0).child(
        row()
            .w_full()
            .justify_between()
            .center_y()
            .child(
                text(format!("المجموعات ({})", s.presets.len()))
                    .font(theme::t_heading())
                    .color(theme::text_primary()),
            )
            .child(
                text_btn(
                    "btn-add-preset",
                    "إضافة مجموعة",
                    theme::brand_fg(),
                    theme::brand(),
                    theme::brand_hover(),
                )
                .on_press(|s: &mut AppState| {
                    if let ActiveModal::Settings(st) = &mut s.active_modal {
                        st.preset_form = Some(PresetForm::empty());
                    }
                }),
            ),
    );

    for p in &s.presets {
        let p_clone = p.clone();
        let pid_del = p.id.clone();
        list = list.child(
            row()
                .w_full()
                .px(14.0)
                .py(11.0)
                .justify_between()
                .center_y()
                .radius(theme::RADIUS_SM)
                .fill(theme::surface_1())
                .child(
                    col()
                        .gap(2.0)
                        .child(
                            text(p.name.clone())
                                .font(theme::t_label())
                                .color(theme::text_primary()),
                        )
                        .child(
                            text(format!("{} نماذج", p.model_ids.len()))
                                .font(theme::t_caption())
                                .color(theme::text_muted()),
                        ),
                )
                .child(
                    row()
                        .gap(6.0)
                        .child(
                            text_btn(
                                format!("edit-prs-{}", p.id),
                                "تعديل",
                                theme::text_primary(),
                                theme::surface_2(),
                                theme::surface_hover(),
                            )
                            .on_press(move |s: &mut AppState| {
                                if let ActiveModal::Settings(st) = &mut s.active_modal {
                                    st.preset_form = Some(PresetForm::from_preset(&p_clone));
                                }
                            }),
                        )
                        .child(
                            text_btn(
                                format!("del-prs-{}", p.id),
                                "حذف",
                                theme::danger(),
                                theme::danger_soft(),
                                theme::surface_hover(),
                            )
                            .on_press(move |s: &mut AppState| {
                                let _ = s.db.delete_preset(&pid_del);
                                s.reload_all();
                                s.set_toast("تم حذف المجموعة");
                            }),
                        ),
                ),
        );
    }
    list
}

fn settings_envs_tab(s: &AppState, st: &SettingsModalState) -> El {
    if let Some(form) = &st.env_form {
        let name_in = styled_input("env-name", &form.name, "تطبيق Next.js فارغ", false, None)
            .on_edit(|s: &mut AppState| match &mut s.active_modal {
                ActiveModal::Settings(st) => &mut st.env_form.as_mut().unwrap().name,
                _ => unreachable!(),
            });
        let steps_in = styled_input(
            "env-steps",
            &form.steps,
            "أمر إعداد واحد في كل سطر",
            true,
            Some(120.0),
        )
        .on_edit(|s: &mut AppState| match &mut s.active_modal {
            ActiveModal::Settings(st) => &mut st.env_form.as_mut().unwrap().steps,
            _ => unreachable!(),
        });
        let vars_in = styled_input(
            "env-vars",
            &form.env_vars,
            "KEY=VALUE (متغير واحد في كل سطر، مثال: NODE_ENV=test)",
            true,
            Some(120.0),
        )
        .on_edit(|s: &mut AppState| match &mut s.active_modal {
            ActiveModal::Settings(st) => &mut st.env_form.as_mut().unwrap().env_vars,
            _ => unreachable!(),
        });
        return col()
            .w_full()
            .padding(22.0)
            .gap(14.0)
            .child(col().gap(5.0).child(field_label("اسم البيئة")).child(name_in))
            .child(
                col()
                    .gap(5.0)
                    .child(field_label("أوامر التهيئة (سطر لكل أمر)"))
                    .child(steps_in),
            )
            .child(
                col()
                    .gap(5.0)
                    .child(field_label("متغيرات البيئة (KEY=VALUE — تُحقن في أوامر التهيئة والأداة)"))
                    .child(vars_in),
            )
            .child(
                row()
                    .w_full()
                    .justify_end()
                    .gap(8.0)
                    .child(
                        text_btn(
                            "env-cancel",
                            "إلغاء",
                            theme::text_muted(),
                            theme::surface_2(),
                            theme::surface_hover(),
                        )
                        .on_press(|s: &mut AppState| {
                            if let ActiveModal::Settings(st) = &mut s.active_modal {
                                st.env_form = None;
                            }
                        }),
                    )
                    .child(
                        text_btn(
                            "env-save",
                            "حفظ البيئة",
                            theme::brand_fg(),
                            theme::brand(),
                            theme::brand_hover(),
                        )
                        .on_press(|s: &mut AppState| s.save_env_form()),
                    ),
            );
    }

    let mut list = col().w_full().padding(22.0).gap(10.0).child(
        row()
            .w_full()
            .justify_between()
            .center_y()
            .child(
                text(format!("البيئات ({})", s.environments.len()))
                    .font(theme::t_heading())
                    .color(theme::text_primary()),
            )
            .child(
                text_btn(
                    "btn-add-env",
                    "إضافة بيئة جديدة",
                    theme::brand_fg(),
                    theme::brand(),
                    theme::brand_hover(),
                )
                .on_press(|s: &mut AppState| {
                    if let ActiveModal::Settings(st) = &mut s.active_modal {
                        st.env_form = Some(EnvironmentForm::empty());
                    }
                }),
            ),
    );

    for env in &s.environments {
        let e_clone = env.clone();
        let eid_del = env.id.clone();
        let meta = if env.env_vars.is_empty() {
            format!("{} خطوات تهيئة", env.steps.len())
        } else {
            format!(
                "{} خطوات تهيئة · {} متغيرات بيئة",
                env.steps.len(),
                env.env_vars.len()
            )
        };
        list = list.child(
            row()
                .w_full()
                .px(14.0)
                .py(11.0)
                .justify_between()
                .center_y()
                .radius(theme::RADIUS_SM)
                .fill(theme::surface_1())
                .child(
                    col()
                        .gap(2.0)
                        .child(
                            text(env.name.clone())
                                .font(theme::t_label())
                                .color(theme::text_primary()),
                        )
                        .child(
                            text(meta)
                                .font(theme::t_caption())
                                .color(theme::text_muted()),
                        ),
                )
                .child(
                    row()
                        .gap(6.0)
                        .child(
                            text_btn(
                                format!("edit-env-{}", env.id),
                                "تعديل",
                                theme::text_primary(),
                                theme::surface_2(),
                                theme::surface_hover(),
                            )
                            .on_press(move |s: &mut AppState| {
                                if let ActiveModal::Settings(st) = &mut s.active_modal {
                                    st.env_form = Some(EnvironmentForm::from_env(&e_clone));
                                }
                            }),
                        )
                        .child(
                            text_btn(
                                format!("del-env-{}", env.id),
                                "حذف",
                                theme::danger(),
                                theme::danger_soft(),
                                theme::surface_hover(),
                            )
                            .on_press(move |s: &mut AppState| {
                                let _ = s.db.delete_environment(&eid_del);
                                s.reload_all();
                                s.set_toast("تم حذف البيئة");
                            }),
                        ),
                ),
        );
    }
    list
}

// ---------- 4. Shortcuts Modal (قائمة الاختصارات) ----------

fn shortcuts_modal() -> El {
    let items = [
        ("قائمة الاختصارات", "؟ / ?"),
        ("إغلاق النافذة الحالية", "Esc"),
        ("تكبير الواجهة", "Ctrl + +"),
        ("تصغير الواجهة", "Ctrl + -"),
        ("إعادة التكبير الافتراضي", "Ctrl + 0"),
        ("التنقل بين الاختبارات", "↑ / ↓  أو  j / k"),
        ("تخصيص الاختبار المحدد", "Enter"),
        ("اختبار جديد", "n"),
        ("اختيار النماذج والمجموعات", "m"),
        ("الإعدادات", ","),
    ];

    let mut rows = col().w_full().padding(18.0).gap(6.0);
    for (label, key) in items {
        rows = rows.child(
            row()
                .w_full()
                .px(12.0)
                .py(8.0)
                .justify_between()
                .center_y()
                .radius(theme::RADIUS_SM)
                .fill(theme::surface_1())
                .child(
                    text(label)
                        .font(theme::t_body())
                        .color(theme::text_primary()),
                )
                .child(
                    el().px(8.0)
                        .py(3.0)
                        .radius(3.0)
                        .fill(theme::surface_2())
                        .child(
                            text(key)
                                .dir(Direction::Ltr)
                                .font(theme::t_mono())
                                .color(theme::brand()),
                        ),
                ),
        );
    }

    col()
        .key("modal-shortcuts")
        .w(440.0)
        .radius(theme::RADIUS_LG)
        .fill(theme::card())
        .border(1.0, theme::hairline())
        .child(modal_header("قائمة الاختصارات"))
        .child(rows)
}
