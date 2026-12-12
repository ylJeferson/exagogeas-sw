use crate::{portatil, sincronizacao_google as google};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::Mutex,
};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager,
};

const INI: &str = "configuracao.ini";
static GRAVACAO: Mutex<()> = Mutex::new(());

struct Configuracao {
    destino: PathBuf,
    iniciar_minimizado: bool,
}

fn gravar(base: &Path, config: &Configuracao) -> Result<(), String> {
    let destino = &config.destino;
    let valor = destino
        .strip_prefix(base)
        .unwrap_or(destino)
        .to_str()
        .ok_or("invalid_path")?;
    if valor.contains(['\n', '\r']) {
        return Err("invalid_path".into());
    }
    let mut temp = tempfile::NamedTempFile::new_in(base).map_err(|_| "write_failed")?;
    let pasta = if valor.is_empty() { "." } else { valor };
    writeln!(
        temp,
        "[aplicativo]\npasta_saida={pasta}\niniciar_minimizado={}",
        config.iniciar_minimizado
    )
    .map_err(|_| "write_failed")?;
    temp.as_file().sync_all().map_err(|_| "write_failed")?;
    temp.persist(base.join(INI)).map_err(|_| "write_failed")?;
    Ok(())
}

fn ler(base: &Path) -> Result<Configuracao, String> {
    match fs::read_to_string(base.join(INI)) {
        Ok(ini) => {
            let texto = ini
                .lines()
                .map(str::trim)
                .find_map(|l| l.strip_prefix("pasta_saida="))
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .ok_or("invalid_path")?;
            let pasta = base.join(texto);
            if !pasta.is_absolute() {
                return Err("invalid_path".into());
            }
            let iniciar_minimizado = ini
                .lines()
                .filter_map(|linha| linha.trim().split_once('='))
                .find(|(chave, _)| chave.trim() == "iniciar_minimizado")
                .is_some_and(|(_, valor)| valor.trim().eq_ignore_ascii_case("true"));
            Ok(Configuracao {
                destino: pasta,
                iniciar_minimizado,
            })
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Configuracao {
            destino: base.join("exportacoes"),
            iniciar_minimizado: false,
        }),
        Err(_) => Err("invalid_path".into()),
    }
}

pub(crate) fn saida(base: &Path) -> Result<PathBuf, String> {
    Ok(ler(base)?.destino)
}

fn atualizar(alterar: impl FnOnce(&mut Configuracao)) -> Result<(), String> {
    let _guard = GRAVACAO.lock().map_err(|_| "write_failed")?;
    let base = portatil::dados();
    let mut config = ler(base)?;
    alterar(&mut config);
    gravar(base, &config)
}

#[tauri::command]
fn iniciar_minimizado() -> Result<bool, String> {
    Ok(ler(portatil::dados())?.iniciar_minimizado)
}

#[tauri::command]
fn definir_inicio_minimizado(ativado: bool) -> Result<(), String> {
    atualizar(|config| config.iniciar_minimizado = ativado)
}

#[tauri::command]
pub(crate) fn pasta_saida() -> Result<PathBuf, String> {
    saida(portatil::dados())
}

#[tauri::command]
async fn escolher_pasta() -> Result<Option<PathBuf>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let mut dialogo = rfd::FileDialog::new();
        if let Ok(atual) = pasta_saida() {
            dialogo = dialogo.set_directory(atual);
        }
        let Some(pasta) = dialogo.pick_folder() else {
            return Ok(None);
        };
        atualizar(|config| config.destino = pasta.clone())?;
        Ok(Some(pasta))
    })
    .await
    .map_err(|_| "write_failed")?
}

fn mostrar(app: &AppHandle) {
    if let Some(janela) = app.get_webview_window("main") {
        let _ = janela.unminimize();
        let _ = janela.show();
        let _ = janela.set_focus();
    }
}

pub(crate) fn abrir(base: PathBuf) -> Result<(), String> {
    let config = ler(&base);
    if let Ok(config) = &config {
        let _ = fs::create_dir_all(&config.destino);
    }
    let ocultar = config.is_ok_and(|config| config.iniciar_minimizado);
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| mostrar(app)))
        .manage(google::GoogleDesktop::default())
        .setup(move |app| {
            let abrir = MenuItem::with_id(app, "abrir", "Exagogeas SW", true, None::<&str>)?;
            let sair = MenuItem::with_id(app, "sair", "Sair", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&abrir, &sair])?;
            TrayIconBuilder::new()
                .icon(
                    app.default_window_icon()
                        .ok_or("Icone indisponivel")?
                        .clone(),
                )
                .tooltip("Exagogeas SW")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, evento| match evento.id().as_ref() {
                    "abrir" => mostrar(app),
                    "sair" => app.exit(0),
                    _ => (),
                })
                .on_tray_icon_event(|icone, evento| {
                    if matches!(
                        evento,
                        TrayIconEvent::Click {
                            button: MouseButton::Left,
                            button_state: MouseButtonState::Up,
                            ..
                        }
                    ) {
                        mostrar(icone.app_handle())
                    }
                })
                .build(app)?;
            if !ocultar {
                mostrar(app.handle());
            }
            Ok(())
        })
        .on_window_event(|janela, evento| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = evento {
                api.prevent_close();
                let _ = janela.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            pasta_saida,
            escolher_pasta,
            iniciar_minimizado,
            definir_inicio_minimizado,
            google::google_iniciar,
            google::google_estado,
            google::google_sair,
            google::exportar_perfil,
            google::google_resolver_troca
        ])
        .run(tauri::generate_context!())
        .map_err(|e| e.to_string())
}
