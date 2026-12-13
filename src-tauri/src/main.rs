#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod janela;
#[path = "captura/leitura_login.rs"]
mod perfil;
#[path = "aplicativo/armazenamento_portatil.rs"]
mod portatil;
#[path = "aplicativo/sincronizacao_google.rs"]
mod sincronizacao_google;

use std::path::PathBuf;

const PASTA_ANTIGA: &str = "usuario";
const DADOS_ANTIGOS: &[&str] = &[];

fn iniciar() -> Result<(), String> {
    let pasta = portatil::preparar()?;
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() == Some(std::ffi::OsStr::new("--importar-login")) {
        let entrada = args.next().ok_or("Informe o JSON do perfil")?;
        let destino = match args.next() {
            Some(p) => PathBuf::from(p),
            None => portatil::pasta_exportacao()?,
        };
        if args.next().is_some() {
            return Err("Parametros excedentes".into());
        }
        perfil::exportar(entrada.as_ref(), &destino)?;
        return Ok(());
    }
    janela::abrir(pasta)
}

fn main() {
    if let Err(erro) = iniciar() {
        if std::env::args_os().nth(1).as_deref() != Some(std::ffi::OsStr::new("--importar-login")) {
            rfd::MessageDialog::new()
                .set_level(rfd::MessageLevel::Error)
                .set_title("Exagogeas SW")
                .set_description(&erro)
                .show();
        }
        eprintln!("{erro}");
        std::process::exit(1);
    }
}
