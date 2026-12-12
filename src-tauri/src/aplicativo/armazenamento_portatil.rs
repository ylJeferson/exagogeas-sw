use std::{
    env, fs, io,
    path::{Path, PathBuf},
    sync::OnceLock,
};

static PASTA: OnceLock<PathBuf> = OnceLock::new();

pub(crate) fn dados() -> &'static Path {
    PASTA.get().expect("Armazenamento nao inicializado")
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
