# Candidatos

App de desktop (Windows) para buscar candidatos para vagas usando o Claude Code e o LinkedIn Sales Navigator.

Feito em Rust com [GPUI](https://gpui.rs) + [gpui-component](https://github.com/longbridge/gpui-component) (via `gpui-kit`), banco local SQLite.

## Como funciona

1. **Nova vaga**: cole a vaga do jeito que tiver. O app chama o Claude Code para ler o texto e devolve perguntas sobre o que realmente muda a busca (empresa, modelo de trabalho, tamanho da equipe, quantos candidatos…). Clique nas opções ou em "Outra resposta" e responda no chat.
2. **Cadastrar e buscar agora**: o app monta o prompt de hunting e chama o Claude Code com `--chrome`, que usa a extensão Claude in Chrome no Sales Navigator já logado.
3. Cada candidato encontrado é gravado na hora pelo próprio Claude, chamando `candidatos.exe api add-candidate ...`. A planilha e o funil atualizam ao vivo.
4. **Chat da vaga**: peça o que quiser ("entre em contato com os aprovados", "busque mais 10 com experiência em fintech"). Comandos simples o app resolve sozinho:
   - `nova etapa Teste prático`
   - `remover etapa Teste prático`
   - `mover Ana para Aprovado`
5. **Painéis à direita** (vários abertos ao mesmo tempo): Vaga, Candidatos (planilha só de leitura, com colunas específicas da vaga), Funil (arraste os cards entre etapas) e Contato (histórico por candidato e canal).

A barra lateral agrupa as vagas por **Empresa**, **Data** ou **Status**. O `+` ao lado de uma empresa abre uma nova vaga já nessa empresa.

## Requisitos no computador

- [Claude Code](https://docs.claude.com/claude-code) instalado e logado (`claude` no terminal pelo menos uma vez).
- Google Chrome com a extensão Claude in Chrome, logado no LinkedIn Sales Navigator.

O Claude roda com `--dangerously-skip-permissions` (autônomo, sem pedir aprovação a cada passo), como combinado.

## Dados

Tudo fica em `%APPDATA%\Candidatos\candidatos.db` (fotos em `%APPDATA%\Candidatos\fotos`). Na primeira abertura o app cria uma vaga de exemplo com dados fictícios; pode excluir pelo ícone de lixeira.

## Comandos `api` (usados pelo Claude Code)

```
candidatos api add-candidate --job N --data '{"name":"...","title":"...","company":"...","linkedin_url":"...","fit_score":80,"attributes":{"Coluna":"valor"}}'
candidatos api move --job N --candidate "Nome ou id" --stage "Etapa"
candidatos api add-stage --job N --name "Etapa" [--before "Outra etapa"]
candidatos api remove-stage --job N --name "Etapa"
candidatos api contact --job N --candidate "Nome" --channel linkedin|email|whatsapp --direction out|in --body "texto" [--status enviado|lido|respondido|agendado]
candidatos api list --job N
```

## Desenvolvimento

```
cargo run          # abre o app
cargo test         # testes do banco e do parser de stream-json
```

No Linux é preciso `libxkbcommon-dev` e `libxkbcommon-x11-dev`.

O instalador do Windows é gerado pelo GitHub Actions (`.github/workflows/windows.yml`) com Inno Setup. Cada push na `main` publica o instalador no release **ultima-versao**.
