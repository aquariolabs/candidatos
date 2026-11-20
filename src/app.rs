//! Janela principal: barra lateral de vagas, chat da vaga e painéis à direita.

use crate::claude::{self, Intake, RunEvent, Settings};
use crate::db::{self, Candidate, Company, ContactEvent, Db, Fact, Job, Message, Stage};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::{h_flex, v_flex, Disableable as _, Sizable as _};
use gpui_kit::assets::IconName;
use gpui_kit::*;
use gpui_kit::prelude::FluentBuilder as _;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::process::Child;
use std::sync::{Arc, Mutex};
use std::time::Duration;

// ---------------------------------------------------------------------------
// Cores (do design aprovado)
// ---------------------------------------------------------------------------
const WHITE: u32 = 0xFFFFFF;
const SIDEBAR: u32 = 0xF4F4F5;
const BORDER: u32 = 0xE4E4E7;
const BORDER_STRONG: u32 = 0xD4D4D8;
const TEXT: u32 = 0x18181B;
const MUTED: u32 = 0x52525B;
const SUBTLE: u32 = 0xA1A1AA;
const ACCENT: u32 = 0x4338CA;
const ACCENT_BG: u32 = 0xEEF2FF;
const ACCENT_BORDER: u32 = 0xC7D2FE;
const ORANGE: u32 = 0xC2410C;
const ORANGE_BG: u32 = 0xFFF7ED;
const GREEN: u32 = 0x15803D;
const GREEN_BG: u32 = 0xDCFCE7;
const AMBER: u32 = 0xB45309;
const AMBER_BG: u32 = 0xFEF3C7;
const RED: u32 = 0xB91C1C;
const RED_BG: u32 = 0xFEE2E2;

const PALETTE: &[(u32, u32)] = &[
    (0xFEF3C7, 0x78350F),
    (0xDBEAFE, 0x1E3A8A),
    (0xDCFCE7, 0x14532D),
    (0xFCE7F3, 0x831843),
    (0xEDE9FE, 0x4C1D95),
    (0xFFEDD5, 0x7C2D12),
    (0xCFFAFE, 0x164E63),
];

fn palette(id: i64) -> (u32, u32) {
    PALETTE[(id.unsigned_abs() as usize) % PALETTE.len()]
}

fn initials(name: &str) -> String {
    let clean = name.split('·').last().unwrap_or(name);
    clean
        .split_whitespace()
        .filter(|w| w.chars().next().map(|c| c.is_alphabetic()).unwrap_or(false))
        .filter(|w| w.len() > 2 || w.chars().next().map(|c| c.is_uppercase()).unwrap_or(false))
        .take(2)
        .filter_map(|w| w.chars().next())
        .flat_map(|c| c.to_uppercase())
        .collect()
}

// ---------------------------------------------------------------------------
// Estado
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GroupBy {
    Empresa,
    Data,
    Status,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Panel {
    Vaga,
    Candidatos,
    Funil,
    Contato,
}

impl Panel {
    fn title(self) -> &'static str {
        match self {
            Panel::Vaga => "Vaga",
            Panel::Candidatos => "Candidatos",
            Panel::Funil => "Funil",
            Panel::Contato => "Contato",
        }
    }
    fn icon(self) -> IconName {
        match self {
            Panel::Vaga => IconName::FileText,
            Panel::Candidatos => IconName::Sheet,
            Panel::Funil => IconName::SquareKanban,
            Panel::Contato => IconName::MessageCircle,
        }
    }
    fn width(self) -> f32 {
        match self {
            Panel::Vaga => 380.,
            Panel::Candidatos => 620.,
            Panel::Funil => 640.,
            Panel::Contato => 420.,
        }
    }
    const ALL: [Panel; 4] = [Panel::Vaga, Panel::Candidatos, Panel::Funil, Panel::Contato];
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum RunKind {
    Intake,
    Search,
    Chat,
}

struct RunState {
    kind: RunKind,
    label: String,
    steps_msg: Option<i64>,
    steps: Vec<String>,
    last_text: String,
    child: Arc<Mutex<Option<Child>>>,
}

/// Valor arrastado no funil.
#[derive(Clone)]
struct DragCandidate {
    id: i64,
    name: String,
    title: String,
}

impl Render for DragCandidate {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .w(px(200.))
            .p_2()
            .rounded_md()
            .bg(rgb(WHITE))
            .border_1()
            .border_color(rgb(ACCENT_BORDER))
            .shadow_md()
            .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(self.name.clone()))
            .child(div().text_size(px(11.)).text_color(rgb(MUTED)).truncate().child(self.title.clone()))
    }
}

pub struct CandidatosApp {
    db: Db,
    data_version: i64,
    settings: Settings,
    claude_status: Option<Result<String, String>>,

    companies: Vec<Company>,
    jobs: Vec<Job>,
    counts: BTreeMap<i64, i64>,

    selected: Option<i64>,
    preset_company: Option<i64>,
    group_by: GroupBy,
    collapsed: HashSet<i64>,
    search: Entity<InputState>,
    home_input: Entity<TextareaState>,
    job_input: Entity<TextareaState>,

    stages: Vec<Stage>,
    candidates: Vec<Candidate>,
    contacts: Vec<ContactEvent>,
    messages: Vec<Message>,

    panels: Vec<Panel>,
    focused_candidate: Option<i64>,
    pending_other: Option<(i64, String, String)>,
    confirm_delete: Option<i64>,
    runs: HashMap<i64, RunState>,
    chat_scroll: ScrollHandle,
    error: Option<String>,
    _subs: Vec<Subscription>,
}

impl CandidatosApp {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let db = Db::open().expect("não consegui abrir o banco de dados local");
        if let Err(e) = crate::seed::seed_if_empty(&db) {
            eprintln!("seed: {e:#}");
        }
        let settings = Settings::load(&db);

        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Buscar vagas ou empresas"));
        let home_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(5, 14)
                .submit_on_enter(true)
                .placeholder("Ex.: Gestor de inside sales para Belo Horizonte, gere equipe de telemarketing, 10k PJ…")
        });
        let job_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 8)
                .submit_on_enter(true)
                .placeholder("Peça algo sobre esta vaga…")
        });

        let mut subs = vec![];
        subs.push(cx.subscribe_in(&search, window, |_, _, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::Change) {
                cx.notify();
            }
        }));
        subs.push(cx.subscribe_in(&home_input, window, |this, _, ev: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { shift: false, .. } = ev {
                this.submit_home(window, cx);
            }
        }));
        subs.push(cx.subscribe_in(&job_input, window, |this, _, ev: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { shift: false, .. } = ev {
                this.submit_job(window, cx);
            }
        }));

        let mut this = Self {
            data_version: db.change_counter(),
            db,
            settings,
            claude_status: None,
            companies: vec![],
            jobs: vec![],
            counts: BTreeMap::new(),
            selected: None,
            preset_company: None,
            group_by: GroupBy::Empresa,
            collapsed: HashSet::new(),
            search,
            home_input,
            job_input,
            stages: vec![],
            candidates: vec![],
            contacts: vec![],
            messages: vec![],
            panels: vec![],
            focused_candidate: None,
            pending_other: None,
            confirm_delete: None,
            runs: HashMap::new(),
            chat_scroll: ScrollHandle::new(),
            error: None,
            _subs: subs,
        };
        this.reload();
        this.start_polling(cx);
        this.detect_claude(cx);
        this
    }

    // ---------------- dados ----------------

    fn reload(&mut self) {
        let r = (|| -> anyhow::Result<()> {
            self.companies = self.db.companies()?;
            self.jobs = self.db.jobs()?;
            self.counts = self.db.candidate_counts()?;
            if let Some(id) = self.selected {
                if self.jobs.iter().any(|j| j.id == id) {
                    self.stages = self.db.stages(id)?;
                    self.candidates = self.db.candidates(id)?;
                    self.contacts = self.db.contacts(id)?;
                    self.messages = self.db.messages(id)?;
                } else {
                    self.selected = None;
                }
            }
            Ok(())
        })();
        if let Err(e) = r {
            self.error = Some(format!("{e:#}"));
        }
        self.data_version = self.db.change_counter();
    }

    /// Recarrega quando o Claude Code grava algo pelo `candidatos api`.
    fn start_polling(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(700)).await;
            let alive = this.update(cx, |this, cx| {
                if this.db.change_counter() != this.data_version {
                    this.reload();
                    cx.notify();
                }
            });
            if alive.is_err() {
                break;
            }
        })
        .detach();
    }

    fn detect_claude(&mut self, cx: &mut Context<Self>) {
        let settings = self.settings.clone();
        let task = cx.background_executor().spawn(async move { claude::detect(&settings) });
        cx.spawn(async move |this, cx| {
            let found = task.await;
            let _ = this.update(cx, |this, cx| {
                this.claude_status = Some(match found {
                    Some((_, v)) => Ok(v),
                    None => Err("Claude Code não encontrado".into()),
                });
                cx.notify();
            });
        })
        .detach();
    }

    fn job(&self) -> Option<&Job> {
        let id = self.selected?;
        self.jobs.iter().find(|j| j.id == id)
    }

    fn company_name(&self, id: Option<i64>) -> Option<String> {
        let id = id?;
        self.companies.iter().find(|c| c.id == id).map(|c| c.name.clone())
    }

    fn select_job(&mut self, id: Option<i64>, window: &mut Window, cx: &mut Context<Self>) {
        self.selected = id;
        self.confirm_delete = None;
        self.focused_candidate = None;
        if id.is_some() {
            self.preset_company = None;
            if self.panels.is_empty() {
                self.panels = vec![Panel::Vaga];
            }
        }
        self.reload();
        self.chat_scroll.scroll_to_bottom();
        match id {
            Some(_) => self.job_input.update(cx, |s, cx| s.focus(window, cx)),
            None => self.home_input.update(cx, |s, cx| s.focus(window, cx)),
        }
        cx.notify();
    }

    fn toggle_panel(&mut self, p: Panel, cx: &mut Context<Self>) {
        if let Some(i) = self.panels.iter().position(|x| *x == p) {
            self.panels.remove(i);
        } else {
            self.panels.push(p);
        }
        cx.notify();
    }

    fn open_panel(&mut self, p: Panel) {
        if !self.panels.contains(&p) {
            self.panels.push(p);
        }
    }

    fn say(&mut self, job_id: i64, role: &str, body: &str) {
        let _ = self.db.add_message(job_id, role, body);
        self.chat_scroll.scroll_to_bottom();
    }

    // ---------------- Claude Code ----------------

    fn spawn_run(&mut self, job_id: i64, kind: RunKind, label: &str, prompt: String, browser: bool, cx: &mut Context<Self>) {
        let (tx, rx) = smol::channel::unbounded::<RunEvent>();
        let child: Arc<Mutex<Option<Child>>> = Arc::new(Mutex::new(None));
        let settings = self.settings.clone();
        let child_for_thread = child.clone();
        std::thread::spawn(move || {
            claude::run(&settings, &prompt, browser, &child_for_thread, |ev| {
                let _ = tx.send_blocking(ev);
            });
        });
        self.runs.insert(
            job_id,
            RunState { kind, label: label.to_string(), steps_msg: None, steps: vec![], last_text: String::new(), child },
        );
        cx.spawn(async move |this, cx| {
            while let Ok(ev) = rx.recv().await {
                let done = matches!(ev, RunEvent::Done { .. });
                if this.update(cx, |this, cx| this.on_run_event(job_id, ev, cx)).is_err() || done {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    fn stop_run(&mut self, job_id: i64, cx: &mut Context<Self>) {
        if let Some(run) = self.runs.get(&job_id) {
            if let Ok(mut guard) = run.child.lock() {
                if let Some(child) = guard.as_mut() {
                    let _ = child.kill();
                }
            }
        }
        cx.notify();
    }

    fn on_run_event(&mut self, job_id: i64, ev: RunEvent, cx: &mut Context<Self>) {
        let Some(run) = self.runs.get_mut(&job_id) else { return };
        let kind = run.kind;
        match ev {
            RunEvent::Text(t) => {
                if kind != RunKind::Intake {
                    run.steps_msg = None;
                    run.steps.clear();
                    run.last_text = t.clone();
                    let _ = self.db.add_message(job_id, "assistant", &t);
                }
            }
            RunEvent::Tool(t) => {
                run.label = t.clone();
                if kind != RunKind::Intake {
                    run.steps.push(t);
                    let body = run.steps.join("\n");
                    match run.steps_msg {
                        Some(id) => {
                            let _ = self.db.update_message(id, &body);
                        }
                        None => {
                            run.steps_msg = self.db.add_message(job_id, "tool", &body).ok();
                        }
                    }
                }
            }
            RunEvent::Done { ok, result } => {
                let last_text = run.last_text.clone();
                self.runs.remove(&job_id);
                match kind {
                    RunKind::Intake => {
                        let intake = if ok {
                            claude::extract_json(&result).and_then(|v| serde_json::from_value::<Intake>(v).ok())
                        } else {
                            None
                        };
                        let description = self.db.job(job_id).ok().flatten().map(|j| j.description).unwrap_or_default();
                        let intake = match intake {
                            Some(i) if !i.questions.is_empty() => i,
                            _ => {
                                let mut i = claude::fallback_intake(&description, &self.companies);
                                if !ok {
                                    i.intro = format!(
                                        "Não consegui falar com o Claude Code ({}), então vou usar perguntas padrão. {}",
                                        result.chars().take(160).collect::<String>(),
                                        i.intro
                                    );
                                }
                                i
                            }
                        };
                        self.apply_intake(job_id, intake);
                    }
                    RunKind::Search | RunKind::Chat => {
                        if kind == RunKind::Search {
                            let _ = self.db.set_job_status(job_id, "ativa");
                        }
                        if !ok {
                            let _ = self.db.add_message(job_id, "error", &result);
                        } else if !result.trim().is_empty() && result.trim() != last_text.trim() {
                            let _ = self.db.add_message(job_id, "assistant", result.trim());
                        }
                    }
                }
            }
        }
        self.reload();
        if self.selected == Some(job_id) {
            self.chat_scroll.scroll_to_bottom();
        }
        cx.notify();
    }

    // ---------------- fluxo de nova vaga ----------------

    fn submit_home(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.home_input.read(cx).value().trim().to_string();
        if text.is_empty() {
            return;
        }
        self.home_input.update(cx, |s, cx| s.set_value("", window, cx));
        let job_id = match self.db.create_job(&text, self.preset_company) {
            Ok(id) => id,
            Err(e) => {
                self.error = Some(format!("{e:#}"));
                cx.notify();
                return;
            }
        };
        let _ = self.db.add_message(job_id, "user", &text);
        self.panels = vec![Panel::Vaga];
        self.select_job(Some(job_id), window, cx);
        let prompt = claude::intake_prompt(&text, &self.companies);
        self.spawn_run(job_id, RunKind::Intake, "Lendo a vaga", prompt, false, cx);
    }

    fn apply_intake(&mut self, job_id: i64, intake: Intake) {
        let Ok(Some(mut job)) = self.db.job(job_id) else { return };
        if !intake.title.trim().is_empty() {
            job.title = intake.title.trim().to_string();
        }
        if job.title.is_empty() {
            job.title = "Nova vaga".into();
        }
        if !intake.location.trim().is_empty() {
            job.location = intake.location.trim().to_string();
        }
        if job.company_id.is_none() {
            if let Some(c) = intake.company.as_deref().filter(|c| !c.trim().is_empty()) {
                job.company_id = self.db.company_by_name(c).ok();
            }
        }
        let mut facts: Vec<Fact> = intake.known.clone();
        for q in &intake.questions {
            let key = if q.key.is_empty() { q.label.clone() } else { q.key.clone() };
            if facts.iter().any(|f| f.label == key) {
                continue;
            }
            let value = if key == "Empresa" {
                self.company_name(job.company_id)
            } else {
                None
            };
            facts.push(Fact { label: key, value });
        }
        job.facts = facts;
        if job.columns.is_empty() {
            job.columns = intake.columns.clone();
        }
        let _ = self.db.save_job(&job);
        let _ = self
            .db
            .add_message(job_id, "questions", &serde_json::to_string(&intake).unwrap_or_default());
    }

    fn answer(&mut self, job_id: i64, key: &str, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(Some(mut job)) = self.db.job(job_id) else { return };
        if key == "Empresa" && db::normalize(value) == "nova empresa" {
            self.ask_other(job_id, key, "Qual o nome da empresa?", window, cx);
            return;
        }
        match key {
            "Empresa" => job.company_id = self.db.company_by_name(value).ok(),
            "Quantidade" => {
                if let Some(n) = value.split(|c: char| !c.is_ascii_digit()).find(|s| !s.is_empty()).and_then(|s| s.parse().ok()) {
                    job.target_count = n;
                }
            }
            "Local" => job.location = value.to_string(),
            "Cargo" => job.title = value.to_string(),
            _ => {}
        }
        match job.facts.iter_mut().find(|f| f.label == key) {
            Some(f) => f.value = Some(value.to_string()),
            None => job.facts.push(Fact { label: key.to_string(), value: Some(value.to_string()) }),
        }
        let _ = self.db.save_job(&job);
        self.reload();
        cx.notify();
    }

    fn ask_other(&mut self, job_id: i64, key: &str, label: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.pending_other = Some((job_id, key.to_string(), label.to_string()));
        let placeholder = format!("Responda: {label}");
        self.job_input.update(cx, |s, cx| {
            s.set_placeholder(placeholder, window, cx);
            s.focus(window, cx);
        });
        cx.notify();
    }

    fn clear_other(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pending_other = None;
        self.job_input
            .update(cx, |s, cx| s.set_placeholder("Peça algo sobre esta vaga…", window, cx));
    }

    fn start_search(&mut self, job_id: i64, cx: &mut Context<Self>) {
        if self.runs.contains_key(&job_id) {
            return;
        }
        let Ok(Some(job)) = self.db.job(job_id) else { return };
        let _ = self.db.set_job_status(job_id, "buscando");
        self.say(
            job_id,
            "assistant",
            "Cadastrei a vaga e comecei a busca no Sales Navigator. Os candidatos aparecem na planilha e no funil conforme eu encontro.",
        );
        self.open_panel(Panel::Candidatos);
        self.open_panel(Panel::Funil);
        let company = self.company_name(job.company_id);
        let prompt = claude::search_prompt(&job, company.as_deref());
        self.spawn_run(job_id, RunKind::Search, "Abrindo o Sales Navigator", prompt, true, cx);
        self.reload();
    }

    fn submit_job(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(job_id) = self.selected else { return };
        let text = self.job_input.read(cx).value().trim().to_string();
        if text.is_empty() {
            return;
        }
        self.job_input.update(cx, |s, cx| s.set_value("", window, cx));
        let _ = self.db.add_message(job_id, "user", &text);
        self.chat_scroll.scroll_to_bottom();

        if let Some((jid, key, _)) = self.pending_other.clone() {
            if jid == job_id {
                self.clear_other(window, cx);
                self.answer(job_id, &key, &text, window, cx);
                return;
            }
        }

        let Some(job) = self.job().cloned() else { return };
        if job.status == "rascunho" {
            let n = db::normalize(&text);
            if n.contains("buscar") || n.contains("pode ir") || n.contains("comeca") || n.contains("comece") {
                self.start_search(job_id, cx);
            } else {
                let mut job = job;
                job.description = format!("{}\n\n{}", job.description.trim(), text);
                let _ = self.db.save_job(&job);
                self.say(job_id, "assistant", "Anotei na descrição da vaga. Quando quiser, clique em \"Cadastrar e buscar agora\" ou escreva \"pode buscar\".");
            }
            self.reload();
            cx.notify();
            return;
        }

        if let Some(reply) = self.try_local_command(job_id, &text) {
            self.say(job_id, "assistant", &reply);
            self.reload();
            cx.notify();
            return;
        }

        if self.runs.contains_key(&job_id) {
            self.say(job_id, "assistant", "Ainda estou trabalhando nesta vaga. Quando eu terminar, mando sua mensagem para o Claude Code (ou clique em Parar).");
            self.reload();
            cx.notify();
            return;
        }

        let history: Vec<(String, String)> = self
            .messages
            .iter()
            .filter(|m| m.role == "user" || m.role == "assistant")
            .map(|m| (m.role.clone(), m.body.clone()))
            .collect();
        let company = self.company_name(job.company_id);
        let prompt = claude::chat_prompt(&job, company.as_deref(), &self.stages, &self.candidates, &history, &text);
        let n = db::normalize(&text);
        let browser = !(n.starts_with("mov") || n.contains("etapa"));
        self.spawn_run(job_id, RunKind::Chat, "Pensando", prompt, browser, cx);
        self.reload();
        cx.notify();
    }

    /// Comandos simples que o app resolve sem chamar o Claude Code.
    fn try_local_command(&mut self, job_id: i64, text: &str) -> Option<String> {
        let t = text.trim().trim_end_matches('.');
        let n = db::normalize(t);
        for prefix in ["nova etapa", "adicionar etapa", "adicione a etapa", "adicione etapa", "criar etapa", "crie a etapa", "crie etapa", "cria etapa"] {
            if n.starts_with(prefix) {
                let name = t[prefix.len()..].trim().trim_start_matches(':').trim().trim_matches('"');
                if name.is_empty() {
                    return None;
                }
                return Some(match self.db.add_stage(job_id, name, None) {
                    Ok(_) => format!("Criei a etapa \"{name}\" no funil."),
                    Err(e) => format!("Não consegui criar a etapa: {e}"),
                });
            }
        }
        for prefix in ["remover etapa", "remova a etapa", "remova etapa", "apagar etapa", "apague a etapa"] {
            if n.starts_with(prefix) {
                let name = t[prefix.len()..].trim().trim_matches('"');
                return Some(match self.db.remove_stage(job_id, name) {
                    Ok(true) => format!("Removi a etapa \"{name}\". Quem estava nela voltou para a primeira etapa."),
                    _ => format!("Não achei a etapa \"{name}\"."),
                });
            }
        }
        for prefix in ["mover ", "mova ", "move "] {
            if n.starts_with(prefix) {
                let rest = &t[prefix.len()..];
                let rn = db::normalize(rest);
                let idx = rn.rfind(" para ")?;
                // índices em `rn` batem com `rest` só se não houver acentos multibyte; recalcula pelo texto original
                let split_at = rest.char_indices().nth(rn[..idx].chars().count()).map(|(i, _)| i)?;
                let who = rest[..split_at].trim().trim_start_matches("o ").trim_start_matches("a ");
                let stage = rest[split_at..].trim().trim_start_matches("para").trim().trim_start_matches("a etapa").trim().trim_matches('"');
                let cand = self.db.find_candidate(job_id, who).ok().flatten()?;
                let st = self.db.stage_by_name(job_id, stage).ok().flatten()?;
                let _ = self.db.move_candidate(cand.id, st.id);
                return Some(format!("Movi {} para \"{}\".", cand.name, st.name));
            }
        }
        None
    }

    fn delete_job(&mut self, job_id: i64, window: &mut Window, cx: &mut Context<Self>) {
        if self.confirm_delete != Some(job_id) {
            self.confirm_delete = Some(job_id);
            cx.notify();
            return;
        }
        self.stop_run(job_id, cx);
        self.runs.remove(&job_id);
        let _ = self.db.delete_job(job_id);
        self.select_job(None, window, cx);
    }

    fn move_candidate(&mut self, cand: i64, stage: i64, cx: &mut Context<Self>) {
        let _ = self.db.move_candidate(cand, stage);
        self.reload();
        cx.notify();
    }
}

// ---------------------------------------------------------------------------
// Render
// ---------------------------------------------------------------------------

fn label_small(text: impl Into<SharedString>) -> Div {
    div().text_size(px(11.)).text_color(rgb(MUTED)).child(text.into())
}

fn chip(id: impl Into<ElementId>, text: impl Into<SharedString>, selected: bool) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(30.))
        .px_3()
        .flex()
        .items_center()
        .rounded_full()
        .text_size(px(13.))
        .cursor_pointer()
        .border_1()
        .when(selected, |d| d.bg(rgb(TEXT)).text_color(rgb(WHITE)).border_color(rgb(TEXT)))
        .when(!selected, |d| {
            d.bg(rgb(WHITE))
                .text_color(rgb(TEXT))
                .border_color(rgb(BORDER))
                .hover(|s| s.bg(rgb(SIDEBAR)))
        })
        .child(text.into())
}

fn candidate_avatar(c: &Candidate, size: f32) -> AnyElement {
    if let Some(p) = c.photo_path.as_ref().filter(|p| std::path::Path::new(p).exists()) {
        return img(PathBuf::from(p))
            .size(px(size))
            .rounded_full()
            .flex_none()
            .into_any_element();
    }
    let (bg, fg) = palette(c.id);
    div()
        .size(px(size))
        .flex_none()
        .rounded_full()
        .bg(rgb(bg))
        .text_color(rgb(fg))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px((size * 0.38).max(9.)))
        .font_weight(FontWeight::SEMIBOLD)
        .child(initials(&c.name))
        .into_any_element()
}

fn company_badge(id: i64, name: &str) -> Div {
    let (bg, fg) = palette(id);
    div()
        .size(px(22.))
        .flex_none()
        .rounded(px(6.))
        .bg(rgb(bg))
        .text_color(rgb(fg))
        .text_size(px(10.))
        .font_weight(FontWeight::BOLD)
        .flex()
        .items_center()
        .justify_center()
        .child(initials(name))
}

fn status_label(status: &str) -> &'static str {
    match status {
        "rascunho" => "Rascunho",
        "buscando" => "Buscando",
        "ativa" => "Ativa",
        "pausada" => "Pausada",
        _ => "Ativa",
    }
}

fn status_pill(status: &str) -> Div {
    let (bg, fg) = match status {
        "rascunho" => (AMBER_BG, AMBER),
        "buscando" => (ACCENT_BG, ACCENT),
        "pausada" => (SIDEBAR, MUTED),
        _ => (GREEN_BG, GREEN),
    };
    div()
        .px_2()
        .py(px(2.))
        .rounded_full()
        .bg(rgb(bg))
        .text_color(rgb(fg))
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(status_label(status))
}

fn channel_label(ch: &str) -> &'static str {
    match ch {
        "email" => "E-mail",
        "whatsapp" => "WhatsApp",
        "telefone" => "Telefone",
        _ => "LinkedIn",
    }
}

fn short_time(at: &str) -> String {
    // "2026-11-20 15:04:05" -> "20/11 15:04"
    if at.len() >= 16 {
        format!("{}/{} {}", &at[8..10], &at[5..7], &at[11..16])
    } else {
        at.to_string()
    }
}

impl CandidatosApp {
    fn render_sidebar(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let query = db::normalize(&self.search.read(cx).value());
        let jobs: Vec<Job> = self
            .jobs
            .iter()
            .filter(|j| {
                query.is_empty()
                    || db::normalize(&j.title).contains(&query)
                    || db::normalize(&self.company_name(j.company_id).unwrap_or_default()).contains(&query)
            })
            .cloned()
            .collect();

        // Grupos: (chave, título, id da empresa se houver, vagas)
        let mut groups: Vec<(i64, String, Option<i64>, Vec<Job>)> = vec![];
        match self.group_by {
            GroupBy::Empresa => {
                for c in &self.companies {
                    let js: Vec<Job> = jobs.iter().filter(|j| j.company_id == Some(c.id)).cloned().collect();
                    if !js.is_empty() || query.is_empty() {
                        groups.push((c.id, c.name.clone(), Some(c.id), js));
                    }
                }
                let none: Vec<Job> = jobs.iter().filter(|j| j.company_id.is_none()).cloned().collect();
                if !none.is_empty() {
                    groups.push((-1, "Sem empresa".into(), None, none));
                }
            }
            GroupBy::Data => {
                let today = chrono::Local::now().date_naive();
                let mut buckets: [(i64, &str, Vec<Job>); 3] =
                    [(-10, "Hoje", vec![]), (-11, "Últimos 7 dias", vec![]), (-12, "Mais antigas", vec![])];
                for j in &jobs {
                    let d = chrono::NaiveDate::parse_from_str(j.created_at.get(..10).unwrap_or(""), "%Y-%m-%d").unwrap_or(today);
                    let age = (today - d).num_days();
                    let i = if age <= 0 { 0 } else if age <= 7 { 1 } else { 2 };
                    buckets[i].2.push(j.clone());
                }
                for (k, t, js) in buckets {
                    if !js.is_empty() {
                        groups.push((k, t.to_string(), None, js));
                    }
                }
            }
            GroupBy::Status => {
                for (k, s) in [(-20, "rascunho"), (-21, "buscando"), (-22, "ativa"), (-23, "pausada")] {
                    let js: Vec<Job> = jobs.iter().filter(|j| j.status == s).cloned().collect();
                    if !js.is_empty() {
                        groups.push((k, status_label(s).to_string(), None, js));
                    }
                }
            }
        }

        let group_by = self.group_by;
        let seg = |label: &'static str, g: GroupBy, cx: &mut Context<Self>| {
            let active = group_by == g;
            div()
                .id(label)
                .flex_1()
                .h(px(26.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .text_size(px(12.))
                .cursor_pointer()
                .when(active, |d| d.bg(rgb(WHITE)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(TEXT)).shadow_xs())
                .when(!active, |d| d.text_color(rgb(MUTED)).font_weight(FontWeight::MEDIUM))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.group_by = g;
                    cx.notify();
                }))
                .child(label)
        };

        let mut list = v_flex().gap(px(2.));
        for (key, title, company_id, js) in groups {
            let collapsed = self.collapsed.contains(&key);
            let header = h_flex()
                .id(("group", key as u64))
                .gap_2()
                .pt_3()
                .pb_1()
                .px_1()
                .items_center()
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    if !this.collapsed.remove(&key) {
                        this.collapsed.insert(key);
                    }
                    cx.notify();
                }))
                .child(
                    div()
                        .text_color(rgb(MUTED))
                        .child(if collapsed { IconName::ChevronRight } else { IconName::ChevronDown }),
                )
                .when_some(company_id, |d, id| d.child(company_badge(id, &title)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .truncate()
                        .child(title.clone()),
                )
                .child(label_small(js.len().to_string()))
                .when_some(company_id, |d, id| {
                    d.child(
                        div()
                            .id(("new-in", id as u64))
                            .size(px(22.))
                            .rounded(px(6.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(rgb(MUTED))
                            .hover(|s| s.bg(rgb(BORDER)))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.select_job(None, window, cx);
                                this.preset_company = Some(id);
                                cx.notify();
                            }))
                            .child(IconName::Plus),
                    )
                });
            list = list.child(header);
            if collapsed {
                continue;
            }
            for j in js {
                let selected = self.selected == Some(j.id);
                let running = self.runs.contains_key(&j.id);
                let count = self.counts.get(&j.id).copied().unwrap_or(0);
                let mut sub = vec![];
                if !j.location.is_empty() {
                    sub.push(j.location.split(',').next().unwrap_or("").trim().to_string());
                }
                if running {
                    sub.push(if j.status == "rascunho" { "lendo a vaga…".into() } else { "buscando…".into() });
                } else if j.status == "rascunho" {
                    sub.push("rascunho".into());
                } else {
                    sub.push(format!("{count} candidatos"));
                }
                if group_by != GroupBy::Empresa {
                    if let Some(c) = self.company_name(j.company_id) {
                        sub.insert(0, c);
                    }
                }
                let id = j.id;
                list = list.child(
                    h_flex()
                        .id(("job", id as u64))
                        .gap_2()
                        .py(px(7.))
                        .pr(px(10.))
                        .pl(px(if group_by == GroupBy::Empresa { 36. } else { 30. }))
                        .rounded_lg()
                        .cursor_pointer()
                        .when(selected, |d| d.bg(rgb(WHITE)).shadow_xs())
                        .when(!selected, |d| d.hover(|s| s.bg(rgb(BORDER))))
                        .on_click(cx.listener(move |this, _, window, cx| this.select_job(Some(id), window, cx)))
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .truncate()
                                        .child(if j.title.is_empty() { "Nova vaga".to_string() } else { j.title.clone() }),
                                )
                                .child(label_small(sub.join(" · ")).truncate()),
                        )
                        .when(running, |d| d.child(div().text_color(rgb(ACCENT)).child(IconName::LoaderCircle))),
                );
            }
        }
        if self.jobs.is_empty() {
            list = list.child(div().p_3().text_size(px(12.)).text_color(rgb(MUTED)).child("Nenhuma vaga ainda. Cole uma vaga ao lado para começar."));
        }

        let status = match &self.claude_status {
            None => ("Procurando Claude Code…".to_string(), MUTED),
            Some(Ok(v)) => (format!("Claude Code {v}"), GREEN),
            Some(Err(e)) => (e.clone(), RED),
        };

        v_flex()
            .w(px(272.))
            .flex_none()
            .h_full()
            .bg(rgb(SIDEBAR))
            .border_r_1()
            .border_color(rgb(BORDER))
            .p_3()
            .gap_2()
            .child(
                h_flex()
                    .id("nova-vaga")
                    .h(px(40.))
                    .px_3()
                    .gap_2()
                    .rounded_lg()
                    .bg(rgb(WHITE))
                    .border_1()
                    .border_color(rgb(BORDER))
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(0xFAFAFA)))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.select_job(None, window, cx);
                        this.preset_company = None;
                    }))
                    .child(IconName::Plus)
                    .child("Nova vaga"),
            )
            .child(
                Input::new(&self.search)
                    .small()
                    .appearance(false)
                    .prefix(div().text_color(rgb(MUTED)).child(IconName::Search)),
            )
            .child(
                v_flex()
                    .gap(px(6.))
                    .child(div().px_1().text_size(px(11.)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(MUTED)).child("Organizar vagas por"))
                    .child(
                        h_flex()
                            .gap(px(2.))
                            .p(px(3.))
                            .bg(rgb(BORDER))
                            .rounded_lg()
                            .child(seg("Empresa", GroupBy::Empresa, cx))
                            .child(seg("Data", GroupBy::Data, cx))
                            .child(seg("Status", GroupBy::Status, cx)),
                    ),
            )
            .child(div().id("job-list").flex_1().min_h_0().overflow_y_scroll().child(list))
            .child(
                h_flex()
                    .gap_2()
                    .pt_2()
                    .border_t_1()
                    .border_color(rgb(BORDER))
                    .child(div().size(px(8.)).rounded_full().bg(rgb(status.1)))
                    .child(div().flex_1().min_w_0().truncate().text_size(px(11.)).text_color(rgb(MUTED)).child(status.0)),
            )
    }

    fn render_home(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let preset = self.preset_company.and_then(|id| self.company_name(Some(id)).map(|n| (id, n)));
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .p_10()
            .child(
                v_flex()
                    .w_full()
                    .max_w(px(720.))
                    .gap_5()
                    .child(
                        v_flex()
                            .items_center()
                            .gap(px(10.))
                            .child(
                                div()
                                    .size(px(40.))
                                    .rounded(px(10.))
                                    .bg(rgb(ORANGE_BG))
                                    .text_color(rgb(ORANGE))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(IconName::Asterisk),
                            )
                            .child(div().text_size(px(30.)).font_weight(FontWeight::SEMIBOLD).child("Qual vaga vamos preencher?"))
                            .child(
                                div()
                                    .text_size(px(15.))
                                    .text_color(rgb(MUTED))
                                    .child("Cole a vaga do jeito que você tiver. Eu pergunto o que faltar e depois busco os candidatos."),
                            ),
                    )
                    .child(
                        v_flex()
                            .gap_2()
                            .p_3()
                            .rounded(px(16.))
                            .border_1()
                            .border_color(rgb(BORDER_STRONG))
                            .bg(rgb(WHITE))
                            .shadow_xs()
                            .child(Textarea::new(&self.home_input).appearance(false))
                            .child(
                                h_flex()
                                    .justify_between()
                                    .items_center()
                                    .child(match &preset {
                                        Some((_, name)) => h_flex()
                                            .id("preset")
                                            .gap_1()
                                            .px_2()
                                            .py_1()
                                            .rounded_md()
                                            .bg(rgb(SIDEBAR))
                                            .text_size(px(12.))
                                            .cursor_pointer()
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.preset_company = None;
                                                cx.notify();
                                            }))
                                            .child(format!("Empresa: {name}"))
                                            .child(div().text_color(rgb(MUTED)).child(IconName::X))
                                            .into_any_element(),
                                        None => label_small("Enter envia · Shift+Enter quebra linha").into_any_element(),
                                    })
                                    .child(
                                        Button::new("enviar-vaga")
                                            .icon(IconName::ArrowUp)
                                            .primary()
                                            .on_click(cx.listener(|this, _, window, cx| this.submit_home(window, cx))),
                                    ),
                            ),
                    ),
            )
    }

    fn render_job(&mut self, job: Job, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let job_id = job.id;
        let company = self.company_name(job.company_id);
        let run_label = self.runs.get(&job_id).map(|r| r.label.clone());
        let mut subtitle = vec![];
        if let Some(c) = &company {
            subtitle.push(c.clone());
        }
        subtitle.push(match (&run_label, job.status.as_str()) {
            (Some(_), "rascunho") => "Rascunho · lendo a vaga".to_string(),
            (_, "rascunho") => "Rascunho · respondendo perguntas".to_string(),
            (Some(_), _) => "Buscando candidatos".to_string(),
            _ => format!("{} candidatos", self.candidates.len()),
        });

        // Com painéis largos abertos, a barra mostra só os ícones.
        let panels_w: f32 = self.panels.iter().map(|p| p.width()).sum();
        let compact = panels_w > 650.;
        let mut toolbar = h_flex().gap(px(6.));
        for p in Panel::ALL {
            let on = self.panels.contains(&p);
            toolbar = toolbar.child(
                h_flex()
                    .id(p.title())
                    .gap(px(6.))
                    .h(px(30.))
                    .px(px(10.))
                    .rounded_lg()
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .cursor_pointer()
                    .border_1()
                    .when(on, |d| d.bg(rgb(ACCENT_BG)).text_color(rgb(ACCENT)).border_color(rgb(ACCENT_BORDER)))
                    .when(!on, |d| d.bg(rgb(WHITE)).text_color(rgb(MUTED)).border_color(rgb(BORDER)).hover(|s| s.bg(rgb(SIDEBAR))))
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_panel(p, cx)))
                    .child(p.icon())
                    .when(!compact, |d| d.child(p.title())),
            );
        }
        let confirming = self.confirm_delete == Some(job_id);
        toolbar = toolbar.child(
            Button::new("excluir")
                .small()
                .ghost()
                .when(confirming, |b| b.danger().label("Confirmar exclusão"))
                .icon(IconName::Trash)
                .tooltip("Excluir vaga")
                .on_click(cx.listener(move |this, _, window, cx| this.delete_job(job_id, window, cx))),
        );

        let header = h_flex()
            .h(px(56.))
            .flex_none()
            .px_5()
            .gap_3()
            .justify_between()
            .border_b_1()
            .border_color(rgb(BORDER))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).truncate().child(if job.title.is_empty() { "Nova vaga".to_string() } else { job.title.clone() }))
                    .child(label_small(subtitle.join(" · ")).text_size(px(12.)).truncate()),
            )
            .child(toolbar.flex_none());

        // Mensagens
        let mut chat = v_flex().gap_5().px_6().pt_6().pb_2();
        let msgs = self.messages.clone();
        for m in &msgs {
            chat = chat.child(self.render_message(m, &job, cx));
        }
        if let Some(label) = &run_label {
            chat = chat.child(
                h_flex()
                    .gap_3()
                    .items_center()
                    .child(div().text_color(rgb(ACCENT)).child(IconName::LoaderCircle))
                    .child(div().flex_1().text_size(px(13.)).text_color(rgb(MUTED)).child(format!("{label}…")))
                    .child(
                        Button::new("parar")
                            .small()
                            .outline()
                            .label("Parar")
                            .on_click(cx.listener(move |this, _, _, cx| this.stop_run(job_id, cx))),
                    ),
            );
        }

        let pending = self.pending_other.as_ref().filter(|p| p.0 == job_id).map(|p| p.2.clone());

        let composer = div().px_5().pb_4().pt_3().child(
            v_flex()
                .gap_2()
                .p_3()
                .rounded(px(16.))
                .border_1()
                .border_color(rgb(if pending.is_some() { ACCENT_BORDER } else { BORDER_STRONG }))
                .bg(rgb(WHITE))
                .shadow_xs()
                .when_some(pending, |d, label| {
                    d.child(
                        h_flex()
                            .gap_2()
                            .child(div().flex_1().text_size(px(12.)).text_color(rgb(ACCENT)).child(format!("Respondendo: {label}")))
                            .child(
                                Button::new("cancelar-resposta")
                                    .xsmall()
                                    .ghost()
                                    .label("Cancelar")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.clear_other(window, cx);
                                        cx.notify();
                                    })),
                            ),
                    )
                })
                .child(Textarea::new(&self.job_input).appearance(false))
                .child(
                    h_flex()
                        .gap_2()
                        .justify_between()
                        .child(label_small("Ex.: \"nova etapa Teste prático\", \"mover Ana para Aprovado\", \"entre em contato com os aprovados\"").flex_1().min_w_0().truncate())
                        .child(
                            Button::new("enviar")
                                .icon(IconName::ArrowUp)
                                .primary()
                                .on_click(cx.listener(|this, _, window, cx| this.submit_job(window, cx))),
                        ),
                ),
        );

        v_flex()
            .flex_1()
            .min_w(px(380.))
            .h_full()
            .child(header)
            .child(
                div()
                    .id("chat")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.chat_scroll)
                    .child(chat),
            )
            .child(composer)
    }

    fn render_message(&mut self, m: &Message, job: &Job, cx: &mut Context<Self>) -> AnyElement {
        let claude_icon = || {
            div()
                .size(px(24.))
                .flex_none()
                .rounded(px(6.))
                .bg(rgb(ORANGE_BG))
                .text_color(rgb(ORANGE))
                .flex()
                .items_center()
                .justify_center()
                .child(IconName::Asterisk)
        };
        match m.role.as_str() {
            "user" => h_flex()
                .justify_end()
                .child(
                    div()
                        .max_w(relative(0.82))
                        .bg(rgb(SIDEBAR))
                        .rounded(px(14.))
                        .px(px(14.))
                        .py(px(10.))
                        .text_size(px(14.))
                        .line_height(relative(1.5))
                        .child(m.body.clone()),
                )
                .into_any_element(),
            "assistant" => h_flex()
                .gap_3()
                .items_start()
                .child(claude_icon())
                .child(div().flex_1().min_w_0().text_size(px(14.)).line_height(relative(1.55)).child(m.body.clone()))
                .into_any_element(),
            "error" => h_flex()
                .gap_3()
                .items_start()
                .child(claude_icon())
                .child(
                    div()
                        .flex_1()
                        .p_3()
                        .rounded_lg()
                        .bg(rgb(RED_BG))
                        .text_color(rgb(RED))
                        .text_size(px(13.))
                        .child(m.body.clone()),
                )
                .into_any_element(),
            "tool" => {
                let steps: Vec<&str> = m.body.lines().collect();
                let total = steps.len();
                let shown = steps.iter().rev().take(6).rev().cloned().collect::<Vec<_>>();
                let mut card = v_flex()
                    .ml(px(36.))
                    .gap_1()
                    .p_3()
                    .rounded_lg()
                    .border_1()
                    .border_color(rgb(BORDER))
                    .child(label_small(format!("{total} passos")).font_weight(FontWeight::SEMIBOLD));
                for s in shown {
                    card = card.child(
                        h_flex()
                            .gap_2()
                            .text_size(px(12.))
                            .text_color(rgb(MUTED))
                            .child(div().size(px(6.)).rounded_full().bg(rgb(SUBTLE)))
                            .child(div().truncate().child(s.to_string())),
                    );
                }
                card.into_any_element()
            }
            "questions" => self.render_questions(m, job, cx),
            _ => label_small(m.body.clone()).into_any_element(),
        }
    }

    fn render_questions(&mut self, m: &Message, job: &Job, cx: &mut Context<Self>) -> AnyElement {
        let Ok(intake) = serde_json::from_str::<Intake>(&m.body) else {
            return div().into_any_element();
        };
        let job_id = job.id;
        let mut card = v_flex().px(px(14.)).pb(px(14.)).pt_1().rounded_xl().border_1().border_color(rgb(BORDER));
        for (qi, q) in intake.questions.iter().enumerate() {
            let key = if q.key.is_empty() { q.label.clone() } else { q.key.clone() };
            let current = job.facts.iter().find(|f| f.label == key).and_then(|f| f.value.clone());
            let mut chips = h_flex().flex_wrap().gap(px(6.)).pl(px(18.));
            let mut options = q.options.clone();
            if key == "Empresa" {
                for c in &self.companies {
                    if !options.contains(&c.name) && options.len() < 5 {
                        options.insert(0, c.name.clone());
                    }
                }
                if !options.iter().any(|o| db::normalize(o) == "nova empresa") {
                    options.push("Nova empresa".into());
                }
            }
            if let Some(cur) = &current {
                if !options.contains(cur) {
                    options.push(cur.clone());
                }
            }
            for (oi, opt) in options.iter().enumerate() {
                let selected = current.as_deref() == Some(opt.as_str());
                let key2 = key.clone();
                let opt2 = opt.clone();
                chips = chips.child(
                    chip(SharedString::from(format!("q{}-{qi}-{oi}", m.id)), opt.clone(), selected)
                        .on_click(cx.listener(move |this, _, window, cx| this.answer(job_id, &key2, &opt2, window, cx))),
                );
            }
            let key3 = key.clone();
            let label3 = q.label.clone();
            chips = chips.child(
                div()
                    .id(SharedString::from(format!("q{}-{qi}-other", m.id)))
                    .h(px(30.))
                    .px_3()
                    .flex()
                    .items_center()
                    .rounded_full()
                    .text_size(px(13.))
                    .text_color(rgb(MUTED))
                    .border_1()
                    .border_dashed()
                    .border_color(rgb(SUBTLE))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, window, cx| this.ask_other(job_id, &key3, &label3, window, cx)))
                    .child("Outra resposta"),
            );
            card = card.child(
                v_flex()
                    .gap_2()
                    .py_3()
                    .when(qi > 0, |d| d.border_t_1().border_color(rgb(BORDER)))
                    .child(
                        h_flex()
                            .gap_2()
                            .items_start()
                            .child(label_small((qi + 1).to_string()).font_weight(FontWeight::SEMIBOLD).w(px(10.)))
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap(px(2.))
                                    .child(div().text_size(px(14.)).font_weight(FontWeight::MEDIUM).child(q.label.clone()))
                                    .when_some(q.hint.clone(), |d, h| d.child(label_small(h).text_size(px(12.)))),
                            ),
                    )
                    .child(chips),
            );
        }
        let draft = job.status == "rascunho";
        card = card.child(
            h_flex()
                .gap(px(10.))
                .pt_3()
                .border_t_1()
                .border_color(rgb(BORDER))
                .flex_wrap()
                .when(draft, |d| {
                    d.child(
                        Button::new(SharedString::from(format!("buscar-{}", m.id)))
                            .primary()
                            .icon(IconName::Search)
                            .label("Cadastrar e buscar agora")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.start_search(job_id, cx);
                                cx.notify();
                            })),
                    )
                    .child(label_small("Já tenho o suficiente para começar. O que faltar eu uso o padrão.").text_size(px(12.)))
                })
                .when(!draft, |d| {
                    d.child(div().text_color(rgb(GREEN)).child(IconName::Check))
                        .child(label_small("Vaga cadastrada. Você pode mudar as respostas e pedir uma nova busca no chat.").text_size(px(12.)))
                }),
        );

        h_flex()
            .gap_3()
            .items_start()
            .child(
                div()
                    .size(px(24.))
                    .flex_none()
                    .rounded(px(6.))
                    .bg(rgb(ORANGE_BG))
                    .text_color(rgb(ORANGE))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(IconName::Asterisk),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(10.))
                    .child(div().text_size(px(14.)).line_height(relative(1.55)).child(intake.intro.clone()))
                    .child(card),
            )
            .into_any_element()
    }

    // ---------------- painéis ----------------

    fn panel_frame(&self, p: Panel, title: String, body: AnyElement, cx: &mut Context<Self>) -> AnyElement {
        v_flex()
            .w(px(p.width()))
            .flex_shrink(1.)
            .min_w(px(300.))
            .h_full()
            .border_l_1()
            .border_color(rgb(BORDER))
            .bg(rgb(WHITE))
            .child(
                h_flex()
                    .h(px(48.))
                    .flex_none()
                    .gap_2()
                    .pl_4()
                    .pr_3()
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .child(div().text_color(rgb(MUTED)).child(p.icon()))
                    .child(div().flex_1().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(
                        Button::new(SharedString::from(format!("fechar-{}", p.title())))
                            .ghost()
                            .small()
                            .icon(IconName::X)
                            .tooltip(format!("Fechar painel {}", p.title()))
                            .on_click(cx.listener(move |this, _, _, cx| this.toggle_panel(p, cx))),
                    ),
            )
            .child(body)
            .into_any_element()
    }

    fn render_panel(&mut self, p: Panel, job: &Job, cx: &mut Context<Self>) -> AnyElement {
        match p {
            Panel::Vaga => {
                let title = if job.status == "rascunho" { "Vaga (rascunho)".to_string() } else { "Vaga".to_string() };
                let body = self.render_vaga(job);
                self.panel_frame(p, title, body, cx)
            }
            Panel::Candidatos => {
                let body = self.render_planilha(job, cx);
                self.panel_frame(p, format!("Candidatos · {}", self.candidates.len()), body, cx)
            }
            Panel::Funil => {
                let body = self.render_funil(cx);
                self.panel_frame(p, "Funil".into(), body, cx)
            }
            Panel::Contato => {
                let body = self.render_contato(job, cx);
                self.panel_frame(p, "Contato".into(), body, cx)
            }
        }
    }

    fn render_vaga(&self, job: &Job) -> AnyElement {
        let known = job.facts.iter().filter(|f| f.value.is_some()).count();
        let total = job.facts.len().max(1);
        let company = self.company_name(job.company_id);
        let mut facts = v_flex().child(
            div()
                .mb_2()
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(MUTED))
                .child("O QUE JÁ SEI"),
        );
        for f in &job.facts {
            let has = f.value.is_some();
            facts = facts.child(
                h_flex()
                    .gap(px(10.))
                    .items_start()
                    .py_2()
                    .border_t_1()
                    .border_color(rgb(BORDER))
                    .child(if has {
                        div().text_color(rgb(GREEN)).child(IconName::Check).into_any_element()
                    } else {
                        div()
                            .size(px(14.))
                            .mt(px(2.))
                            .flex_none()
                            .rounded_full()
                            .border_1()
                            .border_dashed()
                            .border_color(rgb(SUBTLE))
                            .into_any_element()
                    })
                    .child(
                        v_flex()
                            .gap(px(2.))
                            .min_w_0()
                            .child(label_small(f.label.clone()).text_size(px(12.)))
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .when(!has, |d| d.text_color(rgb(MUTED)))
                                    .child(f.value.clone().unwrap_or_else(|| "aguardando resposta".into())),
                            ),
                    ),
            );
        }
        let mut cols = h_flex().flex_wrap().gap(px(6.));
        for c in &job.columns {
            cols = cols.child(
                div()
                    .px_2()
                    .py(px(3.))
                    .rounded_md()
                    .bg(rgb(SIDEBAR))
                    .text_size(px(12.))
                    .child(c.clone()),
            );
        }

        div()
            .id("vaga-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(
                v_flex()
                    .p_5()
                    .gap_5()
                    .child(
                        v_flex()
                            .gap(px(10.))
                            .child(
                                h_flex()
                                    .gap_2()
                                    .child(status_pill(&job.status))
                                    .when_some(company, |d, c| d.child(label_small(c).text_size(px(12.)))),
                            )
                            .child(
                                div()
                                    .text_size(px(20.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(if job.title.is_empty() { "Nova vaga".to_string() } else { job.title.clone() }),
                            )
                            .when(!job.location.is_empty(), |d| d.child(label_small(job.location.clone()).text_size(px(13.)))),
                    )
                    .when(job.status == "rascunho", |d| {
                        d.child(
                            v_flex()
                                .gap(px(6.))
                                .child(
                                    h_flex()
                                        .justify_between()
                                        .child(label_small("Informações para começar a busca").text_size(px(12.)))
                                        .child(label_small(format!("{known} de {total}")).text_size(px(12.))),
                                )
                                .child(
                                    div().h(px(6.)).rounded_full().bg(rgb(SIDEBAR)).child(
                                        div()
                                            .h(px(6.))
                                            .rounded_full()
                                            .bg(rgb(ACCENT))
                                            .w(relative(known as f32 / total as f32)),
                                    ),
                                ),
                        )
                    })
                    .child(facts)
                    .when(!job.columns.is_empty(), |d| {
                        d.child(
                            v_flex()
                                .gap_2()
                                .child(div().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(MUTED)).child("COLUNAS DA PLANILHA"))
                                .child(cols),
                        )
                    })
                    .child(
                        v_flex()
                            .gap_2()
                            .child(div().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(MUTED)).child("DESCRIÇÃO ORIGINAL"))
                            .child(div().text_size(px(13.)).line_height(relative(1.55)).child(job.description.clone())),
                    ),
            )
            .into_any_element()
    }

    fn stage_name(&self, id: Option<i64>) -> String {
        self.stages.iter().find(|s| Some(s.id) == id).map(|s| s.name.clone()).unwrap_or_default()
    }

    fn render_planilha(&self, job: &Job, cx: &mut Context<Self>) -> AnyElement {
        if self.candidates.is_empty() {
            return v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .p_6()
                .gap_2()
                .child(div().text_size(px(14.)).font_weight(FontWeight::MEDIUM).child("Nenhum candidato ainda"))
                .child(label_small("Eles aparecem aqui conforme o Claude encontra no Sales Navigator.").text_size(px(13.)))
                .into_any_element();
        }
        // (título, largura)
        let mut cols: Vec<(String, f32)> = vec![
            ("Nome".into(), 210.),
            ("Fit".into(), 56.),
            ("Etapa".into(), 140.),
            ("Cargo atual".into(), 200.),
            ("Empresa".into(), 160.),
            ("Local".into(), 150.),
        ];
        for c in &job.columns {
            cols.push((c.clone(), 150.));
        }
        cols.push(("Contato".into(), 200.));
        cols.push(("LinkedIn".into(), 90.));
        let total_w: f32 = cols.iter().map(|c| c.1).sum();

        let cell = |w: f32| div().w(px(w)).flex_none().px_2().truncate();
        let mut header = h_flex().h(px(34.)).bg(rgb(SIDEBAR)).border_b_1().border_color(rgb(BORDER));
        for (t, w) in &cols {
            header = header.child(cell(*w).text_size(px(11.)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(MUTED)).child(t.clone()));
        }
        let mut rows = v_flex().w(px(total_w)).child(header);
        for c in &self.candidates {
            let focused = self.focused_candidate == Some(c.id);
            let id = c.id;
            let url = c.linkedin_url.clone();
            let fit_color = if c.fit_score >= 80 { GREEN } else if c.fit_score >= 60 { AMBER } else { MUTED };
            let mut row = h_flex()
                .id(("row", id as u64))
                .h(px(44.))
                .border_b_1()
                .border_color(rgb(BORDER))
                .text_size(px(13.))
                .cursor_pointer()
                .when(focused, |d| d.bg(rgb(ACCENT_BG)))
                .when(!focused, |d| d.hover(|s| s.bg(rgb(0xFAFAFA))))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.focused_candidate = Some(id);
                    this.open_panel(Panel::Contato);
                    cx.notify();
                }))
                .child(
                    h_flex()
                        .w(px(cols[0].1))
                        .flex_none()
                        .px_2()
                        .gap_2()
                        .child(candidate_avatar(c, 26.))
                        .child(div().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(c.name.clone())),
                )
                .child(cell(cols[1].1).text_color(rgb(fit_color)).font_weight(FontWeight::SEMIBOLD).child(c.fit_score.to_string()))
                .child(cell(cols[2].1).child(self.stage_name(c.stage_id)))
                .child(cell(cols[3].1).child(c.title.clone()))
                .child(cell(cols[4].1).child(c.company.clone()))
                .child(cell(cols[5].1).child(c.location.clone()));
            for (i, col) in job.columns.iter().enumerate() {
                row = row.child(cell(cols[6 + i].1).child(c.attributes.get(col).cloned().unwrap_or_default()));
            }
            let contact = [c.whatsapp.as_str(), c.email.as_str()]
                .iter()
                .filter(|s| !s.is_empty())
                .cloned()
                .collect::<Vec<_>>()
                .join(" · ");
            row = row
                .child(cell(cols[cols.len() - 2].1).text_color(rgb(MUTED)).child(contact))
                .child(
                    div().w(px(cols[cols.len() - 1].1)).flex_none().px_2().child(
                        Button::new(("li", id as u64))
                            .xsmall()
                            .ghost()
                            .icon(IconName::ExternalLink)
                            .label("Abrir")
                            .when(url.is_empty(), |b| b.disabled(true))
                            .on_click(move |_, _, cx| {
                                cx.stop_propagation();
                                cx.open_url(&url);
                            }),
                    ),
                );
            rows = rows.child(row);
        }
        div()
            .id("planilha")
            .flex_1()
            .min_h_0()
            .overflow_scroll()
            .child(rows)
            .into_any_element()
    }

    fn render_funil(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut board = h_flex().items_start().gap_3().p_4().h_full();
        for s in &self.stages {
            let cards: Vec<&Candidate> = self.candidates.iter().filter(|c| c.stage_id == Some(s.id)).collect();
            let stage_id = s.id;
            let mut col = v_flex()
                .id(("stage", stage_id as u64))
                .w(px(210.))
                .flex_none()
                .max_h_full()
                .gap_2()
                .p_2()
                .rounded_xl()
                .bg(rgb(SIDEBAR))
                .drag_over::<DragCandidate>(|st, _, _, _| st.bg(rgb(ACCENT_BG)).border_1().border_color(rgb(ACCENT_BORDER)))
                .on_drop(cx.listener(move |this, d: &DragCandidate, _, cx| this.move_candidate(d.id, stage_id, cx)))
                .child(
                    h_flex()
                        .px_1()
                        .pt_1()
                        .gap_2()
                        .child(div().flex_1().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).truncate().child(s.name.clone()))
                        .child(label_small(cards.len().to_string())),
                );
            let mut list = v_flex().gap_2();
            for c in cards {
                let drag = DragCandidate { id: c.id, name: c.name.clone(), title: c.title.clone() };
                let id = c.id;
                let focused = self.focused_candidate == Some(id);
                list = list.child(
                    h_flex()
                        .id(("card", id as u64))
                        .gap_2()
                        .p_2()
                        .rounded_lg()
                        .bg(rgb(WHITE))
                        .border_1()
                        .border_color(rgb(if focused { ACCENT_BORDER } else { BORDER }))
                        .cursor_grab()
                        .hover(|s| s.shadow_xs())
                        .on_drag(drag, |d, _, _, cx| cx.new(|_| d.clone()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.focused_candidate = Some(id);
                            this.open_panel(Panel::Contato);
                            cx.notify();
                        }))
                        .child(candidate_avatar(c, 32.))
                        .child(
                            v_flex()
                                .min_w_0()
                                .flex_1()
                                .child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).truncate().child(c.name.clone()))
                                .child(label_small(if c.company.is_empty() { c.title.clone() } else { format!("{} · {}", c.title, c.company) }).truncate()),
                        ),
                );
            }
            col = col.child(div().id(("stage-scroll", stage_id as u64)).overflow_y_scroll().child(list));
            board = board.child(col);
        }
        div()
            .id("funil")
            .flex_1()
            .min_h_0()
            .overflow_x_scroll()
            .child(board)
            .into_any_element()
    }

    fn render_contato(&self, job: &Job, cx: &mut Context<Self>) -> AnyElement {
        let job_id = job.id;
        let count_stage = |name: &str| {
            self.stages
                .iter()
                .find(|s| s.name == name)
                .map(|s| self.candidates.iter().filter(|c| c.stage_id == Some(s.id)).count())
                .unwrap_or(0)
        };
        let contacted: HashSet<i64> = self.contacts.iter().map(|c| c.candidate_id).collect();
        let replied: HashSet<i64> = self.contacts.iter().filter(|c| c.direction == "in").map(|c| c.candidate_id).collect();
        let stat = |n: usize, label: &'static str| {
            v_flex()
                .flex_1()
                .p_3()
                .rounded_lg()
                .border_1()
                .border_color(rgb(BORDER))
                .child(div().text_size(px(20.)).font_weight(FontWeight::SEMIBOLD).child(n.to_string()))
                .child(label_small(label))
        };
        let mut body = v_flex().p_4().gap_4().child(
            h_flex()
                .gap_2()
                .child(stat(contacted.len(), "contatados"))
                .child(stat(replied.len(), "responderam"))
                .child(stat(count_stage("Entrevista agendada"), "entrevistas")),
        );

        let busy = self.runs.contains_key(&job_id);
        body = body.child(
            Button::new("contatar")
                .outline()
                .icon(IconName::Send)
                .label("Pedir ao Claude para contatar os aprovados")
                .disabled(busy || self.candidates.is_empty())
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.job_input.update(cx, |s, cx| {
                        s.set_value(
                            "Entre em contato com os candidatos da etapa Aprovado pelo LinkedIn, apresente a vaga e tente agendar uma conversa. Peça WhatsApp de quem responder.",
                            window,
                            cx,
                        )
                    });
                    this.submit_job(window, cx);
                })),
        );

        // Ordem: candidato em foco primeiro, depois quem tem contato mais recente.
        let mut order: Vec<&Candidate> = self.candidates.iter().filter(|c| contacted.contains(&c.id)).collect();
        order.sort_by_key(|c| {
            std::cmp::Reverse(
                self.contacts.iter().filter(|e| e.candidate_id == c.id).map(|e| e.at.clone()).max().unwrap_or_default(),
            )
        });
        if let Some(f) = self.focused_candidate {
            if let Some(c) = self.candidates.iter().find(|c| c.id == f) {
                order.retain(|x| x.id != f);
                order.insert(0, c);
            }
        }
        if order.is_empty() {
            body = body.child(label_small("Ninguém foi contatado ainda. Peça no chat, por exemplo: \"entre em contato com os 5 melhores\".").text_size(px(13.)));
        }
        for c in order {
            let events: Vec<&ContactEvent> = self.contacts.iter().filter(|e| e.candidate_id == c.id).collect();
            let focused = self.focused_candidate == Some(c.id);
            let mut timeline = v_flex().gap_2().pl(px(42.));
            for e in &events {
                let inbound = e.direction == "in";
                timeline = timeline.child(
                    v_flex()
                        .gap_1()
                        .p_2()
                        .rounded_lg()
                        .bg(rgb(if inbound { GREEN_BG } else { SIDEBAR }))
                        .child(
                            h_flex()
                                .gap_2()
                                .child(div().text_size(px(11.)).font_weight(FontWeight::SEMIBOLD).child(format!(
                                    "{} · {}",
                                    channel_label(&e.channel),
                                    if inbound { "recebida" } else { "enviada" }
                                )))
                                .child(div().flex_1())
                                .when(!e.status.is_empty(), |d| d.child(label_small(e.status.clone())))
                                .child(label_small(short_time(&e.at))),
                        )
                        .child(div().text_size(px(12.)).line_height(relative(1.45)).child(e.body.clone())),
                );
            }
            if events.is_empty() {
                timeline = timeline.child(label_small("Sem contato ainda."));
            }
            body = body.child(
                v_flex()
                    .gap_2()
                    .p_3()
                    .rounded_xl()
                    .border_1()
                    .border_color(rgb(if focused { ACCENT_BORDER } else { BORDER }))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(candidate_avatar(c, 32.))
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).truncate().child(c.name.clone()))
                                    .child(label_small(format!("{} · {}", c.title, self.stage_name(c.stage_id))).truncate()),
                            )
                            .when(!c.whatsapp.is_empty(), |d| d.child(label_small(c.whatsapp.clone()))),
                    )
                    .child(timeline),
            );
        }
        div()
            .id("contato")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(body)
            .into_any_element()
    }
}

impl Render for CandidatosApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let main: AnyElement = match self.job().cloned() {
            None => self.render_home(window, cx).into_any_element(),
            Some(job) => {
                let panels = self.panels.clone();
                let mut row = h_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .items_start()
                    .child(self.render_job(job.clone(), window, cx));
                for p in panels {
                    row = row.child(self.render_panel(p, &job, cx));
                }
                row.into_any_element()
            }
        };
        h_flex()
            .size_full()
            .bg(rgb(WHITE))
            .text_color(rgb(TEXT))
            .font_family("Segoe UI")
            .child(self.render_sidebar(window, cx))
            .child(main)
            .when_some(self.error.clone(), |d, e| {
                d.child(
                    div()
                        .id("erro")
                        .absolute()
                        .bottom_4()
                        .right_4()
                        .max_w(px(420.))
                        .p_3()
                        .rounded_lg()
                        .bg(rgb(RED_BG))
                        .text_color(rgb(RED))
                        .text_size(px(12.))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.error = None;
                            cx.notify();
                        }))
                        .child(e),
                )
            })
    }
}
