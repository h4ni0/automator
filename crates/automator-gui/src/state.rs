use automator_core::{
    db::Database,
    models::{
        Environment, Model, ModelPricing, Preset, PricingCacheEntry, Run, RunStatus, Settings,
        TestSpec, Tool,
    },
    paths, pricing,
    scheduler::Scheduler,
    terminal,
};
use chrono::Utc;
use rune::{AppHandle, TextEdit};
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    path::Path,
    sync::Arc,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    Models,
    Presets,
    Environments,
}

pub enum ActiveModal {
    None,
    TestEditor(TestEditorForm),
    RunDetails { run_id: String, confirm_delete: bool },
    Settings(SettingsModalState),
    Shortcuts,
}

pub struct TestEditorForm {
    pub editing_id: Option<String>,
    pub name: TextEdit,
    pub slug: TextEdit,
    pub environment_id: Option<String>,
    pub prompt: TextEdit,
    pub pre_steps: TextEdit,
    pub post_steps: TextEdit,
}

impl TestEditorForm {
    pub fn empty(default_env: Option<String>) -> Self {
        Self {
            editing_id: None,
            name: TextEdit::new(""),
            slug: TextEdit::new(""),
            environment_id: default_env,
            prompt: TextEdit::new(""),
            pre_steps: TextEdit::new(""),
            post_steps: TextEdit::new(""),
        }
    }

    pub fn from_test(t: &TestSpec) -> Self {
        Self {
            editing_id: Some(t.id.clone()),
            name: TextEdit::new(&t.display_name),
            slug: TextEdit::new(&t.slug),
            environment_id: t.environment_id.clone(),
            prompt: TextEdit::new(&t.prompt),
            pre_steps: TextEdit::new(&t.pre_steps.join("\n")),
            post_steps: TextEdit::new(&t.post_steps.join("\n")),
        }
    }
}

pub struct ModelForm {
    pub editing_id: Option<String>,
    pub display_name: TextEdit,
    pub slug: TextEdit,
    pub tool: Tool,
    pub provider: TextEdit,
    pub model_id: TextEdit,
    pub effort: TextEdit,
    pub auto_approve: bool,
    pub price_in: TextEdit,
    pub price_out: TextEdit,
    pub price_cache_r: TextEdit,
    pub price_cache_w: TextEdit,
    pub catalog_query: TextEdit,
    pub catalog_results: Vec<PricingCacheEntry>,
}

impl ModelForm {
    pub fn empty() -> Self {
        Self {
            editing_id: None,
            display_name: TextEdit::new(""),
            slug: TextEdit::new(""),
            tool: Tool::Opencode,
            provider: TextEdit::new("anthropic"),
            model_id: TextEdit::new(""),
            effort: TextEdit::new(""),
            auto_approve: true,
            price_in: TextEdit::new(""),
            price_out: TextEdit::new(""),
            price_cache_r: TextEdit::new(""),
            price_cache_w: TextEdit::new(""),
            catalog_query: TextEdit::new(""),
            catalog_results: vec![],
        }
    }

    pub fn from_model(m: &Model) -> Self {
        let effort = m
            .args
            .get("effort")
            .or_else(|| m.args.get("thinking"))
            .or_else(|| m.args.get("variant"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let auto_approve = m
            .args
            .get("dangerously_skip_permissions")
            .or_else(|| m.args.get("approve"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let (pi, po, pcr, pcw) = m
            .manual_pricing
            .as_ref()
            .map(|p| {
                (
                    p.input_per_million.to_string(),
                    p.output_per_million.to_string(),
                    p.cache_read_per_million.to_string(),
                    p.cache_write_per_million.to_string(),
                )
            })
            .unwrap_or_default();
        Self {
            editing_id: Some(m.id.clone()),
            display_name: TextEdit::new(&m.display_name),
            slug: TextEdit::new(&m.slug),
            tool: m.tool,
            provider: TextEdit::new(&m.provider),
            model_id: TextEdit::new(&m.model_id),
            effort: TextEdit::new(effort),
            auto_approve,
            price_in: TextEdit::new(&pi),
            price_out: TextEdit::new(&po),
            price_cache_r: TextEdit::new(&pcr),
            price_cache_w: TextEdit::new(&pcw),
            catalog_query: TextEdit::new(""),
            catalog_results: vec![],
        }
    }
}

pub struct PresetForm {
    pub editing_id: Option<String>,
    pub name: TextEdit,
    pub selected_model_ids: Vec<String>,
}

impl PresetForm {
    pub fn empty() -> Self {
        Self {
            editing_id: None,
            name: TextEdit::new(""),
            selected_model_ids: vec![],
        }
    }

    pub fn from_preset(p: &Preset) -> Self {
        Self {
            editing_id: Some(p.id.clone()),
            name: TextEdit::new(&p.name),
            selected_model_ids: p.model_ids.clone(),
        }
    }
}

pub struct EnvironmentForm {
    pub editing_id: Option<String>,
    pub name: TextEdit,
    pub steps: TextEdit,
    pub env_vars: TextEdit,
}

impl EnvironmentForm {
    pub fn empty() -> Self {
        Self {
            editing_id: None,
            name: TextEdit::new(""),
            steps: TextEdit::new(""),
            env_vars: TextEdit::new(""),
        }
    }

    pub fn from_env(e: &Environment) -> Self {
        let vars_str = e
            .env_vars
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join("\n");
        Self {
            editing_id: Some(e.id.clone()),
            name: TextEdit::new(&e.name),
            steps: TextEdit::new(&e.steps.join("\n")),
            env_vars: TextEdit::new(&vars_str),
        }
    }
}

pub struct SettingsModalState {
    pub tab: SettingsTab,
    pub benchmarks_root: TextEdit,
    pub max_concurrency: TextEdit,
    pub terminal_cmd: TextEdit,
    pub model_form: Option<ModelForm>,
    pub preset_form: Option<PresetForm>,
    pub env_form: Option<EnvironmentForm>,
}

impl SettingsModalState {
    pub fn from_settings(s: &Settings, tab: SettingsTab) -> Self {
        Self {
            tab,
            benchmarks_root: TextEdit::new(&s.benchmarks_root),
            max_concurrency: TextEdit::new(&s.max_concurrency.to_string()),
            terminal_cmd: TextEdit::new(&s.terminal_cmd),
            model_form: None,
            preset_form: None,
            env_form: None,
        }
    }
}

pub struct AppState {
    pub db: Database,
    pub scheduler: Scheduler,
    pub rt: Arc<tokio::runtime::Runtime>,
    pub handle: Option<AppHandle<AppState>>,

    pub settings: Settings,
    pub models: Vec<Model>,
    pub presets: Vec<Preset>,
    pub environments: Vec<Environment>,
    pub tests: Vec<TestSpec>,
    pub runs: Vec<Run>,
    pub pricing_cache_count: usize,

    pub model_picker_open: bool,
    pub active_modal: ActiveModal,
    pub selected_test_idx: usize,
    pub toast: Option<String>,
    pub pricing_syncing: bool,
    pub live_logs: HashMap<String, String>,
    pub tick_epoch: u64,
}

impl AppState {
    pub fn new(
        db: Database,
        scheduler: Scheduler,
        rt: Arc<tokio::runtime::Runtime>,
        handle: Option<AppHandle<AppState>>,
    ) -> Self {
        let mut s = Self {
            db,
            scheduler,
            rt,
            handle,
            settings: Settings::default(),
            models: vec![],
            presets: vec![],
            environments: vec![],
            tests: vec![],
            runs: vec![],
            pricing_cache_count: 0,
            model_picker_open: false,
            active_modal: ActiveModal::None,
            selected_test_idx: 0,
            toast: None,
            pricing_syncing: false,
            live_logs: HashMap::new(),
            tick_epoch: 0,
        };
        s.reload_all();
        s
    }

    pub fn reload_all(&mut self) {
        if let Ok(settings) = self.db.get_settings() {
            self.settings = settings;
        }
        if let Ok(models) = self.db.list_models() {
            self.models = models;
        }
        if let Ok(presets) = self.db.list_presets() {
            self.presets = presets;
        }
        if let Ok(envs) = self.db.list_environments() {
            self.environments = envs;
        }
        if let Ok(tests) = self.db.list_tests() {
            self.tests = tests;
            if self.tests.is_empty() {
                self.selected_test_idx = 0;
            } else if self.selected_test_idx >= self.tests.len() {
                self.selected_test_idx = self.tests.len() - 1;
            }
        }
        if let Ok(runs) = self.db.list_runs() {
            self.runs = runs;
        }
        if let Ok(count) = self.db.pricing_cache_count() {
            self.pricing_cache_count = count;
        }
    }

    pub fn set_toast(&mut self, msg: impl Into<String>) {
        self.toast = Some(msg.into());
    }

    pub fn zoom_in(&mut self) {
        self.set_zoom(self.settings.ui_zoom + 0.1);
    }

    pub fn zoom_out(&mut self) {
        self.set_zoom(self.settings.ui_zoom - 0.1);
    }

    pub fn zoom_reset(&mut self) {
        self.set_zoom(1.0);
    }

    fn set_zoom(&mut self, next: f32) {
        let clamped = (next * 10.0).round() / 10.0;
        self.settings.ui_zoom = clamped.clamp(0.7, 1.8);
        let _ = self.db.save_settings(&self.settings);
        self.set_toast(format!("التكبير: {}%", (self.settings.ui_zoom * 100.0).round() as i32));
    }

    pub fn active_models(&self) -> Vec<&Model> {
        self.settings
            .active_model_ids
            .iter()
            .filter_map(|id| self.models.iter().find(|m| &m.id == id))
            .collect()
    }

    pub fn toggle_active_model(&mut self, model_id: &str) {
        if let Some(pos) = self
            .settings
            .active_model_ids
            .iter()
            .position(|id| id == model_id)
        {
            self.settings.active_model_ids.remove(pos);
        } else {
            self.settings.active_model_ids.push(model_id.to_string());
        }
        let _ = self.db.save_settings(&self.settings);
    }

    pub fn apply_preset(&mut self, preset_id: &str) {
        let Some(preset) = self.presets.iter().find(|p| p.id == preset_id) else {
            return;
        };
        for mid in &preset.model_ids {
            if self.models.iter().any(|m| &m.id == mid)
                && !self.settings.active_model_ids.contains(mid)
            {
                self.settings.active_model_ids.push(mid.clone());
            }
        }
        let _ = self.db.save_settings(&self.settings);
        self.model_picker_open = false;
    }

    pub fn run_test(&mut self, test_id: &str) {
        let active: Vec<String> = self
            .settings
            .active_model_ids
            .iter()
            .filter(|id| self.models.iter().any(|m| &m.id == *id))
            .cloned()
            .collect();
        if active.is_empty() {
            self.set_toast("اختر نموذجاً واحداً على الأقل من الشريط العلوي");
            return;
        }
        let has_slot = self.running_runs().len() < self.settings.max_concurrency.max(1);
        let _guard = self.rt.enter();
        match self.scheduler.enqueue_test(test_id, &active) {
            Ok(ids) => {
                self.reload_all();
                let verb = if has_slot {
                    "بدأ تشغيل"
                } else {
                    "أُضيف إلى التالي"
                };
                self.set_toast(format!("{verb} ({} نماذج)", ids.len()));
            }
            Err(e) => self.set_toast(format!("تعذّر التشغيل: {e}")),
        }
    }

    pub fn stop_run(&mut self, run_id: &str) {
        if let Err(e) = self.scheduler.stop_run(run_id) {
            self.set_toast(format!("تعذّر الإيقاف: {e}"));
        }
    }

    pub fn remove_queued(&mut self, run_id: &str) {
        if let Err(e) = self.scheduler.remove_queued(run_id) {
            self.set_toast(format!("تعذّر الإزالة: {e}"));
        }
        self.reload_all();
    }

    pub fn continue_run(&mut self, run_id: &str) {
        let _guard = self.rt.enter();
        match self.scheduler.continue_run(run_id) {
            Ok(()) => {
                self.reload_all();
                self.set_toast("تم استئناف الجلسة");
            }
            Err(e) => self.set_toast(format!("{e}")),
        }
    }

    pub fn retry_run(&mut self, run_id: &str) {
        let _guard = self.rt.enter();
        match self.scheduler.retry_run(run_id) {
            Ok(_) => {
                self.reload_all();
                self.active_modal = ActiveModal::None;
                self.set_toast("تمت إعادة المحاولة");
            }
            Err(e) => self.set_toast(format!("تعذّرت إعادة المحاولة: {e}")),
        }
    }

    pub fn delete_run(&mut self, run_id: &str) {
        match self.scheduler.delete_run(run_id, true) {
            Ok(()) => {
                self.active_modal = ActiveModal::None;
                self.reload_all();
                self.set_toast("تم حذف التشغيل ومجلده");
            }
            Err(e) => self.set_toast(format!("{e}")),
        }
    }

    pub fn open_in_kitty(&mut self, run_id: &str) {
        let Some(run) = self.runs.iter().find(|r| r.id == run_id) else {
            return;
        };
        if run.project_dir.is_empty() {
            self.set_toast("لا يوجد مجلد بعد لهذا الاختبار");
            return;
        }
        match terminal::open_directory(&self.settings.terminal_cmd, Path::new(&run.project_dir)) {
            Ok(()) => self.set_toast(format!("تم فتح {}", self.settings.terminal_cmd)),
            Err(e) => self.set_toast(format!("تعذّر فتح الطرفية: {e}")),
        }
    }

    pub fn reopen_native_session(&mut self, run_id: &str) {
        let Some(run) = self.runs.iter().find(|r| r.id == run_id) else {
            return;
        };
        let Some(cmd) = run.native_reopen_cmd.as_deref() else {
            self.open_in_kitty(run_id);
            return;
        };
        match terminal::open_with_shell_command(
            &self.settings.terminal_cmd,
            Path::new(&run.project_dir),
            cmd,
        ) {
            Ok(()) => self.set_toast("تم فتح الجلسة الأصلية في الطرفية"),
            Err(e) => self.set_toast(format!("تعذّر فتح الجلسة: {e}")),
        }
    }

    pub fn read_run_log(&self, run: &Run) -> String {
        if let Some(live) = self.live_logs.get(&run.id) {
            if !live.is_empty() {
                return live.clone();
            }
        }
        if !run.log_path.is_empty() {
            if let Ok(content) = fs::read_to_string(&run.log_path) {
                if !content.is_empty() {
                    return content;
                }
            }
        }
        "لا يوجد سجل مخرجات بعد.".into()
    }

    pub fn open_test_editor(&mut self, test_id: Option<&str>) {
        self.model_picker_open = false;
        let form = match test_id.and_then(|id| self.tests.iter().find(|t| t.id == id)) {
            Some(t) => TestEditorForm::from_test(t),
            None => {
                let default_env = self.environments.first().map(|e| e.id.clone());
                TestEditorForm::empty(default_env)
            }
        };
        self.active_modal = ActiveModal::TestEditor(form);
    }

    pub fn save_test_editor(&mut self) {
        let ActiveModal::TestEditor(ref form) = self.active_modal else {
            return;
        };
        let name = form.name.text.trim().to_string();
        if name.is_empty() {
            self.set_toast("أدخل اسم الاختبار");
            return;
        }
        let raw_slug = form.slug.text.trim();
        let slug = if raw_slug.is_empty() {
            paths::slugify(&name)
        } else {
            paths::slugify(raw_slug)
        };
        let existing = form
            .editing_id
            .as_deref()
            .and_then(|id| self.tests.iter().find(|t| t.id == id));
        let spec = TestSpec {
            id: form.editing_id.clone().unwrap_or_default(),
            slug,
            display_name: name,
            environment_id: form.environment_id.clone(),
            prompt: form.prompt.text.clone(),
            pre_steps: split_lines(&form.pre_steps.text),
            post_steps: split_lines(&form.post_steps.text),
            sort_order: existing
                .map(|t| t.sort_order)
                .unwrap_or(self.tests.len() as i64),
            created_at: existing
                .map(|t| t.created_at.clone())
                .unwrap_or_else(|| Utc::now().to_rfc3339()),
            updated_at: String::new(),
        };
        match self.db.upsert_test(spec) {
            Ok(_) => {
                self.active_modal = ActiveModal::None;
                self.reload_all();
                self.set_toast("تم حفظ الاختبار");
            }
            Err(e) => self.set_toast(format!("تعذّر حفظ الاختبار: {e}")),
        }
    }

    pub fn delete_editing_test(&mut self) {
        let id = match &self.active_modal {
            ActiveModal::TestEditor(form) => form.editing_id.clone(),
            _ => None,
        };
        if let Some(id) = id {
            let _ = self.db.delete_test(&id);
            self.active_modal = ActiveModal::None;
            self.reload_all();
            self.set_toast("تم حذف الاختبار");
        }
    }

    pub fn open_settings(&mut self, tab: SettingsTab) {
        self.model_picker_open = false;
        self.active_modal = ActiveModal::Settings(SettingsModalState::from_settings(
            &self.settings,
            tab,
        ));
    }

    pub fn save_general_settings(&mut self) {
        let ActiveModal::Settings(ref st) = self.active_modal else {
            return;
        };
        let root = st.benchmarks_root.text.trim();
        if !root.is_empty() {
            self.settings.benchmarks_root = root.to_string();
        }
        if let Ok(n) = st.max_concurrency.text.trim().parse::<usize>() {
            self.settings.max_concurrency = n.clamp(1, 32);
        }
        let term = st.terminal_cmd.text.trim();
        if !term.is_empty() {
            self.settings.terminal_cmd = term.to_string();
        }
        match self.db.save_settings(&self.settings) {
            Ok(()) => {
                {
                    let _guard = self.rt.enter();
                    self.scheduler.dispatch();
                }
                self.reload_all();
                self.set_toast("تم حفظ الإعدادات");
            }
            Err(e) => self.set_toast(format!("تعذّر الحفظ: {e}")),
        }
    }

    pub fn trigger_pricing_sync(&mut self) {
        if self.pricing_syncing {
            return;
        }
        self.pricing_syncing = true;
        self.set_toast("جارٍ تحديث الأسعار من models.dev…");
        let db = self.db.clone();
        let handle = self.handle.clone();
        self.rt.spawn(async move {
            let res = pricing::sync_models_dev(&db).await;
            if let Some(h) = handle {
                h.update(move |s, _tx| {
                    s.pricing_syncing = false;
                    s.reload_all();
                    match res {
                        Ok(n) => s.set_toast(format!("تم تحديث أسعار {n} نموذجاً من models.dev")),
                        Err(e) => s.set_toast(format!("فشل تحديث الأسعار: {e}")),
                    }
                });
            }
        });
    }

    pub fn save_model_form(&mut self) {
        let ActiveModal::Settings(ref mut st) = self.active_modal else {
            return;
        };
        let Some(ref form) = st.model_form else {
            return;
        };
        let display_name = form.display_name.text.trim().to_string();
        let model_id = form.model_id.text.trim().to_string();
        let provider = form.provider.text.trim().to_string();
        if display_name.is_empty() || model_id.is_empty() {
            self.set_toast("أدخل اسم النموذج ومعرّف النموذج");
            return;
        }
        let raw_slug = form.slug.text.trim();
        let slug = if raw_slug.is_empty() {
            paths::slugify(&display_name)
        } else {
            paths::slugify(raw_slug)
        };

        let mut args = BTreeMap::new();
        let effort = form.effort.text.trim();
        if !effort.is_empty() {
            let key = match form.tool {
                Tool::Pi => "thinking",
                Tool::Opencode => "variant",
                Tool::Claude | Tool::Codex | Tool::Agy => "effort",
            };
            args.insert(key.into(), serde_json::Value::String(effort.into()));
        }
        if form.auto_approve {
            let key = match form.tool {
                Tool::Pi => "approve",
                _ => "dangerously_skip_permissions",
            };
            args.insert(key.into(), serde_json::Value::Bool(true));
        }

        let manual_pricing = parse_optional_pricing(
            &form.price_in.text,
            &form.price_out.text,
            &form.price_cache_r.text,
            &form.price_cache_w.text,
        );

        let existing = form
            .editing_id
            .as_deref()
            .and_then(|id| self.models.iter().find(|m| m.id == id));

        let model = Model {
            id: form.editing_id.clone().unwrap_or_default(),
            slug,
            display_name,
            tool: form.tool,
            provider: if provider.is_empty() {
                "default".into()
            } else {
                provider
            },
            model_id,
            args,
            manual_pricing,
            created_at: existing
                .map(|m| m.created_at.clone())
                .unwrap_or_else(|| Utc::now().to_rfc3339()),
            updated_at: String::new(),
        };

        match self.db.upsert_model(model) {
            Ok(_) => {
                if let ActiveModal::Settings(ref mut st) = self.active_modal {
                    st.model_form = None;
                }
                self.reload_all();
                self.set_toast("تم حفظ النموذج");
            }
            Err(e) => self.set_toast(format!("تعذّر حفظ النموذج: {e}")),
        }
    }

    pub fn save_preset_form(&mut self) {
        let ActiveModal::Settings(ref st) = self.active_modal else {
            return;
        };
        let Some(ref form) = st.preset_form else {
            return;
        };
        let name = form.name.text.trim().to_string();
        if name.is_empty() {
            self.set_toast("أدخل اسم المجموعة");
            return;
        }
        let existing = form
            .editing_id
            .as_deref()
            .and_then(|id| self.presets.iter().find(|p| p.id == id));
        let preset = Preset {
            id: form.editing_id.clone().unwrap_or_default(),
            name,
            model_ids: form.selected_model_ids.clone(),
            created_at: existing
                .map(|p| p.created_at.clone())
                .unwrap_or_else(|| Utc::now().to_rfc3339()),
            updated_at: String::new(),
        };
        match self.db.upsert_preset(preset) {
            Ok(_) => {
                if let ActiveModal::Settings(ref mut st) = self.active_modal {
                    st.preset_form = None;
                }
                self.reload_all();
                self.set_toast("تم حفظ المجموعة");
            }
            Err(e) => self.set_toast(format!("تعذّر الحفظ: {e}")),
        }
    }

    pub fn save_env_form(&mut self) {
        let ActiveModal::Settings(ref st) = self.active_modal else {
            return;
        };
        let Some(ref form) = st.env_form else {
            return;
        };
        let name = form.name.text.trim().to_string();
        if name.is_empty() {
            self.set_toast("أدخل اسم البيئة");
            return;
        }
        let existing = form
            .editing_id
            .as_deref()
            .and_then(|e_id| self.environments.iter().find(|e| e.id == e_id));
        let env = Environment {
            id: form.editing_id.clone().unwrap_or_default(),
            name,
            steps: split_lines(&form.steps.text),
            env_vars: parse_env_vars(&form.env_vars.text),
            created_at: existing
                .map(|e| e.created_at.clone())
                .unwrap_or_else(|| Utc::now().to_rfc3339()),
            updated_at: String::new(),
        };
        match self.db.upsert_environment(env) {
            Ok(_) => {
                if let ActiveModal::Settings(ref mut st) = self.active_modal {
                    st.env_form = None;
                }
                self.reload_all();
                self.set_toast("تم حفظ البيئة");
            }
            Err(e) => self.set_toast(format!("تعذّر الحفظ: {e}")),
        }
    }

    /// Active running tests are ALWAYS shown so active work is never hidden.
    pub fn running_runs(&self) -> Vec<&Run> {
        self.runs
            .iter()
            .filter(|r| r.status == RunStatus::Running)
            .collect()
    }

    fn is_model_selected(&self, model_id: &str) -> bool {
        self.settings.active_model_ids.iter().any(|id| id == model_id)
    }

    /// Queued, finished, and needs-attention runs follow the top-bar model filter.
    pub fn queued_runs(&self) -> Vec<&Run> {
        self.runs
            .iter()
            .filter(|r| r.status == RunStatus::Queued && self.is_model_selected(&r.model_id))
            .collect()
    }

    pub fn done_runs(&self) -> Vec<&Run> {
        self.runs
            .iter()
            .filter(|r| r.status == RunStatus::Done && self.is_model_selected(&r.model_id))
            .collect()
    }

    pub fn attention_runs(&self) -> Vec<&Run> {
        self.runs
            .iter()
            .filter(|r| r.status.needs_attention() && self.is_model_selected(&r.model_id))
            .collect()
    }
}

fn split_lines(raw: &str) -> Vec<String> {
    raw.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_owned)
        .collect()
}

fn parse_env_vars(raw: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            let key = k.trim();
            if !key.is_empty() {
                map.insert(key.to_string(), v.trim().to_string());
            }
        }
    }
    map
}

fn parse_optional_pricing(
    in_s: &str,
    out_s: &str,
    cr_s: &str,
    cw_s: &str,
) -> Option<ModelPricing> {
    if in_s.trim().is_empty() && out_s.trim().is_empty() {
        return None;
    }
    Some(ModelPricing {
        input_per_million: in_s.trim().parse().unwrap_or(0.0),
        output_per_million: out_s.trim().parse().unwrap_or(0.0),
        cache_read_per_million: cr_s.trim().parse().unwrap_or(0.0),
        cache_write_per_million: cw_s.trim().parse().unwrap_or(0.0),
    })
}

pub fn format_duration(secs: u64) -> String {
    let m = secs / 60;
    let s = secs % 60;
    if m > 0 {
        format!("{m}د {s:02}ث")
    } else {
        format!("{s}ث")
    }
}

pub fn live_elapsed_seconds(run: &Run) -> u64 {
    if let Some(started) = &run.started_at {
        if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(started) {
            let delta = Utc::now().signed_duration_since(dt.with_timezone(&Utc));
            return delta.num_seconds().max(0) as u64;
        }
    }
    run.duration_seconds.unwrap_or(0)
}

pub fn status_label_ar(status: RunStatus) -> &'static str {
    match status {
        RunStatus::Queued => "في الانتظار",
        RunStatus::Running => "جارٍ التنفيذ",
        RunStatus::Done => "مكتمل",
        RunStatus::Stopped => "متوقف",
        RunStatus::Failed => "فشل",
        RunStatus::Interrupted => "انقطع",
    }
}
