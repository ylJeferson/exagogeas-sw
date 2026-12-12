use crate::{portatil, sincronizacao_google as google};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::Mutex,
};
use tauri::{
    menu::{CheckMenuItem, Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager,
};

const INI: &str = "configuracao.ini";
static GRAVACAO: Mutex<()> = Mutex::new(());

struct Configuracao {
    destino: PathBuf,
    iniciar_minimizado: bool,
    icone_inicializado: Option<u64>,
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
    if let Some(id) = config.icone_inicializado {
        writeln!(temp, "icone_inicializado={id}").map_err(|_| "write_failed")?;
    }
    temp.as_file().sync_all().map_err(|_| "write_failed")?;
    temp.persist(base.join(INI)).map_err(|_| "write_failed")?;
    Ok(())
}

fn ler(base: &Path) -> Result<Configuracao, String> {
    match fs::read_to_string(base.join(INI)) {
        Ok(ini) => {
            let valor = |nome: &str| {
                ini.lines()
                    .filter_map(|linha| linha.trim().split_once('='))
                    .find(|(chave, _)| chave.trim() == nome)
                    .map(|(_, valor)| valor.trim())
            };
            let texto = valor("pasta_saida")
                .filter(|v| !v.is_empty())
                .ok_or("invalid_path")?;
            let pasta = base.join(texto);
            if !pasta.is_absolute() {
                return Err("invalid_path".into());
            }
            Ok(Configuracao {
                destino: pasta,
                iniciar_minimizado: valor("iniciar_minimizado")
                    .is_some_and(|v| v.eq_ignore_ascii_case("true")),
                icone_inicializado: valor("icone_inicializado").and_then(|v| v.parse().ok()),
            })
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Configuracao {
            destino: base.join("exportacoes"),
            iniciar_minimizado: false,
            icone_inicializado: None,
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
fn definir_inicio_minimizado(app: AppHandle, ativado: bool) -> Result<(), String> {
    salvar_inicio(&app, ativado)
}

fn salvar_inicio(app: &AppHandle, ativado: bool) -> Result<(), String> {
    let item = app.state::<CheckMenuItem<tauri::Wry>>();
    if let Err(erro) = atualizar(|config| config.iniciar_minimizado = ativado) {
        if let Ok(anterior) = iniciar_minimizado() {
            let _ = item.set_checked(anterior);
        }
        return Err(erro);
    }
    let _ = item.set_checked(ativado);
    let _ = app.emit("inicio-alterado", ativado);
    Ok(())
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
    let ocultar = config
        .as_ref()
        .is_ok_and(|config| config.iniciar_minimizado);
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| mostrar(app)))
        .manage(google::GoogleDesktop::default())
        .setup(move |app| {
            #[cfg(windows)]
            let pendente = config
                .ok()
                .filter(|c| matches!(inicializar_icone(c.icone_inicializado), Ok(false)));
            let abrir = MenuItem::with_id(app, "abrir", "Exagogeas SW", true, None::<&str>)?;
            let preferencias =
                MenuItem::with_id(app, "preferencias", "Configurações", true, None::<&str>)?;
            let inicio = CheckMenuItem::with_id(
                app,
                "inicio",
                "Iniciar minimizado",
                true,
                ocultar,
                None::<&str>,
            )?;
            let sair = MenuItem::with_id(app, "sair", "Sair", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&abrir, &preferencias, &inicio, &sair])?;
            app.manage(inicio);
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
                    "preferencias" => {
                        mostrar(app);
                        let _ = app.emit("abrir-configuracoes", ());
                    }
                    "inicio" => {
                        if let Ok(ativado) = app.state::<CheckMenuItem<tauri::Wry>>().is_checked() {
                            let _ = salvar_inicio(app, ativado);
                        }
                    }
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
            #[cfg(windows)]
            if let Some(config) = pendente {
                // O Explorer pode registrar o ícone alguns instantes após a criação.
                std::thread::spawn(move || {
                    for _ in 0..12 {
                        std::thread::sleep(std::time::Duration::from_millis(500));
                        if !matches!(inicializar_icone(config.icone_inicializado), Ok(false)) {
                            break;
                        }
                    }
                });
            }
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

// Preferência específica do Explorer no Windows 11. Não sobrescreve uma
// escolha posterior do usuário nem altera outros ícones da bandeja.
#[cfg(windows)]
fn inicializar_icone(anterior: Option<u64>) -> io::Result<bool> {
    use winreg::{
        enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE},
        RegKey,
    };
    let exe = std::env::current_exe()?;
    let exe = exe.to_string_lossy();
    let pasta =
        RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Control Panel\NotifyIconSettings")?;
    for nome in pasta.enum_keys().flatten() {
        let Ok(id) = nome.parse::<u64>() else {
            continue;
        };
        let Ok(chave) = pasta.open_subkey(&nome) else {
            continue;
        };
        let Ok(caminho) = chave.get_value::<String, _>("ExecutablePath") else {
            continue;
        };
        if !caminho.eq_ignore_ascii_case(&exe) {
            continue;
        }
        if anterior == Some(id) {
            return Ok(true);
        }
        let chave = pasta.open_subkey_with_flags(&nome, KEY_READ | KEY_SET_VALUE)?;
        if chave.get_value::<String, _>("ExecutablePath")? != caminho {
            continue;
        }
        if chave.get_value::<u32, _>("IsPromoted").ok() != Some(1) {
            chave.set_value("IsPromoted", &1u32)?;
        }
        atualizar(|config| config.icone_inicializado = Some(id)).map_err(io::Error::other)?;
        return Ok(true);
    }
    Ok(false)
}
