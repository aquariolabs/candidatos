//! `candidatos api ...`: comandos de linha usados pelo Claude Code para gravar
//! candidatos, mover no funil, criar etapas e registrar contatos.

use crate::db::{CandidateInput, Db};
use anyhow::{anyhow, bail, Context, Result};
use std::io::Read;

fn arg(args: &[String], name: &str) -> Option<String> {
    let flag = format!("--{name}");
    let prefix = format!("--{name}=");
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if *a == flag {
            return it.next().cloned();
        }
        if let Some(v) = a.strip_prefix(&prefix) {
            return Some(v.to_string());
        }
    }
    None
}

fn req(args: &[String], name: &str) -> Result<String> {
    arg(args, name).ok_or_else(|| anyhow!("faltou --{name}"))
}

fn job_id(args: &[String]) -> Result<i64> {
    req(args, "job")?.trim().parse().context("--job precisa ser o número da vaga")
}

fn data(args: &[String]) -> Result<String> {
    match arg(args, "data") {
        Some(d) if d != "-" => Ok(d),
        _ => {
            let mut s = String::new();
            std::io::stdin().read_to_string(&mut s)?;
            Ok(s)
        }
    }
}

/// Baixa a foto do perfil para a pasta local (best effort).
fn download_photo(db: &Db, candidate_id: i64, url: &str) {
    if !url.starts_with("http") {
        return;
    }
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(10)))
        .build()
        .new_agent();
    let Ok(resp) = agent.get(url).call() else { return };
    let ext = match resp.headers().get("content-type").and_then(|v| v.to_str().ok()) {
        Some(ct) if ct.contains("png") => "png",
        Some(ct) if ct.contains("webp") => "webp",
        _ => "jpg",
    };
    let Ok(bytes) = resp.into_body().with_config().limit(5 * 1024 * 1024).read_to_vec() else {
        return;
    };
    let path = crate::db::photos_dir().join(format!("{candidate_id}.{ext}"));
    if std::fs::write(&path, bytes).is_ok() {
        let _ = db.set_photo_path(candidate_id, &path.display().to_string());
    }
}

pub fn run(args: &[String]) -> Result<()> {
    let Some(cmd) = args.first() else {
        bail!("uso: candidatos api <add-candidate|move|add-stage|remove-stage|contact|list> --job N ...");
    };
    let rest = &args[1..];
    let db = Db::open()?;
    let out: serde_json::Value = match cmd.as_str() {
        "add-candidate" => {
            let job = job_id(rest)?;
            db.job(job)?.ok_or_else(|| anyhow!("vaga {job} não existe"))?;
            let raw = data(rest)?;
            let input: CandidateInput =
                serde_json::from_str(raw.trim()).context("JSON do candidato inválido")?;
            if input.name.trim().is_empty() {
                bail!("o candidato precisa de \"name\"");
            }
            let id = db.upsert_candidate(job, &input)?;
            if let Some(url) = input.photo_url.as_deref() {
                download_photo(&db, id, url);
            }
            serde_json::json!({"ok": true, "candidate_id": id})
        }
        "move" => {
            let job = job_id(rest)?;
            let c = db
                .find_candidate(job, &req(rest, "candidate")?)?
                .ok_or_else(|| anyhow!("candidato não encontrado"))?;
            let stage_name = req(rest, "stage")?;
            let stage = match db.stage_by_name(job, &stage_name)? {
                Some(s) => s.id,
                None => db.add_stage(job, &stage_name, None)?,
            };
            db.move_candidate(c.id, stage)?;
            serde_json::json!({"ok": true, "candidate_id": c.id, "stage_id": stage})
        }
        "add-stage" => {
            let job = job_id(rest)?;
            let id = db.add_stage(job, &req(rest, "name")?, arg(rest, "before").as_deref())?;
            serde_json::json!({"ok": true, "stage_id": id})
        }
        "remove-stage" => {
            let job = job_id(rest)?;
            let ok = db.remove_stage(job, &req(rest, "name")?)?;
            serde_json::json!({"ok": ok})
        }
        "contact" => {
            let job = job_id(rest)?;
            let c = db
                .find_candidate(job, &req(rest, "candidate")?)?
                .ok_or_else(|| anyhow!("candidato não encontrado"))?;
            let channel = arg(rest, "channel").unwrap_or_else(|| "linkedin".into());
            let direction = arg(rest, "direction").unwrap_or_else(|| "out".into());
            let body = match arg(rest, "body") {
                Some(b) => b,
                None => data(rest)?,
            };
            let status = arg(rest, "status").unwrap_or_else(|| {
                if direction == "in" { "respondido".into() } else { "enviado".into() }
            });
            let id = db.add_contact(c.id, &channel, &direction, body.trim(), &status)?;
            // Avança o funil automaticamente quando faz sentido.
            let target = match (direction.as_str(), status.as_str()) {
                (_, "agendado") => Some("Entrevista agendada"),
                ("in", _) => Some("Respondeu"),
                ("out", _) => Some("Contatado"),
                _ => None,
            };
            if let Some(t) = target {
                let stages = db.stages(job)?;
                let cur = stages.iter().position(|s| Some(s.id) == c.stage_id).unwrap_or(0);
                if let Some(pos) = stages.iter().position(|s| s.name == t) {
                    if pos > cur {
                        db.move_candidate(c.id, stages[pos].id)?;
                    }
                }
            }
            serde_json::json!({"ok": true, "contact_id": id})
        }
        "list" => {
            let job = job_id(rest)?;
            let stages = db.stages(job)?;
            let cands = db.candidates(job)?;
            serde_json::json!({
                "stages": stages.iter().map(|s| s.name.clone()).collect::<Vec<_>>(),
                "candidates": cands.iter().map(|c| serde_json::json!({
                    "id": c.id, "name": c.name, "title": c.title, "company": c.company,
                    "linkedin_url": c.linkedin_url, "fit_score": c.fit_score,
                    "email": c.email, "whatsapp": c.whatsapp,
                    "stage": stages.iter().find(|s| Some(s.id) == c.stage_id).map(|s| s.name.clone()),
                })).collect::<Vec<_>>()
            })
        }
        other => bail!("comando desconhecido: {other}"),
    };
    println!("{out}");
    Ok(())
}
