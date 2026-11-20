//! Banco de dados local (SQLite) com vagas, empresas, candidatos, etapas do funil,
//! histórico de contato e mensagens do chat.

use anyhow::{Context as _, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

pub const DEFAULT_STAGES: &[&str] = &[
    "Encontrado",
    "Aprovado",
    "Contatado",
    "Respondeu",
    "Entrevista agendada",
    "Descartado",
];

pub fn data_dir() -> PathBuf {
    let base = dirs::data_dir().unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("Candidatos");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn photos_dir() -> PathBuf {
    let dir = data_dir().join("fotos");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn db_path() -> PathBuf {
    if let Ok(p) = std::env::var("CANDIDATOS_DB") {
        return PathBuf::from(p);
    }
    data_dir().join("candidatos.db")
}

pub fn now() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

#[derive(Clone, Debug)]
pub struct Company {
    pub id: i64,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Fact {
    pub label: String,
    #[serde(default)]
    pub value: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Job {
    pub id: i64,
    pub company_id: Option<i64>,
    pub title: String,
    pub location: String,
    pub description: String,
    /// rascunho | buscando | ativa | pausada
    pub status: String,
    pub created_at: String,
    pub facts: Vec<Fact>,
    /// Colunas dinâmicas da planilha (atributos específicos desta vaga).
    pub columns: Vec<String>,
    pub target_count: i64,
}

#[derive(Clone, Debug)]
pub struct Stage {
    pub id: i64,
    pub job_id: i64,
    pub name: String,
    pub position: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CandidateInput {
    pub name: String,
    #[serde(default)]
    pub photo_url: Option<String>,
    #[serde(default, alias = "headline", alias = "cargo")]
    pub title: Option<String>,
    #[serde(default, alias = "empresa")]
    pub company: Option<String>,
    #[serde(default, alias = "local")]
    pub location: Option<String>,
    #[serde(default, alias = "linkedin")]
    pub linkedin_url: Option<String>,
    #[serde(default, alias = "fit", alias = "score")]
    pub fit_score: Option<i64>,
    #[serde(default, alias = "atributos")]
    pub attributes: BTreeMap<String, serde_json::Value>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default, alias = "phone", alias = "telefone")]
    pub whatsapp: Option<String>,
    #[serde(default, alias = "resumo")]
    pub summary: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Candidate {
    pub id: i64,
    pub job_id: i64,
    pub stage_id: Option<i64>,
    pub name: String,
    pub photo_url: Option<String>,
    pub photo_path: Option<String>,
    pub title: String,
    pub company: String,
    pub location: String,
    pub linkedin_url: String,
    pub fit_score: i64,
    pub attributes: BTreeMap<String, String>,
    pub email: String,
    pub whatsapp: String,
    pub summary: String,
    pub created_at: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct ContactEvent {
    pub id: i64,
    pub candidate_id: i64,
    /// linkedin | email | whatsapp | telefone
    pub channel: String,
    /// out | in | note
    pub direction: String,
    pub body: String,
    pub status: String,
    pub at: String,
}

#[derive(Clone, Debug)]
pub struct Message {
    pub id: i64,
    pub job_id: i64,
    /// user | assistant | tool | system | questions
    pub role: String,
    pub body: String,
    pub at: String,
}

pub struct Db {
    pub conn: Connection,
}

impl Db {
    pub fn open() -> Result<Self> {
        let path = db_path();
        let conn = Connection::open(&path)
            .with_context(|| format!("abrindo banco em {}", path.display()))?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let db = Self { conn };
        db.migrate()?;
        Ok(db)
    }

    #[cfg(test)]
    pub fn in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        let db = Self { conn };
        db.migrate()?;
        Ok(db)
    }

    fn migrate(&self) -> Result<()> {
        self.conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS companies (
                id INTEGER PRIMARY KEY,
                name TEXT NOT NULL UNIQUE
            );
            CREATE TABLE IF NOT EXISTS jobs (
                id INTEGER PRIMARY KEY,
                company_id INTEGER REFERENCES companies(id) ON DELETE SET NULL,
                title TEXT NOT NULL DEFAULT '',
                location TEXT NOT NULL DEFAULT '',
                description TEXT NOT NULL DEFAULT '',
                status TEXT NOT NULL DEFAULT 'rascunho',
                created_at TEXT NOT NULL,
                facts TEXT NOT NULL DEFAULT '[]',
                columns TEXT NOT NULL DEFAULT '[]',
                target_count INTEGER NOT NULL DEFAULT 20
            );
            CREATE TABLE IF NOT EXISTS stages (
                id INTEGER PRIMARY KEY,
                job_id INTEGER NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
                name TEXT NOT NULL,
                position INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS candidates (
                id INTEGER PRIMARY KEY,
                job_id INTEGER NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
                stage_id INTEGER REFERENCES stages(id) ON DELETE SET NULL,
                name TEXT NOT NULL,
                photo_url TEXT,
                photo_path TEXT,
                title TEXT NOT NULL DEFAULT '',
                company TEXT NOT NULL DEFAULT '',
                location TEXT NOT NULL DEFAULT '',
                linkedin_url TEXT NOT NULL DEFAULT '',
                fit_score INTEGER NOT NULL DEFAULT 0,
                attributes TEXT NOT NULL DEFAULT '{}',
                email TEXT NOT NULL DEFAULT '',
                whatsapp TEXT NOT NULL DEFAULT '',
                summary TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS contacts (
                id INTEGER PRIMARY KEY,
                candidate_id INTEGER NOT NULL REFERENCES candidates(id) ON DELETE CASCADE,
                channel TEXT NOT NULL,
                direction TEXT NOT NULL,
                body TEXT NOT NULL,
                status TEXT NOT NULL DEFAULT '',
                at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS messages (
                id INTEGER PRIMARY KEY,
                job_id INTEGER NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
                role TEXT NOT NULL,
                body TEXT NOT NULL,
                at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS meta (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );
            "#,
        )?;
        Ok(())
    }

    /// Número que muda sempre que algo é gravado (por este processo ou por
    /// outro, como o `candidatos api` chamado pelo Claude Code).
    pub fn change_counter(&self) -> i64 {
        self.conn
            .query_row("PRAGMA data_version", [], |r| r.get(0))
            .unwrap_or(0)
    }

    pub fn meta(&self, key: &str) -> Option<String> {
        self.conn
            .query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
            .optional()
            .ok()
            .flatten()
    }

    pub fn set_meta(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO meta(key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    // ---------- empresas ----------

    pub fn companies(&self) -> Result<Vec<Company>> {
        let mut st = self
            .conn
            .prepare("SELECT id, name FROM companies ORDER BY name COLLATE NOCASE")?;
        let rows = st
            .query_map([], |r| Ok(Company { id: r.get(0)?, name: r.get(1)? }))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn company_by_name(&self, name: &str) -> Result<i64> {
        let name = name.trim();
        if let Some(id) = self
            .conn
            .query_row(
                "SELECT id FROM companies WHERE name = ?1 COLLATE NOCASE",
                [name],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
        {
            return Ok(id);
        }
        self.conn
            .execute("INSERT INTO companies(name) VALUES (?1)", [name])?;
        Ok(self.conn.last_insert_rowid())
    }

    // ---------- vagas ----------

    fn job_from_row(r: &rusqlite::Row) -> rusqlite::Result<Job> {
        let facts: String = r.get(7)?;
        let columns: String = r.get(8)?;
        Ok(Job {
            id: r.get(0)?,
            company_id: r.get(1)?,
            title: r.get(2)?,
            location: r.get(3)?,
            description: r.get(4)?,
            status: r.get(5)?,
            created_at: r.get(6)?,
            facts: serde_json::from_str(&facts).unwrap_or_default(),
            columns: serde_json::from_str(&columns).unwrap_or_default(),
            target_count: r.get(9)?,
        })
    }

    const JOB_COLS: &'static str =
        "id, company_id, title, location, description, status, created_at, facts, columns, target_count";

    pub fn jobs(&self) -> Result<Vec<Job>> {
        let mut st = self.conn.prepare(&format!(
            "SELECT {} FROM jobs ORDER BY created_at DESC, id DESC",
            Self::JOB_COLS
        ))?;
        let rows = st
            .query_map([], Self::job_from_row)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn job(&self, id: i64) -> Result<Option<Job>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {} FROM jobs WHERE id = ?1", Self::JOB_COLS),
                [id],
                Self::job_from_row,
            )
            .optional()?)
    }

    pub fn create_job(&self, description: &str, company_id: Option<i64>) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO jobs(company_id, description, status, created_at) VALUES (?1, ?2, 'rascunho', ?3)",
            params![company_id, description, now()],
        )?;
        let id = self.conn.last_insert_rowid();
        for (i, s) in DEFAULT_STAGES.iter().enumerate() {
            self.conn.execute(
                "INSERT INTO stages(job_id, name, position) VALUES (?1, ?2, ?3)",
                params![id, s, i as i64],
            )?;
        }
        Ok(id)
    }

    pub fn save_job(&self, job: &Job) -> Result<()> {
        self.conn.execute(
            "UPDATE jobs SET company_id = ?2, title = ?3, location = ?4, description = ?5, status = ?6,
             facts = ?7, columns = ?8, target_count = ?9 WHERE id = ?1",
            params![
                job.id,
                job.company_id,
                job.title,
                job.location,
                job.description,
                job.status,
                serde_json::to_string(&job.facts)?,
                serde_json::to_string(&job.columns)?,
                job.target_count
            ],
        )?;
        Ok(())
    }

    pub fn set_job_status(&self, id: i64, status: &str) -> Result<()> {
        self.conn
            .execute("UPDATE jobs SET status = ?2 WHERE id = ?1", params![id, status])?;
        Ok(())
    }

    pub fn delete_job(&self, id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM jobs WHERE id = ?1", [id])?;
        Ok(())
    }

    // ---------- etapas ----------

    pub fn stages(&self, job_id: i64) -> Result<Vec<Stage>> {
        let mut st = self.conn.prepare(
            "SELECT id, job_id, name, position FROM stages WHERE job_id = ?1 ORDER BY position, id",
        )?;
        let rows = st
            .query_map([job_id], |r| {
                Ok(Stage { id: r.get(0)?, job_id: r.get(1)?, name: r.get(2)?, position: r.get(3)? })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn add_stage(&self, job_id: i64, name: &str, before: Option<&str>) -> Result<i64> {
        let stages = self.stages(job_id)?;
        if let Some(s) = stages.iter().find(|s| s.name.eq_ignore_ascii_case(name.trim())) {
            return Ok(s.id);
        }
        // Por padrão a nova etapa entra antes de "Descartado".
        let before = before
            .map(|b| b.to_string())
            .or_else(|| stages.iter().find(|s| s.name == "Descartado").map(|s| s.name.clone()));
        let pos = match before.and_then(|b| stages.iter().position(|s| s.name.eq_ignore_ascii_case(&b))) {
            Some(i) => i as i64,
            None => stages.len() as i64,
        };
        self.conn.execute(
            "UPDATE stages SET position = position + 1 WHERE job_id = ?1 AND position >= ?2",
            params![job_id, pos],
        )?;
        self.conn.execute(
            "INSERT INTO stages(job_id, name, position) VALUES (?1, ?2, ?3)",
            params![job_id, name.trim(), pos],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn rename_stage(&self, stage_id: i64, name: &str) -> Result<()> {
        self.conn
            .execute("UPDATE stages SET name = ?2 WHERE id = ?1", params![stage_id, name])?;
        Ok(())
    }

    pub fn remove_stage(&self, job_id: i64, name: &str) -> Result<bool> {
        let stages = self.stages(job_id)?;
        let Some(stage) = stages.iter().find(|s| s.name.eq_ignore_ascii_case(name.trim())) else {
            return Ok(false);
        };
        let first = stages.iter().find(|s| s.id != stage.id).map(|s| s.id);
        self.conn.execute(
            "UPDATE candidates SET stage_id = ?2 WHERE stage_id = ?1",
            params![stage.id, first],
        )?;
        self.conn.execute("DELETE FROM stages WHERE id = ?1", [stage.id])?;
        Ok(true)
    }

    pub fn stage_by_name(&self, job_id: i64, name: &str) -> Result<Option<Stage>> {
        let n = normalize(name);
        Ok(self
            .stages(job_id)?
            .into_iter()
            .find(|s| normalize(&s.name) == n)
            .or_else(|| {
                self.stages(job_id)
                    .ok()?
                    .into_iter()
                    .find(|s| normalize(&s.name).starts_with(&n) || n.starts_with(&normalize(&s.name)))
            }))
    }

    // ---------- candidatos ----------

    fn candidate_from_row(r: &rusqlite::Row) -> rusqlite::Result<Candidate> {
        let attrs: String = r.get(11)?;
        Ok(Candidate {
            id: r.get(0)?,
            job_id: r.get(1)?,
            stage_id: r.get(2)?,
            name: r.get(3)?,
            photo_url: r.get(4)?,
            photo_path: r.get(5)?,
            title: r.get(6)?,
            company: r.get(7)?,
            location: r.get(8)?,
            linkedin_url: r.get(9)?,
            fit_score: r.get(10)?,
            attributes: serde_json::from_str(&attrs).unwrap_or_default(),
            email: r.get(12)?,
            whatsapp: r.get(13)?,
            summary: r.get(14)?,
            created_at: r.get(15)?,
        })
    }

    const CAND_COLS: &'static str = "id, job_id, stage_id, name, photo_url, photo_path, title, company, location, linkedin_url, fit_score, attributes, email, whatsapp, summary, created_at";

    pub fn candidates(&self, job_id: i64) -> Result<Vec<Candidate>> {
        let mut st = self.conn.prepare(&format!(
            "SELECT {} FROM candidates WHERE job_id = ?1 ORDER BY fit_score DESC, id",
            Self::CAND_COLS
        ))?;
        let rows = st
            .query_map([job_id], Self::candidate_from_row)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn candidate_counts(&self) -> Result<BTreeMap<i64, i64>> {
        let mut st = self
            .conn
            .prepare("SELECT job_id, COUNT(*) FROM candidates GROUP BY job_id")?;
        let rows = st
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))?
            .collect::<Result<BTreeMap<_, _>, _>>()?;
        Ok(rows)
    }

    /// Encontra um candidato pelo id numérico, pela URL do LinkedIn ou pelo nome.
    pub fn find_candidate(&self, job_id: i64, key: &str) -> Result<Option<Candidate>> {
        let cands = self.candidates(job_id)?;
        if let Ok(id) = key.trim().parse::<i64>() {
            if let Some(c) = cands.iter().find(|c| c.id == id) {
                return Ok(Some(c.clone()));
            }
        }
        let k = normalize(key);
        if let Some(c) = cands.iter().find(|c| !c.linkedin_url.is_empty() && c.linkedin_url == key.trim()) {
            return Ok(Some(c.clone()));
        }
        if let Some(c) = cands.iter().find(|c| normalize(&c.name) == k) {
            return Ok(Some(c.clone()));
        }
        Ok(cands.into_iter().find(|c| normalize(&c.name).contains(&k)))
    }

    /// Insere (ou atualiza, se o mesmo LinkedIn já existir) um candidato.
    pub fn upsert_candidate(&self, job_id: i64, input: &CandidateInput) -> Result<i64> {
        let attrs: BTreeMap<String, String> = input
            .attributes
            .iter()
            .map(|(k, v)| {
                let s = match v {
                    serde_json::Value::String(s) => s.clone(),
                    serde_json::Value::Null => String::new(),
                    other => other.to_string(),
                };
                (k.clone(), s)
            })
            .collect();

        let existing = match input.linkedin_url.as_deref().filter(|u| !u.is_empty()) {
            Some(url) => self
                .conn
                .query_row(
                    "SELECT id FROM candidates WHERE job_id = ?1 AND linkedin_url = ?2",
                    params![job_id, url],
                    |r| r.get::<_, i64>(0),
                )
                .optional()?,
            None => self
                .conn
                .query_row(
                    "SELECT id FROM candidates WHERE job_id = ?1 AND name = ?2",
                    params![job_id, input.name.trim()],
                    |r| r.get::<_, i64>(0),
                )
                .optional()?,
        };

        if let Some(id) = existing {
            let cur = self
                .candidates(job_id)?
                .into_iter()
                .find(|c| c.id == id)
                .context("candidato sumiu")?;
            let mut merged = cur.attributes.clone();
            merged.extend(attrs);
            let pick = |new: &Option<String>, old: &str| -> String {
                new.clone().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| old.to_string())
            };
            self.conn.execute(
                "UPDATE candidates SET name = ?2, photo_url = COALESCE(?3, photo_url), title = ?4, company = ?5,
                 location = ?6, linkedin_url = ?7, fit_score = ?8, attributes = ?9, email = ?10, whatsapp = ?11, summary = ?12
                 WHERE id = ?1",
                params![
                    id,
                    if input.name.trim().is_empty() { cur.name.clone() } else { input.name.trim().to_string() },
                    input.photo_url,
                    pick(&input.title, &cur.title),
                    pick(&input.company, &cur.company),
                    pick(&input.location, &cur.location),
                    pick(&input.linkedin_url, &cur.linkedin_url),
                    input.fit_score.unwrap_or(cur.fit_score),
                    serde_json::to_string(&merged)?,
                    pick(&input.email, &cur.email),
                    pick(&input.whatsapp, &cur.whatsapp),
                    pick(&input.summary, &cur.summary),
                ],
            )?;
            return Ok(id);
        }

        let first_stage = self.stages(job_id)?.first().map(|s| s.id);
        self.conn.execute(
            "INSERT INTO candidates(job_id, stage_id, name, photo_url, title, company, location, linkedin_url,
             fit_score, attributes, email, whatsapp, summary, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                job_id,
                first_stage,
                input.name.trim(),
                input.photo_url,
                input.title.clone().unwrap_or_default(),
                input.company.clone().unwrap_or_default(),
                input.location.clone().unwrap_or_default(),
                input.linkedin_url.clone().unwrap_or_default(),
                input.fit_score.unwrap_or(0),
                serde_json::to_string(&attrs)?,
                input.email.clone().unwrap_or_default(),
                input.whatsapp.clone().unwrap_or_default(),
                input.summary.clone().unwrap_or_default(),
                now(),
            ],
        )?;
        let id = self.conn.last_insert_rowid();

        // Garante que cada atributo novo vire uma coluna da planilha.
        if let Some(mut job) = self.job(job_id)? {
            let mut changed = false;
            for k in input.attributes.keys() {
                if !job.columns.iter().any(|c| c == k) {
                    job.columns.push(k.clone());
                    changed = true;
                }
            }
            if changed {
                self.save_job(&job)?;
            }
        }
        Ok(id)
    }

    pub fn set_photo_path(&self, candidate_id: i64, path: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE candidates SET photo_path = ?2 WHERE id = ?1",
            params![candidate_id, path],
        )?;
        Ok(())
    }

    pub fn move_candidate(&self, candidate_id: i64, stage_id: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE candidates SET stage_id = ?2 WHERE id = ?1",
            params![candidate_id, stage_id],
        )?;
        Ok(())
    }

    // ---------- contato ----------

    pub fn contacts(&self, job_id: i64) -> Result<Vec<ContactEvent>> {
        let mut st = self.conn.prepare(
            "SELECT c.id, c.candidate_id, c.channel, c.direction, c.body, c.status, c.at
             FROM contacts c JOIN candidates k ON k.id = c.candidate_id
             WHERE k.job_id = ?1 ORDER BY c.at, c.id",
        )?;
        let rows = st
            .query_map([job_id], |r| {
                Ok(ContactEvent {
                    id: r.get(0)?,
                    candidate_id: r.get(1)?,
                    channel: r.get(2)?,
                    direction: r.get(3)?,
                    body: r.get(4)?,
                    status: r.get(5)?,
                    at: r.get(6)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn add_contact(
        &self,
        candidate_id: i64,
        channel: &str,
        direction: &str,
        body: &str,
        status: &str,
    ) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO contacts(candidate_id, channel, direction, body, status, at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![candidate_id, channel, direction, body, status, now()],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    // ---------- mensagens ----------

    pub fn messages(&self, job_id: i64) -> Result<Vec<Message>> {
        let mut st = self.conn.prepare(
            "SELECT id, job_id, role, body, at FROM messages WHERE job_id = ?1 ORDER BY id",
        )?;
        let rows = st
            .query_map([job_id], |r| {
                Ok(Message { id: r.get(0)?, job_id: r.get(1)?, role: r.get(2)?, body: r.get(3)?, at: r.get(4)? })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn add_message(&self, job_id: i64, role: &str, body: &str) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO messages(job_id, role, body, at) VALUES (?1, ?2, ?3, ?4)",
            params![job_id, role, body, now()],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn update_message(&self, id: i64, body: &str) -> Result<()> {
        self.conn
            .execute("UPDATE messages SET body = ?2 WHERE id = ?1", params![id, body])?;
        Ok(())
    }
}

/// Minúsculas e sem acentos, para comparar nomes digitados no chat.
pub fn normalize(s: &str) -> String {
    s.trim()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' | 'Á' | 'À' | 'Â' | 'Ã' | 'Ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' | 'Í' | 'Ì' | 'Î' | 'Ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' | 'Ó' | 'Ò' | 'Ô' | 'Õ' | 'Ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' | 'Ú' | 'Ù' | 'Û' | 'Ü' => 'u',
            'ç' | 'Ç' => 'c',
            c => c.to_ascii_lowercase(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn job_flow() {
        let db = Db::in_memory().unwrap();
        let co = db.company_by_name("Serena").unwrap();
        assert_eq!(db.company_by_name("serena").unwrap(), co);
        let job = db.create_job("Gestor de inside sales", Some(co)).unwrap();
        assert_eq!(db.stages(job).unwrap().len(), DEFAULT_STAGES.len());
        let mut input = CandidateInput { name: "Ana Souza".into(), ..Default::default() };
        input.linkedin_url = Some("https://linkedin.com/in/ana".into());
        input.attributes.insert("Tamanho da equipe".into(), serde_json::json!(25));
        let c = db.upsert_candidate(job, &input).unwrap();
        // mesmo LinkedIn atualiza em vez de duplicar
        input.fit_score = Some(90);
        assert_eq!(db.upsert_candidate(job, &input).unwrap(), c);
        assert_eq!(db.candidates(job).unwrap().len(), 1);
        assert_eq!(db.job(job).unwrap().unwrap().columns, vec!["Tamanho da equipe".to_string()]);
        let st = db.add_stage(job, "Teste prático", None).unwrap();
        let stages = db.stages(job).unwrap();
        assert_eq!(stages[stages.len() - 2].id, st);
        assert_eq!(stages.last().unwrap().name, "Descartado");
        let found = db.find_candidate(job, "ana").unwrap().unwrap();
        assert_eq!(found.id, c);
        assert!(db.stage_by_name(job, "entrevista").unwrap().is_some());
    }
}
