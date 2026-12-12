#[path = "oauth_google.rs"]
mod oauth_google;
#[path = "perfil_google_drive.rs"]
mod perfil_google_drive;

use oauth_google::{Login, Sessao};
use perfil_google_drive::Versao;
use reqwest::blocking::{Client, Response};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::json;
use std::{
    io::Read,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};
use tauri::State;

const LIMITE: u64 = 18 * 1024 * 1024;

#[derive(Default)]
pub(crate) struct GoogleDesktop(Arc<Mutex<Local>>);

#[derive(Default)]
struct Local {
    login: Option<Login>,
    sessao: Option<Sessao>,
    conta: Option<Conta>,
    troca: Option<(String, Versao)>,
}

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct Conta {
    #[serde(rename(deserialize = "sub"))]
    id: String,
    email: String,
}

#[derive(Serialize)]
pub(crate) struct Vinculo {
    status: &'static str,
    conta: Option<Conta>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ResultadoSync {
    status: &'static str,
    current_id: Option<String>,
    incoming_id: Option<String>,
    #[serde(skip)]
    versao: Option<Versao>,
}

fn cliente_google() -> Result<Client, String> {
    Client::builder()
        .timeout(Duration::from_secs(20))
        .redirect(reqwest::redirect::Policy::none())
        .https_only(true)
        .no_proxy()
        .build()
        .map_err(|_| "network_error".into())
}

#[cfg(target_os = "windows")]
fn abrir_navegador(url: &str) -> Result<(), String> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};

    let operacao: Vec<u16> = "open".encode_utf16().chain([0]).collect();
    let destino: Vec<u16> = url.encode_utf16().chain([0]).collect();
    let resultado = unsafe {
        ShellExecuteW(
            null_mut(),
            operacao.as_ptr(),
            destino.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };
    if resultado as isize <= 32 {
        return Err("network_error".into());
    }
    Ok(())
}

#[cfg(not(target_os = "windows"))]
fn abrir_navegador(url: &str) -> Result<(), String> {
    let comando = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(comando)
        .arg(url)
        .spawn()
        .map(|_| ())
        .map_err(|_| "network_error".into())
}

fn resposta_json<T: DeserializeOwned>(resposta: Response, limite: u64) -> Result<T, String> {
    if resposta.status().as_u16() == 401 {
        return Err("session_expired".into());
    }
    if !resposta.status().is_success() {
        return Err("network_error".into());
    }
    let mut bytes = Vec::new();
    resposta
        .take(limite + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "network_error")?;
    if bytes.len() as u64 > limite {
        return Err("network_error".into());
    }
    serde_json::from_slice(&bytes).map_err(|_| "network_error".into())
}

impl Local {
    fn vinculo(&self) -> Vinculo {
        Vinculo {
            status: if self.conta.is_some() {
                "connected"
            } else if self.login.is_some() {
                "pending"
            } else {
                "disconnected"
            },
            conta: self.conta.clone(),
        }
    }

    fn enviar(
        &mut self,
        texto: String,
        confirmado: Option<Versao>,
    ) -> Result<ResultadoSync, String> {
        let client = cliente_google()?;
        let token = self
            .sessao
            .as_mut()
            .ok_or("session_expired")?
            .acesso(&client)?;
        let resultado =
            perfil_google_drive::sincronizar(&client, token, &texto, confirmado.as_ref())?;
        self.troca = resultado.versao.clone().map(|versao| (texto, versao));
        Ok(resultado)
    }
}

async fn executar<T: Send + 'static>(
    estado: State<'_, GoogleDesktop>,
    operacao: impl FnOnce(&mut Local) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let estado = Arc::clone(&estado.inner().0);
    tauri::async_runtime::spawn_blocking(move || {
        let mut local = estado.lock().map_err(|_| "network_error")?;
        let resultado = operacao(&mut local);
        if resultado
            .as_ref()
            .is_err_and(|erro| erro == "session_expired")
        {
            *local = Local::default();
        }
        resultado
    })
    .await
    .map_err(|_| "network_error")?
}

#[tauri::command]
pub(crate) async fn google_iniciar(estado: State<'_, GoogleDesktop>) -> Result<Vinculo, String> {
    let config = crate::portatil::dados().join("google_desktop.json");
    executar(estado, move |local| {
        if local.login.is_some() || local.conta.is_some() {
            return Ok(local.vinculo());
        }
        let (login, url) = Login::iniciar(&config)?;
        abrir_navegador(url.as_str())?;
        local.login = Some(login);
        Ok(local.vinculo())
    })
    .await
}

#[tauri::command]
pub(crate) async fn google_estado(estado: State<'_, GoogleDesktop>) -> Result<Vinculo, String> {
    executar(estado, |local| {
        if let Some(login) = local.login.take() {
            match login.consultar(&cliente_google()?)? {
                Some((sessao, conta)) => {
                    local.sessao = Some(sessao);
                    local.conta = Some(conta);
                }
                None => local.login = Some(login),
            }
        }
        Ok(local.vinculo())
    })
    .await
}

#[tauri::command]
pub(crate) async fn google_sair(estado: State<'_, GoogleDesktop>) -> Result<Vinculo, String> {
    executar(estado, |local| {
        // Revoking the Google grant would also sign out the Voithos web client.
        *local = Local::default();
        Ok(local.vinculo())
    })
    .await
}

#[derive(Serialize)]
pub(crate) struct Resultado {
    destino: PathBuf,
    nuvem: Option<ResultadoSync>,
    falha: bool,
}

#[tauri::command]
pub(crate) async fn exportar_perfil(
    estado: State<'_, GoogleDesktop>,
) -> Result<Option<Resultado>, String> {
    executar(estado, |local| {
        let Some(arquivo) = rfd::FileDialog::new()
            .add_filter("JSON", &["json"])
            .pick_file()
        else {
            return Ok(None);
        };
        local.troca = None;
        let perfil = crate::perfil::exportar(&arquivo, &crate::janela::pasta_saida()?)?;
        let mut resultado = Resultado {
            destino: perfil.destino,
            nuvem: None,
            falha: false,
        };
        if local.conta.is_some() {
            let tamanho =
                serde_json::to_vec(&json!({ "text": &perfil.texto })).map(|v| v.len() as u64);
            if tamanho.is_ok_and(|n| n <= LIMITE) {
                match local.enviar(perfil.texto, None) {
                    Ok(resp) => resultado.nuvem = Some(resp),
                    Err(erro) => {
                        if erro == "session_expired" {
                            *local = Local::default();
                        }
                        resultado.falha = true;
                    }
                }
            } else {
                resultado.falha = true;
            }
        }
        Ok(Some(resultado))
    })
    .await
}

#[tauri::command]
pub(crate) async fn google_resolver_troca(
    estado: State<'_, GoogleDesktop>,
    substituir: bool,
) -> Result<Option<ResultadoSync>, String> {
    executar(estado, move |local| {
        let troca = local.troca.take();
        if !substituir {
            return Ok(None);
        }
        let (texto, versao) = troca.ok_or("sync_busy")?;
        local.enviar(texto, Some(versao)).map(Some)
    })
    .await
}
