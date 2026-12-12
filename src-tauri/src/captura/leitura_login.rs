use serde_json::Value;
use std::{
    fs::File,
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub(crate) struct Exportacao {
    pub destino: PathBuf,
    pub texto: String,
}

const MAX_BYTES: u64 = 64 * 1024 * 1024;

fn registros(
    valor: &Value,
    campo: &str,
    permite_mapa: bool,
    valido: impl Fn(&Value) -> bool,
) -> bool {
    match &valor[campo] {
        Value::Array(itens) => itens.iter().all(valido),
        Value::Object(itens) if permite_mapa => itens.values().all(valido),
        _ => false,
    }
}

fn id(valor: &Value, campo: &str) -> Option<u64> {
    valor[campo].as_u64().filter(|n| *n > 0)
}

/// Aceita apenas perfis completos ou respostas de login ja decodificadas.
pub(crate) fn exportar(entrada: &Path, pasta: &Path) -> Result<Exportacao, String> {
    let arquivo = File::open(entrada).map_err(|_| "Resposta inacessivel")?;
    let info = arquivo.metadata().map_err(|_| "Metadados inacessiveis")?;
    if !info.is_file() || info.len() > MAX_BYTES {
        return Err("Esperado arquivo regular de ate 64 MiB".into());
    }
    let mut bytes = Vec::new();
    arquivo
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Falha ao ler resposta")?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("Resposta excede 64 MiB".into());
    }
    let mut dados: Value = serde_json::from_slice(&bytes).map_err(|_| "JSON invalido")?;
    drop(bytes);
    if dados.get("command").is_some()
        && !matches!(
            dados["command"].as_str(),
            Some("HubUserLogin" | "GuestLogin")
        )
    {
        return Err("Resposta sem comando valido".into());
    }
    if dados.get("ret_code").is_some_and(|v| v.as_i64() != Some(0)) {
        return Err("Login sem sucesso".into());
    }
    let jogador = &dados["wizard_info"];
    let conta = id(jogador, "wizard_id").ok_or("wizard_id invalido")?;
    if jogador["wizard_name"]
        .as_str()
        .is_none_or(|s| s.trim().is_empty())
    {
        return Err("wizard_name ausente ou invalido".into());
    }
    let runa = |v: &Value| id(v, "rune_id").is_some();
    if !registros(&dados, "building_list", false, |v| {
        id(v, "building_id").is_some()
    }) {
        return Err("building_list ausente ou invalida".into());
    }
    if !registros(&dados, "unit_list", false, |v| {
        id(v, "unit_id").is_some()
            && id(v, "unit_master_id").is_some()
            && registros(v, "runes", true, runa)
    }) {
        return Err("unit_list ou runas equipadas ausentes ou invalidas".into());
    }
    if !registros(&dados, "runes", true, runa) {
        return Err("Inventario de runas ausente ou invalido".into());
    }
    if !registros(&dados, "rune_craft_item_list", false, |v| {
        id(v, "craft_item_id").is_some()
    }) {
        return Err("rune_craft_item_list ausente ou invalida".into());
    }
    let mapa = dados.as_object_mut().ok_or("invalid_json")?;
    mapa.retain(|k, _| "wizard_info unit_list unit_storage_normal_list unit_storage_list unit_marker_list runes artifacts rune_craft_item_list artifact_craft_item_list building_list inventory_info"
        .split_whitespace().any(|campo| k == campo));
    if let Some(wizard) = mapa.get_mut("wizard_info").and_then(Value::as_object_mut) {
        wizard.retain(|k, _| matches!(k.as_str(), "wizard_id" | "wizard_name"));
        if let Some(nome) = wizard.get_mut("wizard_name") {
            *nome = nome
                .as_str()
                .map(|n| Value::String(n.chars().take(128).collect()))
                .unwrap_or(Value::Null);
        }
    }
    for (campo, registros) in mapa {
        if campo != "wizard_info" {
            limitar_registros(registros);
        }
    }
    let texto = serde_json::to_string(&dados).map_err(|_| "invalid_json")?;
    let destino = pasta.join(format!("perfil_{conta}.json"));
    if entrada
        .canonicalize()
        .ok()
        .is_some_and(|p| destino.canonicalize().ok().as_ref() == Some(&p))
    {
        return Err("same_file".into());
    }
    std::fs::create_dir_all(pasta).map_err(|_| "write_failed")?;
    let mut temp = tempfile::NamedTempFile::new_in(pasta).map_err(|_| "write_failed")?;
    temp.write_all(texto.as_bytes())
        .and_then(|_| temp.as_file().sync_all())
        .map_err(|_| "write_failed")?;
    temp.persist(&destino).map_err(|_| "write_failed")?;
    Ok(Exportacao { destino, texto })
}

fn limitar_registros(valor: &mut Value) {
    match valor {
        Value::Object(mapa) => {
            mapa.retain(|chave, _| {
                !chave.is_empty() && chave.len() <= 20 && chave.bytes().all(|c| c.is_ascii_digit())
                    || "id wizard_id unit_id unit_master_id unit_level master_id class stars attribute building_id building_master_id building_level con atk def spd critical_rate critical_damage resist accuracy skills skill_id skill_level level lock_type runes rune_id slot_no slot set_id grade upgrade_curr pri_eff prefix_eff sec_eff occupied_id occupied_type originID ancient extra artifacts rid artifact_id type unit_style pri_effect sec_effects energy craft_item_id craft_type craft_type_id item_id item_master_id item_type quantity count number unit_count"
                    .split_whitespace().any(|campo| chave == campo)
            });
            mapa.values_mut().for_each(limitar_registros);
        }
        Value::Array(lista) => lista.iter_mut().for_each(limitar_registros),
        Value::String(texto) => {
            let digitos = texto.strip_prefix('-').unwrap_or(texto);
            if digitos.is_empty()
                || digitos.len() > 20
                || !digitos.bytes().all(|c| c.is_ascii_digit())
            {
                *valor = Value::Null;
            }
        }
        _ => {}
    }
}
