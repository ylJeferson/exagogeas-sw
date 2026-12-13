use std::{
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::OnceLock,
};

static PASTA: OnceLock<PathBuf> = OnceLock::new();

pub(crate) fn dados() -> &'static Path {
    PASTA.get().expect("Armazenamento nao inicializado")
}

fn raiz_dados() -> &'static Path {
    dados().parent().expect("Raiz da edicao indisponivel")
}

fn preferencia_saida() -> PathBuf {
    raiz_dados().join("configuracao/exportacao.ini")
}

fn ler_destino(ini: &str) -> Option<&str> {
    let mut aplicativo = false;
    for linha in ini.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if linha.starts_with('[') {
            aplicativo = linha.eq_ignore_ascii_case("[aplicativo]");
        } else if aplicativo {
            if let Some((chave, valor)) = linha.split_once('=') {
                if chave.trim().eq_ignore_ascii_case("pasta_saida") && !valor.trim().is_empty() {
                    return Some(valor.trim());
                }
            }
        }
    }
    None
}

pub(crate) fn pasta_exportacao() -> Result<PathBuf, String> {
    let ini = fs::read_to_string(preferencia_saida()).map_err(|e| e.to_string())?;
    let valor = ler_destino(&ini).ok_or("pasta_saida ausente em exportacao.ini")?;
    let destino = raiz_dados().join(valor);
    if !destino.is_absolute() {
        return Err("Pasta de exportacao invalida".into());
    }
    Ok(destino)
}

pub(crate) fn definir_saida(destino: &Path) -> Result<(), String> {
    let destino = std::path::absolute(destino).map_err(|e| e.to_string())?;
    gravar_destino(&destino, false).map_err(|e| e.to_string())
}

fn gravar_destino(destino: &Path, inicial: bool) -> io::Result<()> {
    let relativo = destino.strip_prefix(raiz_dados()).unwrap_or(destino);
    let texto = relativo.to_str().ok_or(io::ErrorKind::InvalidInput)?;
    if texto.contains(['\n', '\r']) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let arquivo = preferencia_saida();
    let mut temp = tempfile::NamedTempFile::new_in(arquivo.parent().unwrap())?;
    writeln!(
        temp,
        "[aplicativo]\npasta_saida={}",
        if texto.is_empty() { "." } else { texto }
    )?;
    temp.as_file().sync_all()?;
    if inicial {
        // As duas edicoes podem ser abertas pela primeira vez ao mesmo tempo.
        match temp.persist_noclobber(&arquivo) {
            Err(e) if e.error.kind() != io::ErrorKind::AlreadyExists => return Err(e.error),
            _ => {}
        }
    } else {
        temp.persist(&arquivo).map_err(|e| e.error)?;
    }
    Ok(())
}

fn preparar_saida() -> io::Result<()> {
    let padrao = raiz_dados().join("exportacoes");
    criar_privada(&raiz_dados().join("configuracao"))?;
    criar_privada(&padrao)?;
    if !preferencia_saida().try_exists()? {
        let antigo = match fs::read_to_string(dados().join("configuracao.ini")) {
            Ok(ini) => ini,
            Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(e),
        };
        let destino = match ler_destino(&antigo) {
            Some(valor) if Path::new(valor) != Path::new("exportacoes") => dados().join(valor),
            _ => padrao,
        };
        gravar_destino(&destino, true)?;
    }
    Ok(())
}

fn raiz(exe: &Path) -> Result<PathBuf, String> {
    let ini = exe.with_extension("portatil.ini");
    let texto = match fs::read_to_string(&ini) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Ok(PathBuf::from(r"C:\config\programas\exagogeas-sw"))
        }
        Err(e) => return Err(format!("{}: {e}", ini.display())),
    };
    let mut caminho = None;
    for linha in texto.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if linha.is_empty() || linha.starts_with([';', '#']) {
            continue;
        }
        let (chave, valor) = linha
            .split_once('=')
            .ok_or("Entrada invalida no INI portatil")?;
        let valor = valor.trim();
        if !chave.trim().eq_ignore_ascii_case("pasta_dados")
            || valor.is_empty()
            || caminho.is_some()
        {
            return Err(format!(
                "Use apenas pasta_dados=<caminho> em {}",
                ini.display()
            ));
        }
        let pasta = PathBuf::from(valor);
        if !pasta.is_absolute()
            && (pasta.has_root()
                || matches!(
                    pasta.components().next(),
                    Some(std::path::Component::Prefix(_))
                ))
        {
            return Err("Caminho ambiguo no INI portatil".into());
        }
        caminho = Some(
            exe.parent()
                .ok_or("Pasta do programa indisponivel")?
                .join(pasta),
        );
    }
    caminho.ok_or_else(|| "Falta pasta_dados no INI portatil".into())
}

pub(crate) fn preparar() -> Result<PathBuf, String> {
    let exe = env::current_exe().map_err(|e| e.to_string())?;
    let pasta = raiz(&exe)?.join(crate::EDICAO);
    fs::create_dir_all(pasta.parent().unwrap())
        .and_then(|_| criar_privada(&pasta))
        .map_err(|e| format!("Nao foi possivel acessar {}: {e}", pasta.display()))?;
    PASTA
        .set(pasta.clone())
        .map_err(|_| "Pasta ja configurada")?;
    preparar_saida().map_err(|e| format!("Falha ao preparar a pasta de exportacao: {e}"))?;
    // Antes de iniciar o Tauri, para que as preferencias do WebView acompanhem os dados.
    env::set_var("WEBVIEW2_USER_DATA_FOLDER", pasta.join("webview"));
    Ok(pasta)
}

#[cfg(windows)]
fn criar_privada(pasta: &Path) -> io::Result<()> {
    use std::{mem::size_of, os::windows::ffi::OsStrExt, ptr::null_mut};
    use windows_sys::Win32::{
        Foundation::{CloseHandle, LocalFree},
        Security::{
            Authorization::{
                ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
                SDDL_REVISION_1,
            },
            GetTokenInformation, TokenUser, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
        },
        Storage::FileSystem::CreateDirectoryW,
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    };
    // A pasta pai pode ser compartilhada por todos os usuarios do computador.
    let nome: Vec<_> = pasta.as_os_str().encode_wide().chain([0]).collect();
    unsafe {
        let mut token = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut buffer = [0usize; 128];
        let mut len = 0;
        let ok = GetTokenInformation(
            token,
            TokenUser,
            buffer.as_mut_ptr().cast(),
            size_of::<[usize; 128]>() as u32,
            &mut len,
        );
        let erro = io::Error::last_os_error();
        CloseHandle(token);
        if ok == 0 {
            return Err(erro);
        }
        let usuario = &*buffer.as_ptr().cast::<TOKEN_USER>();
        let mut sid = null_mut();
        if ConvertSidToStringSidW(usuario.User.Sid, &mut sid) == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut n = 0;
        while *sid.add(n) != 0 {
            n += 1;
        }
        let id = String::from_utf16_lossy(std::slice::from_raw_parts(sid, n));
        LocalFree(sid.cast());
        let regra: Vec<_> = format!("D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;{id})")
            .encode_utf16()
            .chain([0])
            .collect();
        let mut descritor = null_mut();
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            regra.as_ptr(),
            SDDL_REVISION_1,
            &mut descritor,
            null_mut(),
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        let seguranca = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descritor,
            bInheritHandle: 0,
        };
        let criado = CreateDirectoryW(nome.as_ptr(), &seguranca);
        let erro = io::Error::last_os_error();
        LocalFree(descritor);
        if criado == 0 {
            if erro.kind() != io::ErrorKind::AlreadyExists || !fs::symlink_metadata(pasta)?.is_dir()
            {
                return Err(erro);
            }
            fs::read_dir(pasta)?;
        }
    }
    Ok(())
}

#[cfg(not(windows))]
fn criar_privada(pasta: &Path) -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(pasta)
}
