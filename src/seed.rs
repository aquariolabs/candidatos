//! Dados de exemplo para a primeira abertura, para dar para ver todas as janelas
//! funcionando antes da primeira busca real.

use crate::db::{CandidateInput, Db, Fact};
use anyhow::Result;

pub fn seed_if_empty(db: &Db) -> Result<()> {
    if db.meta("seeded").is_some() {
        return Ok(());
    }
    db.set_meta("seeded", "1")?;
    if !db.jobs()?.is_empty() {
        return Ok(());
    }

    let serena = db.company_by_name("Exemplo · Serena Planos")?;
    let job_id = db.create_job(
        "Gestor de inside sales para Belo Horizonte. Profissional que faz a gestão de uma equipe de vendas de telemarketing. O produto é plano funerário, mas pode ser qualquer produto. Remuneração de 10k PJ mais benefícios.",
        Some(serena),
    )?;
    let mut job = db.job(job_id)?.unwrap();
    job.title = "Gestor(a) de Inside Sales".into();
    job.location = "Belo Horizonte, MG".into();
    job.status = "ativa".into();
    job.target_count = 20;
    job.facts = vec![
        Fact { label: "Cargo".into(), value: Some("Gestor(a) de Inside Sales".into()) },
        Fact { label: "Local".into(), value: Some("Belo Horizonte, MG".into()) },
        Fact { label: "O que faz".into(), value: Some("Gere equipe de vendas de telemarketing".into()) },
        Fact { label: "Produto".into(), value: Some("Plano funerário (qualquer produto serve)".into()) },
        Fact { label: "Remuneração".into(), value: Some("R$ 10 mil PJ + benefícios".into()) },
        Fact { label: "Modelo".into(), value: Some("Presencial".into()) },
        Fact { label: "Tamanho da equipe".into(), value: Some("15 a 30 operadores".into()) },
        Fact { label: "Quantidade".into(), value: Some("20".into()) },
    ];
    job.columns = vec!["Tamanho da equipe".into(), "Anos em gestão".into(), "Segmento".into()];
    db.save_job(&job)?;

    let people: &[(&str, &str, &str, i64, &str, &str, &str)] = &[
        ("Mariana Albuquerque", "Coordenadora de Televendas", "Previdas Assistência", 92, "25", "6", "Assistência funeral"),
        ("Rafael Teixeira", "Gerente de Inside Sales", "Conecta Seguros", 88, "30", "5", "Seguros"),
        ("Juliana Pacheco", "Supervisora de Call Center", "Vivamais Planos", 81, "18", "4", "Planos de saúde"),
        ("Bruno Carvalho", "Head de Vendas Internas", "Mobi Telecom", 77, "40", "8", "Telecom"),
        ("Patrícia Lemos", "Coordenadora Comercial", "Grupo Zelo", 74, "12", "3", "Assistência funeral"),
        ("Thiago Moreira", "Gerente de Telemarketing", "CredFácil", 69, "35", "7", "Crédito"),
        ("Camila Rocha", "Líder de Inside Sales", "EduMais", 63, "10", "2", "Educação"),
        ("Diego Fernandes", "Supervisor de Vendas", "Lar Seguro", 58, "15", "3", "Seguros"),
    ];
    let mut ids = vec![];
    for (name, title, company, fit, team, years, seg) in people {
        let mut input = CandidateInput {
            name: name.to_string(),
            title: Some(title.to_string()),
            company: Some(company.to_string()),
            location: Some("Belo Horizonte, MG".into()),
            linkedin_url: Some(format!(
                "https://www.linkedin.com/in/{}",
                crate::db::normalize(name).replace(' ', "-")
            )),
            fit_score: Some(*fit),
            summary: Some(format!("{title} com equipe de {team} pessoas em {seg}.")),
            ..Default::default()
        };
        input.attributes.insert("Tamanho da equipe".into(), serde_json::json!(team));
        input.attributes.insert("Anos em gestão".into(), serde_json::json!(years));
        input.attributes.insert("Segmento".into(), serde_json::json!(seg));
        ids.push(db.upsert_candidate(job_id, &input)?);
    }

    let stages = db.stages(job_id)?;
    let st = |name: &str| stages.iter().find(|s| s.name == name).map(|s| s.id).unwrap();
    db.move_candidate(ids[0], st("Entrevista agendada"))?;
    db.move_candidate(ids[1], st("Respondeu"))?;
    db.move_candidate(ids[2], st("Contatado"))?;
    db.move_candidate(ids[3], st("Contatado"))?;
    db.move_candidate(ids[4], st("Aprovado"))?;
    db.move_candidate(ids[5], st("Aprovado"))?;
    db.move_candidate(ids[7], st("Descartado"))?;

    db.add_contact(ids[0], "linkedin", "out", "Oi Mariana! Estou recrutando para uma posição de gestão de inside sales em BH (equipe de telemarketing, 10k PJ + benefícios). Seu histórico na Previdas chamou atenção. Topa uma conversa rápida?", "enviado")?;
    db.add_contact(ids[0], "linkedin", "in", "Oi! Tenho interesse sim, pode me passar mais detalhes?", "respondido")?;
    db.add_contact(ids[0], "whatsapp", "out", "Mariana, aqui é do time de recrutamento. Consegue quinta às 10h para uma conversa de 30 minutos?", "enviado")?;
    db.add_contact(ids[0], "whatsapp", "in", "Quinta às 10h fechado!", "agendado")?;
    db.add_contact(ids[1], "linkedin", "out", "Oi Rafael! Tenho uma vaga de gestão de inside sales em BH que tem tudo a ver com sua experiência na Conecta. Posso te contar mais?", "enviado")?;
    db.add_contact(ids[1], "linkedin", "in", "Olá, pode sim. Qual o modelo de contratação?", "respondido")?;
    db.add_contact(ids[2], "email", "out", "Olá Juliana, tudo bem? Vi seu perfil e queria te apresentar uma oportunidade de gestão de televendas em BH.", "enviado")?;
    db.add_contact(ids[3], "linkedin", "out", "Oi Bruno! Estou com uma vaga de liderança de inside sales em BH. Teria interesse em conversar?", "lido")?;

    let m = |role: &str, body: &str| db.add_message(job_id, role, body);
    m("user", &job.description)?;
    m("assistant", "Entendi a vaga. Cadastrei como Gestor(a) de Inside Sales em Belo Horizonte, presencial, equipe de 15 a 30 operadores. Vou buscar no Sales Navigator.")?;
    m("tool", "Abrindo https://www.linkedin.com/sales/search/people\nPreenchendo filtro\nDigitando \"gerente inside sales\"\nFiltrando por Belo Horizonte\nLendo a página\nSalvando candidato\nSalvando candidato\nSalvando candidato")?;
    m("assistant", "Encontrei 8 candidatos com bom encaixe. Os melhores vêm de assistência funeral e seguros, com equipes entre 18 e 30 pessoas. Esta vaga é um exemplo: os dados são fictícios para você ver as janelas funcionando.")?;
    Ok(())
}
