use chrono::{DateTime, SecondsFormat, TimeDelta, Utc};
use reqwest::{blocking::Client, Url};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use super::{resposta_json, ResultadoSync};

const DRIVE: &str = "https://www.googleapis.com/drive/v3/files";
const UPLOAD: &str =
    "https://www.googleapis.com/upload/drive/v3/files?uploadType=multipart&fields=id";
const APP: &str = "voithos_sw_conta_v1";
const MAX_SNAPSHOT: u64 = 20 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Lista {
    #[serde(default)]
    files: Vec<Arquivo>,
    next_page_token: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Arquivo {
    id: String,
    app_properties: Propriedades,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
struct Propriedades {
    updated_at: String,
    hash: String,
    generation: Option<String>,
    deleted: Option<String>,
}

impl Arquivo {
    fn excluido(&self) -> bool {
        self.app_properties.deleted.as_deref() == Some("true")
    }
}

fn hash(texto: &str) -> String {
    format!("{:x}", Sha256::digest(texto.as_bytes()))
}

fn data(texto: &str) -> Option<DateTime<Utc>> {
    let instante = DateTime::parse_from_rfc3339(texto)
        .ok()?
        .with_timezone(&Utc);
    (instante.to_rfc3339_opts(SecondsFormat::Millis, true) == texto).then_some(instante)
}

fn propriedades_validas(p: &Propriedades) -> bool {
    data(&p.updated_at).is_some()
        && p.hash.len() == 64
        && p.hash
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
        && p.generation.as_ref().is_none_or(|generation| {
            generation.split_once('/').is_some_and(|(timestamp, uuid)| {
                data(timestamp).is_some()
                    && uuid.len() == 36
                    && uuid
                        .bytes()
                        .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c) || c == b'-')
            })
        })
}

fn mais_recente(arquivos: &[Arquivo]) -> Option<&Arquivo> {
    let geracao = arquivos
        .iter()
        .filter_map(|a| a.app_properties.generation.as_deref())
        .max();
    fn chave(a: &Arquivo) -> (&str, bool, &str, &str) {
        (
            &a.app_properties.updated_at,
            a.excluido(),
            &a.app_properties.hash,
            &a.id,
        )
    }
    let ordem = |a: &&Arquivo, b: &&Arquivo| chave(a).cmp(&chave(b));
    let atuais = || {
        arquivos
            .iter()
            .filter(|a| a.app_properties.generation.as_deref() == geracao)
    };
    if geracao.is_some() {
        atuais()
            .filter(|a| !a.excluido())
            .max_by(ordem)
            .or_else(|| atuais().max_by(ordem))
    } else {
        atuais().max_by(ordem)
    }
}

fn listar(client: &Client, token: &str) -> Result<Vec<Arquivo>, String> {
    let mut arquivos = Vec::new();
    let mut pagina: Option<String> = None;
    for _ in 0..100 {
        let mut url = Url::parse(DRIVE).map_err(|_| "network_error")?;
        url.query_pairs_mut().extend_pairs([
            ("spaces", "appDataFolder"),
            (
                "q",
                &format!("trashed = false and appProperties has {{ key='app' and value='{APP}' }}"),
            ),
            ("pageSize", "1000"),
            ("fields", "nextPageToken,files(id,appProperties)"),
        ]);
        if let Some(pagina) = &pagina {
            url.query_pairs_mut().append_pair("pageToken", pagina);
        }
        let lista: Lista = resposta_json(
            client
                .get(url)
                .bearer_auth(token)
                .send()
                .map_err(|_| "network_error")?,
            2 * 1024 * 1024,
        )?;
        if lista
            .files
            .iter()
            .any(|a| a.id.is_empty() || !propriedades_validas(&a.app_properties))
        {
            return Err("network_error".into());
        }
        arquivos.extend(lista.files);
        if arquivos.len() > 10_000 {
            break;
        }
        pagina = lista.next_page_token;
        if pagina.is_none() {
            return Ok(arquivos);
        }
    }
    Err("network_error".into())
}

fn id_jogador(texto: &str) -> Result<String, String> {
    let perfil: Value = serde_json::from_str(texto).map_err(|_| "invalid_json")?;
    if !perfil["unit_list"].is_array() {
        return Err("invalid_json".into());
    }
    id_perfil(&perfil).ok_or_else(|| "invalid_json".into())
}

fn id_perfil(perfil: &Value) -> Option<String> {
    let id = &perfil["wizard_info"]["wizard_id"];
    id.as_u64()
        .filter(|n| (1..=9_007_199_254_740_991).contains(n))
        .map(|n| n.to_string())
        .or_else(|| {
            id.as_str()
                .filter(|s| {
                    !s.is_empty()
                        && s.len() <= 19
                        && !s.starts_with('0')
                        && s.bytes().all(|c| c.is_ascii_digit())
                })
                .map(str::to_owned)
        })
}

fn id_existente(client: &Client, token: &str, arquivo: &Arquivo) -> Result<Option<String>, String> {
    let mut url = Url::parse(DRIVE).map_err(|_| "network_error")?;
    url.path_segments_mut()
        .map_err(|_| "network_error")?
        .push(&arquivo.id);
    url.query_pairs_mut().append_pair("alt", "media");
    let dados: Value = resposta_json(
        client
            .get(url)
            .bearer_auth(token)
            .send()
            .map_err(|_| "network_error")?,
        MAX_SNAPSHOT,
    )?;
    let texto = dados["text"].as_str().ok_or("network_error")?;
    let p = &arquivo.app_properties;
    if hash(texto) != p.hash
        || dados["updatedAt"].as_str() != Some(&p.updated_at)
        || dados["generation"].as_str() != p.generation.as_deref()
        || dados["deleted"] == true
    {
        return Err("network_error".into());
    }
    let perfil: Value = serde_json::from_str(texto).map_err(|_| "network_error")?;
    if !perfil["unit_list"].is_array() {
        return Err("network_error".into());
    }
    Ok(id_perfil(&perfil))
}

fn gravar(
    client: &Client,
    token: &str,
    texto: &str,
    id: &str,
    atual: Option<&Arquivo>,
) -> Result<String, String> {
    let agora = Utc::now();
    let atualizado = atual
        .and_then(|a| data(&a.app_properties.updated_at))
        .and_then(|d| d.checked_add_signed(TimeDelta::milliseconds(1)))
        .map_or(agora, |d| agora.max(d));
    if atualizado > agora + TimeDelta::minutes(5) {
        return Err("sync_busy".into());
    }
    let atualizado = atualizado.to_rfc3339_opts(SecondsFormat::Millis, true);
    let hash = hash(texto);
    let mut metadados = json!({
        "name": "voithos_conta.json", "parents": ["appDataFolder"], "mimeType": "application/json",
        "appProperties": {"app": APP, "hash": hash, "updated_at": atualizado}
    });
    let mut dados = json!({
        "version": 1, "text": texto, "fileName": format!("perfil_{id}.json"),
        "updatedAt": atualizado, "hash": hash,
    });
    if let Some(geracao) = atual.and_then(|a| a.app_properties.generation.as_deref()) {
        metadados["appProperties"]["generation"] = json!(geracao);
        dados["generation"] = json!(geracao);
    }
    let dados = dados.to_string();
    if dados.len() as u64 > MAX_SNAPSHOT {
        return Err("invalid_json".into());
    }
    let limite = format!("exagogeas_{hash}");
    let corpo = format!("--{limite}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{metadados}\r\n--{limite}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{dados}\r\n--{limite}--\r\n");
    let res: Value = resposta_json(
        client
            .post(UPLOAD)
            .bearer_auth(token)
            .header(
                "Content-Type",
                format!("multipart/related; boundary={limite}"),
            )
            .body(corpo)
            .send()
            .map_err(|_| "network_error")?,
        16_384,
    )?;
    if res["id"].as_str().is_none_or(str::is_empty) {
        return Err("network_error".into());
    }
    Ok(hash)
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Versao {
    id: String,
    propriedades: Propriedades,
}

impl From<&Arquivo> for Versao {
    fn from(a: &Arquivo) -> Self {
        Self {
            id: a.id.clone(),
            propriedades: a.app_properties.clone(),
        }
    }
}

pub(super) fn sincronizar(
    client: &Client,
    token: &str,
    texto: &str,
    confirmado: Option<&Versao>,
) -> Result<ResultadoSync, String> {
    let id = id_jogador(texto)?;
    let arquivos = listar(client, token)?;
    let atual = mais_recente(&arquivos);
    let versao = atual.map(Versao::from);
    if confirmado.is_some() && confirmado != versao.as_ref() {
        return Err("sync_busy".into());
    }
    let sucesso = || ResultadoSync {
        status: "synced",
        current_id: None,
        incoming_id: Some(id.clone()),
        versao: None,
    };
    if let Some(arquivo) = atual.filter(|a| !a.excluido()) {
        let id_atual = id_existente(client, token, arquivo)?;
        if id_atual.as_deref() != Some(&id) && confirmado.is_none() {
            return Ok(ResultadoSync {
                status: "replace_required",
                current_id: id_atual,
                incoming_id: Some(id),
                versao,
            });
        }
        if arquivo.app_properties.hash == hash(texto) {
            return Ok(sucesso());
        }
    }
    if mais_recente(&listar(client, token)?).map(Versao::from) != versao {
        return Err("sync_busy".into());
    }
    // The site uses immutable snapshots and deletion generations, not an in-place update.
    let enviado = gravar(client, token, texto, &id, atual)?;
    let depois = listar(client, token)?;
    let vigente = mais_recente(&depois).ok_or("sync_busy")?;
    if vigente.app_properties.hash != enviado || vigente.excluido() {
        return Err("sync_busy".into());
    }
    Ok(sucesso())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn perfil_exige_identificacao_e_lista_de_monstros() {
        assert_eq!(
            id_jogador(r#"{"wizard_info":{"wizard_id":42},"unit_list":[]}"#).unwrap(),
            "42"
        );
        assert_eq!(
            id_jogador(r#"{"wizard_info":{"wizard_id":"42"},"unit_list":[]}"#).unwrap(),
            "42"
        );
        assert!(id_jogador(r#"{"wizard_info":{"wizard_id":42}}"#).is_err());
        assert!(id_jogador(r#"{"wizard_info":{"wizard_id":0},"unit_list":[]}"#).is_err());
    }

    #[test]
    fn marcadores_impedem_restaurar_uma_geracao_antiga() {
        let g = "2026-07-22T12:00:01.000Z/00000000-0000-0000-0000-000000000001";
        let criar = |id: &str, data: &str, generation: Option<&str>, deleted: bool| Arquivo {
            id: id.into(),
            app_properties: Propriedades {
                updated_at: data.into(),
                hash: hash(id),
                generation: generation.map(str::to_owned),
                deleted: deleted.then(|| "true".into()),
            },
        };
        let mut arquivos = vec![
            criar("antigo", "2026-07-22T12:00:02.000Z", None, false),
            criar("marcador", "2026-07-22T12:00:01.000Z", Some(g), true),
        ];
        assert_eq!(mais_recente(&arquivos).unwrap().id, "marcador");
        arquivos.push(criar("novo", "2026-07-22T12:00:03.000Z", Some(g), false));
        assert_eq!(mais_recente(&arquivos).unwrap().id, "novo");
    }
}
