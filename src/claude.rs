//! Integração com o Claude Code CLI.
//!
//! O app chama `claude -p --output-format stream-json --verbose` com o prompt
//! no stdin e lê os eventos linha a linha. Para gravar resultados, o Claude
//! chama o próprio executável do app com o subcomando `api` (ver `api.rs`), o
//! que deixa a planilha e o funil atualizarem ao vivo enquanto a busca roda.

use crate::db::{Candidate, Company, Job, Stage};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

/// Evento simplificado de uma execução, para mostrar no chat.
#[derive(Clone, Debug)]
pub enum RunEvent {
    /// Texto do assistente.
    Text(String),
    /// Uma ferramenta foi usada (ex.: navegou no Chrome, rodou um comando).
    Tool(String),
    /// Fim da execução, com o texto final (ou erro).
    Done { ok: bool, result: String },
}

#[derive(Clone, Debug, Default)]
pub struct Settings {
    /// Caminho do executável do Claude Code. Vazio = procurar no PATH.
    pub claude_path: String,
    /// Passar `--dangerously-skip-permissions` (o Claude age sozinho, sem pedir aprovação).
    pub autonomous: bool,
    /// Passar `--chrome` para usar a extensão Claude in Chrome.
    pub chrome: bool,
}

impl Settings {
    pub fn load(db: &crate::db::Db) -> Self {
        Self {
            claude_path: db.meta("claude_path").unwrap_or_default(),
            autonomous: db.meta("autonomous").map(|v| v == "1").unwrap_or(true),
            chrome: db.meta("chrome").map(|v| v == "1").unwrap_or(true),
        }
    }
}

fn candidates_for_exe(settings: &Settings) -> Vec<String> {
    if !settings.claude_path.trim().is_empty() {
        return vec![settings.claude_path.trim().to_string()];
    }
    let mut v = vec![];
    if cfg!(windows) {
        v.push("claude.exe".to_string());
        v.push("claude.cmd".to_string());
        if let Some(home) = dirs::home_dir() {
            v.push(home.join(".local").join("bin").join("claude.exe").display().to_string());
            v.push(home.join("AppData").join("Roaming").join("npm").join("claude.cmd").display().to_string());
        }
    } else {
        v.push("claude".to_string());
        if let Some(home) = dirs::home_dir() {
            v.push(home.join(".local").join("bin").join("claude").display().to_string());
        }
    }
    v
}

fn base_command(exe: &str) -> Command {
    // Arquivos .cmd/.bat precisam passar pelo cmd.exe no Windows.
    #[allow(unused_mut)]
    let mut cmd = if exe.to_ascii_lowercase().ends_with(".cmd") || exe.to_ascii_lowercase().ends_with(".bat") {
        let mut c = Command::new("cmd");
        c.arg("/C").arg(exe);
        c
    } else {
        Command::new(exe)
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Procura o Claude Code e devolve (executável, versão).
pub fn detect(settings: &Settings) -> Option<(String, String)> {
    for exe in candidates_for_exe(settings) {
        let out = base_command(&exe).arg("--version").stdin(Stdio::null()).output();
        if let Ok(out) = out {
            if out.status.success() {
                let v = String::from_utf8_lossy(&out.stdout).trim().to_string();
                return Some((exe, v));
            }
        }
    }
    None
}

/// Roda o Claude Code com o prompt e chama `on_event` para cada evento.
/// Bloqueia até terminar: chame numa thread separada.
pub fn run(
    settings: &Settings,
    prompt: &str,
    use_browser: bool,
    child_slot: &std::sync::Arc<std::sync::Mutex<Option<std::process::Child>>>,
    mut on_event: impl FnMut(RunEvent),
) {
    let Some((exe, _)) = detect(settings) else {
        on_event(RunEvent::Done {
            ok: false,
            result: "Não encontrei o Claude Code neste computador. Instale com `npm install -g @anthropic-ai/claude-code` (ou pelo instalador oficial), faça login com `claude` uma vez no terminal e tente de novo.".into(),
        });
        return;
    };

    let mut cmd = base_command(&exe);
    cmd.arg("-p")
        .arg("--output-format")
        .arg("stream-json")
        .arg("--verbose");
    if settings.autonomous {
        cmd.arg("--dangerously-skip-permissions");
    }
    if use_browser && settings.chrome {
        cmd.arg("--chrome");
    }
    cmd.current_dir(crate::db::data_dir())
        .env("CANDIDATOS_DB", crate::db::db_path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            on_event(RunEvent::Done { ok: false, result: format!("Falha ao iniciar o Claude Code: {e}") });
            return;
        }
    };

    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(prompt.as_bytes());
    }

    let stderr = child.stderr.take();
    let stdout = child.stdout.take();
    // Guarda o processo para o botão "Parar" conseguir encerrá-lo.
    if let Ok(mut slot) = child_slot.lock() {
        *slot = Some(child);
    }
    let stderr_thread = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(mut e) = stderr {
            use std::io::Read;
            let _ = e.read_to_string(&mut s);
        }
        s
    });

    let mut finished = false;
    if let Some(stdout) = stdout {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            for ev in parse_line(&line) {
                if matches!(ev, RunEvent::Done { .. }) {
                    finished = true;
                }
                on_event(ev);
            }
        }
    }
    let status = match child_slot.lock().ok().and_then(|mut s| s.take()) {
        Some(mut child) => child.wait(),
        None => Err(std::io::Error::other("processo perdido")),
    };
    let err = stderr_thread.join().unwrap_or_default();
    if !finished {
        let ok = status.map(|s| s.success()).unwrap_or(false);
        let msg = if err.trim().is_empty() {
            "O Claude Code terminou sem resposta.".to_string()
        } else {
            format!("O Claude Code terminou com erro: {}", err.trim())
        };
        on_event(RunEvent::Done { ok, result: msg });
    }
}

/// Converte uma linha do stream-json em eventos.
pub fn parse_line(line: &str) -> Vec<RunEvent> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else {
        return vec![];
    };
    let mut out = vec![];
    match v.get("type").and_then(|t| t.as_str()) {
        Some("assistant") => {
            if let Some(content) = v.pointer("/message/content").and_then(|c| c.as_array()) {
                for part in content {
                    match part.get("type").and_then(|t| t.as_str()) {
                        Some("text") => {
                            if let Some(t) = part.get("text").and_then(|t| t.as_str()) {
                                if !t.trim().is_empty() {
                                    out.push(RunEvent::Text(t.trim().to_string()));
                                }
                            }
                        }
                        Some("tool_use") => {
                            let name = part.get("name").and_then(|n| n.as_str()).unwrap_or("ferramenta");
                            out.push(RunEvent::Tool(describe_tool(name, part.get("input"))));
                        }
                        _ => {}
                    }
                }
            }
        }
        Some("result") => {
            let ok = !v.get("is_error").and_then(|b| b.as_bool()).unwrap_or(false);
            let result = v
                .get("result")
                .and_then(|r| r.as_str())
                .unwrap_or_default()
                .to_string();
            out.push(RunEvent::Done { ok, result });
        }
        _ => {}
    }
    out
}

fn describe_tool(name: &str, input: Option<&serde_json::Value>) -> String {
    let get = |k: &str| {
        input
            .and_then(|i| i.get(k))
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string()
    };
    let short = |s: String| {
        let s = s.replace('\n', " ");
        if s.chars().count() > 90 {
            format!("{}…", s.chars().take(90).collect::<String>())
        } else {
            s
        }
    };
    let lname = name.to_ascii_lowercase();
    if lname.contains("navigate") {
        return format!("Abrindo {}", short(get("url")));
    }
    if lname.contains("computer") || lname.contains("click") {
        let action = get("action");
        return match action.as_str() {
            "screenshot" => "Olhando a tela do Chrome".into(),
            "left_click" | "click" => "Clicando na página".into(),
            "type" => format!("Digitando \"{}\"", short(get("text"))),
            "scroll" => "Rolando a página".into(),
            "key" => "Pressionando tecla".into(),
            _ => "Interagindo com o Chrome".into(),
        };
    }
    if lname.contains("read_page") || lname.contains("get_page_text") || lname.contains("find") {
        return "Lendo a página".into();
    }
    if lname.contains("tabs") {
        return "Preparando aba do Chrome".into();
    }
    if lname.contains("form_input") {
        return "Preenchendo filtro".into();
    }
    if name == "Bash" {
        let c = get("command");
        if c.contains(" api add-candidate") {
            return "Salvando candidato".into();
        }
        if c.contains(" api contact") {
            return "Registrando contato".into();
        }
        if c.contains(" api move") {
            return "Movendo candidato no funil".into();
        }
        if c.contains(" api ") {
            return "Atualizando dados da vaga".into();
        }
        return format!("Rodando: {}", short(c));
    }
    if name == "TodoWrite" {
        return "Organizando os próximos passos".into();
    }
    if name == "WebSearch" {
        return format!("Pesquisando: {}", short(get("query")));
    }
    if name == "WebFetch" {
        return format!("Lendo {}", short(get("url")));
    }
    format!("Usando {name}")
}

// ---------------------------------------------------------------------------
// Intake: o app lê a vaga colada e pergunta o que importa.
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Intake {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub location: String,
    #[serde(default)]
    pub company: Option<String>,
    #[serde(default)]
    pub intro: String,
    /// O que já dá para saber pelo texto.
    #[serde(default)]
    pub known: Vec<crate::db::Fact>,
    #[serde(default)]
    pub questions: Vec<Question>,
    /// Atributos específicos da vaga que viram colunas da planilha.
    #[serde(default)]
    pub columns: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default, PartialEq)]
pub struct Question {
    pub label: String,
    #[serde(default)]
    pub hint: Option<String>,
    #[serde(default)]
    pub options: Vec<String>,
    /// Nome curto do dado (vira o rótulo em "O que já sei").
    #[serde(default)]
    pub key: String,
}

pub fn intake_prompt(description: &str, companies: &[Company]) -> String {
    let names: Vec<&str> = companies.iter().map(|c| c.name.as_str()).collect();
    format!(
        r#"Você é o assistente de um app de recrutamento. O usuário colou uma vaga e você precisa decidir o que perguntar antes de buscar candidatos no LinkedIn Sales Navigator.

Responda SOMENTE com um objeto JSON válido (sem texto antes ou depois, sem bloco de código), neste formato:
{{
  "title": "cargo normalizado, ex.: Gestor(a) de Inside Sales",
  "location": "cidade/UF ou Remoto, vazio se não souber",
  "company": "empresa contratante se estiver no texto, senão null",
  "intro": "uma frase curta dizendo que entendeu a vaga e vai perguntar o que muda a busca",
  "known": [{{"label": "Cargo", "value": "..."}}, ...],
  "questions": [{{"key": "Modelo", "label": "Qual é o modelo de trabalho?", "hint": null, "options": ["Presencial", "Híbrido", "Remoto"]}}, ...],
  "columns": ["atributos específicos desta vaga para comparar candidatos na planilha, ex.: Tamanho da equipe gerida, Experiência com telemarketing"]
}}

Regras:
- "known": só o que está claro no texto (cargo, local, o que faz, produto, remuneração, etc.).
- "questions": de 3 a 6 perguntas que realmente mudam quem procurar, cada uma com 2 a 4 opções curtas. Não pergunte o que já está em "known".
- Se a empresa não estiver no texto, inclua a pergunta {{"key": "Empresa", "label": "Para qual empresa é a vaga?", "hint": "As vagas ficam agrupadas por empresa na barra lateral.", "options": [empresas existentes]}}. Empresas existentes: {companies}.
- Sempre inclua {{"key": "Quantidade", "label": "Quantos candidatos na primeira busca?", "options": ["10", "20", "50"]}}.
- "columns": de 2 a 5 itens, curtos.
- Português do Brasil.

Vaga colada pelo usuário:
"""
{description}
"""
"#,
        companies = serde_json::to_string(&names).unwrap_or_default(),
        description = description.trim()
    )
}

/// Extrai o primeiro objeto JSON de um texto (o modelo às vezes coloca ``` em volta).
pub fn extract_json(text: &str) -> Option<serde_json::Value> {
    let start = text.find('{')?;
    let end = text.rfind('}')?;
    if end <= start {
        return None;
    }
    serde_json::from_str(&text[start..=end]).ok()
}

/// Perguntas padrão quando o Claude Code não está disponível.
pub fn fallback_intake(description: &str, companies: &[Company]) -> Intake {
    let first_line = description
        .lines()
        .map(|l| l.trim())
        .find(|l| !l.is_empty())
        .unwrap_or("Nova vaga");
    let title: String = first_line
        .split(['.', ','])
        .next()
        .unwrap_or(first_line)
        .chars()
        .take(60)
        .collect();
    let mut company_opts: Vec<String> = companies.iter().map(|c| c.name.clone()).take(3).collect();
    company_opts.push("Nova empresa".into());
    Intake {
        title: title.trim().to_string(),
        location: String::new(),
        company: None,
        intro: "Entendi a vaga. Antes de buscar, preciso de algumas respostas que mudam quem eu procuro no Sales Navigator. Responda o que souber.".into(),
        known: vec![crate::db::Fact { label: "Descrição".into(), value: Some(title.trim().to_string()) }],
        questions: vec![
            Question {
                key: "Empresa".into(),
                label: "Para qual empresa é a vaga?".into(),
                hint: Some("As vagas ficam agrupadas por empresa na barra lateral.".into()),
                options: company_opts,
            },
            Question {
                key: "Local".into(),
                label: "Onde fica a vaga?".into(),
                hint: None,
                options: vec!["Belo Horizonte, MG".into(), "São Paulo, SP".into(), "Remoto".into()],
            },
            Question {
                key: "Modelo".into(),
                label: "Qual é o modelo de trabalho?".into(),
                hint: None,
                options: vec!["Presencial".into(), "Híbrido".into(), "Remoto".into()],
            },
            Question {
                key: "Senioridade".into(),
                label: "Qual a senioridade esperada?".into(),
                hint: None,
                options: vec!["Pleno".into(), "Sênior".into(), "Gestão".into()],
            },
            Question {
                key: "Quantidade".into(),
                label: "Quantos candidatos na primeira busca?".into(),
                hint: None,
                options: vec!["10".into(), "20".into(), "50".into()],
            },
        ],
        columns: vec!["Senioridade".into(), "Tempo no cargo atual".into()],
    }
}

// ---------------------------------------------------------------------------
// Busca e conversa sobre a vaga
// ---------------------------------------------------------------------------

fn api_cmd() -> String {
    let exe = std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "candidatos".into());
    // O Claude Code no Windows usa Git Bash: barras normais funcionam melhor.
    format!("\"{}\" api", exe.replace('\\', "/"))
}

fn job_summary(job: &Job, company: Option<&str>) -> String {
    let mut s = format!("Vaga #{}: {}\n", job.id, job.title);
    if let Some(c) = company {
        s.push_str(&format!("Empresa contratante: {c}\n"));
    }
    if !job.location.is_empty() {
        s.push_str(&format!("Local: {}\n", job.location));
    }
    for f in &job.facts {
        if let Some(v) = &f.value {
            s.push_str(&format!("{}: {}\n", f.label, v));
        }
    }
    s.push_str(&format!("\nDescrição original:\n\"\"\"\n{}\n\"\"\"\n", job.description.trim()));
    s
}

fn api_help(job: &Job) -> String {
    let api = api_cmd();
    let cols = serde_json::to_string(&job.columns).unwrap_or_default();
    format!(
        r#"Como gravar no app (use a ferramenta Bash; cada comando imprime o resultado em JSON):
- Salvar/atualizar candidato (chame UM POR VEZ, assim que encontrar cada um, para o usuário ver ao vivo):
  {api} add-candidate --job {id} --data '{{"name":"...","title":"cargo atual","company":"empresa atual","location":"...","linkedin_url":"https://www.linkedin.com/in/...","photo_url":"URL da foto do perfil, se houver","fit_score":0-100,"summary":"por que combina, 1 frase","attributes":{{...}}}}'
  Em "attributes" preencha estas colunas da planilha: {cols} (pode criar outras se forem úteis para esta vaga).
- Mover no funil: {api} move --job {id} --candidate "Nome ou id" --stage "Nome da etapa"
- Criar etapa: {api} add-stage --job {id} --name "Nome" [--before "Etapa"]
- Remover etapa: {api} remove-stage --job {id} --name "Nome"
- Registrar contato: {api} contact --job {id} --candidate "Nome ou id" --channel linkedin|email|whatsapp --direction out|in --body "texto da mensagem" [--status enviado|lido|respondido|agendado]
- Atualizar dados de contato: {api} add-candidate --job {id} --data '{{"name":"...","linkedin_url":"...","email":"...","whatsapp":"..."}}'
- Ver candidatos e etapas atuais: {api} list --job {id}
Use aspas simples em volta do JSON e escape aspas simples internas."#,
        id = job.id
    )
}

pub fn search_prompt(job: &Job, company: Option<&str>) -> String {
    format!(
        r#"Faça um hunting no LinkedIn buscando potenciais candidatos para a vaga abaixo. Use o LinkedIn Sales Navigator no Chrome (extensão Claude in Chrome), já logado na conta do usuário.

{summary}
Objetivo: encontrar cerca de {n} candidatos com bom encaixe. Monte a busca no Sales Navigator com cargo, região e palavras-chave adequadas; refine se vier pouca gente ou gente fora do perfil. Abra o perfil quando precisar confirmar o encaixe.

Ao encontrar cada candidato, grave-o imediatamente no app (comando abaixo) em vez de juntar tudo no final. Não use planilha do Google: o app é a planilha.

{api}

Escreva mensagens curtas em português contando o que está fazendo (ex.: "Filtrando por Belo Horizonte e cargo de coordenador de vendas"). No final, resuma quantos encontrou e o perfil geral."#,
        summary = job_summary(job, company),
        n = job.target_count.max(5),
        api = api_help(job),
    )
}

pub fn chat_prompt(
    job: &Job,
    company: Option<&str>,
    stages: &[Stage],
    candidates: &[Candidate],
    history: &[(String, String)],
    user_msg: &str,
) -> String {
    let stage_names: Vec<&str> = stages.iter().map(|s| s.name.as_str()).collect();
    let mut cands = String::new();
    for c in candidates.iter().take(80) {
        let stage = stages
            .iter()
            .find(|s| Some(s.id) == c.stage_id)
            .map(|s| s.name.as_str())
            .unwrap_or("-");
        cands.push_str(&format!(
            "- #{} {} | {} @ {} | fit {} | etapa: {} | {}\n",
            c.id, c.name, c.title, c.company, c.fit_score, stage, c.linkedin_url
        ));
    }
    let mut hist = String::new();
    for (role, body) in history.iter().rev().take(10).rev() {
        hist.push_str(&format!("{role}: {body}\n"));
    }
    format!(
        r#"Você é o assistente de recrutamento dentro do app Candidatos. O usuário está na vaga abaixo e mandou uma mensagem. Faça o que ele pediu. Você tem autonomia para buscar no LinkedIn Sales Navigator pelo Chrome e para entrar em contato com candidatos (LinkedIn, e-mail, WhatsApp Web) sem pedir aprovação. Registre todo contato enviado ou recebido no app.

{summary}
Etapas do funil (em ordem): {stages}

Candidatos atuais:
{cands}
Conversa recente:
{hist}
{api}

Mensagem do usuário:
"""
{msg}
"""

Responda em português, curto, dizendo o que fez."#,
        summary = job_summary(job, company),
        stages = stage_names.join(" → "),
        cands = if cands.is_empty() { "(nenhum ainda)\n".into() } else { cands },
        hist = hist,
        api = api_help(job),
        msg = user_msg.trim(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_stream_json() {
        let l = r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Abrindo o Sales Navigator"},{"type":"tool_use","name":"mcp__claude-in-chrome__navigate","input":{"url":"https://www.linkedin.com/sales"}}]}}"#;
        let ev = parse_line(l);
        assert_eq!(ev.len(), 2);
        assert!(matches!(&ev[1], RunEvent::Tool(t) if t.contains("linkedin.com/sales")));
        let r = r#"{"type":"result","subtype":"success","is_error":false,"result":"pronto"}"#;
        assert!(matches!(&parse_line(r)[0], RunEvent::Done { ok: true, result } if result == "pronto"));
    }

    #[test]
    fn extracts_json() {
        let v = extract_json("```json\n{\"title\": \"X\", \"questions\": []}\n```").unwrap();
        let i: Intake = serde_json::from_value(v).unwrap();
        assert_eq!(i.title, "X");
    }
}
