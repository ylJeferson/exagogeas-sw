use crate::{portatil, sincronizacao_google as google};
use std::{fs, io, path::PathBuf};
use tauri::{
    menu::{CheckMenuItem, Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager,
};

#[tauri::command]
fn iniciar_minimizado(app: AppHandle) -> Result<bool, String> {
    let ativado = portatil::inicio_minimizado(&portatil::preferencias()?)?;
    let item = app.state::<CheckMenuItem<tauri::Wry>>();
    if item.is_checked().ok() != Some(ativado) {
        let _ = item.set_checked(ativado);
    }
    Ok(ativado)
}

#[tauri::command]
fn definir_inicio_minimizado(app: AppHandle, ativado: bool) -> Result<(), String> {
    salvar_inicio(&app, ativado)
}

fn salvar_inicio(app: &AppHandle, ativado: bool) -> Result<(), String> {
    let item = app.state::<CheckMenuItem<tauri::Wry>>();
    if portatil::definir_inicio(ativado).is_err() {
        let _ = iniciar_minimizado(app.clone());
        return Err("write_failed".into());
    }
    let _ = item.set_checked(ativado);
    let _ = app.emit("inicio-alterado", ativado);
    Ok(())
}

#[tauri::command]
pub(crate) fn pasta_saida() -> Result<PathBuf, String> {
    portatil::pasta_exportacao().map_err(|_| "invalid_path".into())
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
        portatil::definir_saida(&pasta).map_err(|_| "write_failed")?;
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

pub(crate) fn abrir() -> Result<(), String> {
    let config = portatil::preferencias()?;
    if let Ok(destino) = pasta_saida() {
        let _ = fs::create_dir_all(destino);
    }
    let ocultar = portatil::inicio_minimizado(&config)?;
    #[cfg(windows)]
    let icone = portatil::valor(&config, "icone_inicializado").and_then(|v| v.parse().ok());
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| mostrar(app)))
        .manage(google::GoogleDesktop::default())
        .setup(move |app| {
            #[cfg(windows)]
            let pendente = matches!(inicializar_icone(icone), Ok(false));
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
            if pendente {
                // O Explorer pode registrar o ícone alguns instantes após a criação.
                std::thread::spawn(move || {
                    for _ in 0..12 {
                        std::thread::sleep(std::time::Duration::from_millis(500));
                        if !matches!(inicializar_icone(icone), Ok(false)) {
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
        portatil::editar_ini(|ini| portatil::definir(ini, "icone_inicializado", &id.to_string()))
            .map_err(io::Error::other)?;
        return Ok(true);
    }
    Ok(false)
}
