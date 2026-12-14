use std::{
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::OnceLock,
};

static PASTA: OnceLock<PathBuf> = OnceLock::new();
pub(crate) const PREFERENCIAS: &str = "exagogeas.ini";

pub(crate) fn dados() -> &'static Path {
    PASTA.get().expect("Armazenamento nao inicializado")
}

fn raiz_dados() -> &'static Path {
    dados().parent().expect("Raiz dos dados indisponivel")
}

fn ler_ini(nome: &str) -> io::Result<String> {
    match fs::read_to_string(dados().join(nome)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        resultado => resultado,
    }
}

pub(crate) fn valor<'a>(ini: &'a str, chave: &str) -> Option<&'a str> {
    let mut aplicativo = false;
    for linha in ini.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if linha.starts_with('[') {
            aplicativo = linha.eq_ignore_ascii_case("[aplicativo]");
        } else if aplicativo {
            if let Some((nome, valor)) = linha.split_once('=') {
                if nome.trim().eq_ignore_ascii_case(chave) && !valor.trim().is_empty() {
                    return Some(valor.trim());
                }
            }
        }
    }
    None
}

// Mantem as demais chaves e secoes intactas, inclusive as desconhecidas.
pub(crate) fn definir(ini: &mut String, chave: &str, valor: &str) {
    let fim = if ini.contains("\r\n") { "\r\n" } else { "\n" };
    let mut pos = 0;
    let mut secao = None;
    for linha in ini.split_inclusive('\n') {
        let trecho = linha.trim_start_matches('\u{feff}').trim();
        if trecho.starts_with('[') {
            if secao.is_some() {
                break;
            }
            if trecho.eq_ignore_ascii_case("[aplicativo]") {
                secao = Some(pos + linha.len());
            }
        } else if secao.is_some()
            && trecho
                .split_once('=')
                .is_some_and(|(nome, _)| nome.trim().eq_ignore_ascii_case(chave))
        {
            let tamanho = linha.trim_end_matches(['\r', '\n']).len();
            ini.replace_range(pos..pos + tamanho, &format!("{chave}={valor}"));
            return;
        }
        pos += linha.len();
    }
    let indice = secao.unwrap_or(ini.len());
    let mut nova = String::new();
    if indice > 0 && !ini[..indice].ends_with('\n') {
        nova.push_str(fim);
    }
    if secao.is_none() {
        nova.push_str("[aplicativo]");
        nova.push_str(fim);
    }
    ini.insert_str(indice, &format!("{nova}{chave}={valor}{fim}"));
}

// O bloqueio fica fora do INI porque a gravacao atomica substitui o arquivo.
fn bloquear() -> io::Result<fs::File> {
    // O arquivo vazio permanece: exclui-lo ao fechar cria uma corrida no Windows.
    let trava = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(dados().join("exagogeas.lock"))?;
    trava.lock()?;
    Ok(trava)
}

fn gravar(ini: &str) -> io::Result<()> {
    let mut temp = tempfile::NamedTempFile::new_in(dados())?;
    temp.write_all(ini.as_bytes())?;
    temp.as_file().sync_all()?;
    let destino = dados().join(PREFERENCIAS);
    // Sincronizadores podem manter o arquivo aberto por alguns milissegundos.
    let mut esperas = [25, 50, 100, 200].into_iter();
    loop {
        match temp.persist(&destino) {
            Ok(_) => return Ok(()),
            Err(e) if cfg!(windows) && matches!(e.error.raw_os_error(), Some(5 | 32 | 33)) => {
                let Some(ms) = esperas.next() else {
                    return Err(e.error);
                };
                temp = e.file;
                std::thread::sleep(std::time::Duration::from_millis(ms));
            }
            Err(e) => return Err(e.error),
        }
    }
}

pub(crate) fn editar_ini(editar: impl FnOnce(&mut String)) -> Result<(), String> {
    let _trava = bloquear().map_err(|e| e.to_string())?;
    let anterior = preferencias()?;
    let mut ini = anterior.clone();
    editar(&mut ini);
    if ini == anterior {
        return Ok(());
    }
    gravar(&ini).map_err(|e| e.to_string())
}

pub(crate) fn inicio_minimizado(ini: &str) -> Result<bool, String> {
    match valor(ini, "iniciar_minimizado")
        .unwrap_or("false")
        .to_ascii_lowercase()
        .as_str()
    {
        "true" | "1" | "sim" => Ok(true),
        "false" | "0" | "nao" | "não" => Ok(false),
        _ => Err("iniciar_minimizado invalido".into()),
    }
}

pub(crate) fn definir_inicio(ativado: bool) -> Result<(), String> {
    editar_ini(|ini| {
        definir(
            ini,
            "iniciar_minimizado",
            if ativado { "true" } else { "false" },
        )
    })
}

pub(crate) fn preferencias() -> Result<String, String> {
    fs::read_to_string(dados().join(PREFERENCIAS)).map_err(|e| e.to_string())
}

pub(crate) fn destino(ini: &str) -> Result<PathBuf, String> {
    let valor = valor(ini, "pasta_saida").ok_or("pasta_saida ausente em exagogeas.ini")?;
    let destino = raiz_dados().join(valor);
    if !destino.is_absolute() {
        return Err("Pasta de exportacao invalida".into());
    }
    Ok(destino)
}

pub(crate) fn pasta_exportacao() -> Result<PathBuf, String> {
    destino(&preferencias()?)
}

pub(crate) fn definir_saida(destino: &Path) -> Result<(), String> {
    let destino = std::path::absolute(destino).map_err(|e| e.to_string())?;
    let relativo = destino.strip_prefix(raiz_dados()).unwrap_or(&destino);
    let texto = relativo.to_str().ok_or("Pasta invalida")?;
    if texto.contains(['\n', '\r']) {
        return Err("Pasta invalida".into());
    }
    editar_ini(|ini| {
        definir(
            ini,
            "pasta_saida",
            if texto.is_empty() { "." } else { texto },
        )
    })
}

fn apenas_preferencias(ini: &str, somente_saida: bool) -> bool {
    ini.trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim)
        .all(|linha| {
            linha.is_empty()
                || linha.eq_ignore_ascii_case("[aplicativo]")
                || linha.split_once('=').is_some_and(|(nome, _)| {
                    nome.trim() == "pasta_saida"
                        || (!somente_saida
                            && matches!(nome.trim(), "iniciar_minimizado" | "icone_inicializado"))
                })
        })
}

fn preparar_preferencias() -> io::Result<()> {
    criar_privada(&raiz_dados().join("exportacoes"))?;
    let atual = ler_ini(PREFERENCIAS)?;
    let usuario = ler_ini("exagogeas_sw.ini")?;
    let saida = ler_ini("exportacao.ini")?;
    let mut ini = atual.clone();
    if valor(&ini, "pasta_saida").is_none() {
        let pasta = valor(&saida, "pasta_saida")
            .or_else(|| valor(&usuario, "pasta_saida"))
            .unwrap_or("exportacoes");
        definir(&mut ini, "pasta_saida", pasta);
    }
    for (chave, padrao) in [
        ("iniciar_minimizado", Some("false")),
        ("icone_inicializado", None),
    ] {
        if valor(&ini, chave).is_none() {
            if let Some(v) = valor(&usuario, chave).or(padrao) {
                definir(&mut ini, chave, v);
            }
        }
    }
    if ini != atual {
        gravar(&ini)?;
    }
    // Mantem arquivos personalizados que contenham dados nao reconhecidos.
    for (nome, texto) in [("exagogeas_sw.ini", usuario), ("exportacao.ini", saida)] {
        if !texto.is_empty() && apenas_preferencias(&texto, nome == "exportacao.ini") {
            fs::remove_file(dados().join(nome))?;
        }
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

// A migracao so trata os itens conhecidos. Nunca mescla pastas nem substitui
// arquivos diferentes quando uma das edicoes ja usa o destino.
fn migrar_legado(base: &Path, webview: &Path) -> io::Result<()> {
    let antiga = base.join(crate::PASTA_ANTIGA);
    if !antiga.try_exists()? {
        return Ok(());
    }
    if !fs::symlink_metadata(&antiga)?.is_dir() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut itens = Vec::new();
    let mut adicionar = |nome: &str, destino: &Path| -> io::Result<()> {
        let origem = antiga.join(nome);
        if !origem.try_exists()? {
            return Ok(());
        }
        if fs::symlink_metadata(&origem)?.is_symlink() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let duplicado = destino.try_exists()?;
        if duplicado
            && (nome != "google_desktop.json"
                || !fs::symlink_metadata(destino)?.is_file()
                || fs::read(&origem)? != fs::read(destino)?)
        {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!(
                    "Conflito entre {} e {}",
                    origem.display(),
                    destino.display()
                ),
            ));
        }
        itens.push((origem, destino.to_path_buf(), duplicado));
        Ok(())
    };
    for nome in crate::DADOS_ANTIGOS {
        adicionar(nome, &dados().join(nome))?;
    }
    adicionar("webview", webview)?;
    adicionar("google_desktop.json", &dados().join("google_desktop.json"))?;
    // O Usuario pode ter criado o INI comum antes da primeira abertura do Administrador.
    let nome = concat!(env!("CARGO_PKG_NAME"), ".ini");
    let origem = antiga.join("configuracao.ini");
    let comum = ler_ini(PREFERENCIAS)?;
    let mesclar = nome == PREFERENCIAS
        && origem.try_exists()?
        && !comum.is_empty()
        && apenas_preferencias(&comum, false);
    if mesclar {
        if !fs::symlink_metadata(&origem)?.is_file() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let mut ini = fs::read_to_string(&origem)?;
        for chave in ["pasta_saida", "icone_inicializado", "iniciar_minimizado"] {
            if let Some(v) = valor(&comum, chave) {
                definir(&mut ini, chave, v);
            }
        }
        gravar(&ini)?;
        fs::remove_file(origem)?;
    } else {
        adicionar("configuracao.ini", &dados().join(nome))?;
    }
    let migrando = mesclar || !itens.is_empty();
    for (origem, destino, duplicado) in itens {
        if duplicado {
            fs::remove_file(origem)?;
        } else {
            fs::rename(origem, destino)?;
        }
    }
    if migrando && fs::read_dir(&antiga)?.next().is_none() {
        // No Windows, o OneDrive pode marcar até uma pasta vazia como somente leitura.
        #[cfg(windows)]
        if let Ok(meta) = fs::symlink_metadata(&antiga) {
            let mut permissoes = meta.permissions();
            if meta.is_dir() && permissoes.readonly() {
                permissoes.set_readonly(false);
                let _ = fs::set_permissions(&antiga, permissoes);
            }
        }
        // A limpeza nao deve bloquear o aplicativo depois de migrar os dados.
        let _ = fs::remove_dir(&antiga);
    }
    Ok(())
}

pub(crate) fn preparar() -> Result<PathBuf, String> {
    let exe = env::current_exe().map_err(|e| e.to_string())?;
    let base = raiz(&exe)?;
    let pasta = base.join("configuracao");
    fs::create_dir_all(&base)
        .and_then(|_| criar_privada(&pasta))
        .map_err(|e| format!("Nao foi possivel acessar {}: {e}", pasta.display()))?;
    PASTA
        .set(pasta.clone())
        .map_err(|_| "Pasta ja configurada")?;
    // Os dois processos podem usar o WebView2 ao mesmo tempo.
    let webview = pasta.join("webview").join(env!("CARGO_PKG_NAME"));
    fs::create_dir_all(pasta.join("webview")).map_err(|e| e.to_string())?;
    let _trava = bloquear().map_err(|e| format!("Erro ao abrir configuracao: {e}"))?;
    migrar_legado(&base, &webview).map_err(|e| format!("Falha ao migrar dados locais: {e}"))?;
    preparar_preferencias().map_err(|e| format!("Falha ao unificar preferencias: {e}"))?;
    env::set_var("WEBVIEW2_USER_DATA_FOLDER", webview);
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
