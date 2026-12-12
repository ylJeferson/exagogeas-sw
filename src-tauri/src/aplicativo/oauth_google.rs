use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use reqwest::{blocking::Client, Url};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    path::Path,
    time::{Duration, Instant},
};

use super::{resposta_json, Conta};

const TOKEN: &str = "https://oauth2.googleapis.com/token";

#[derive(Deserialize)]
struct Configuracao {
    installed: Credencial,
}

#[derive(Deserialize)]
struct Credencial {
    client_id: String,
    client_secret: String,
}

pub(super) struct Login {
    cliente: String,
    escuta: TcpListener,
    retorno: Url,
    estado: String,
    verificador: String,
    segredo: String,
    prazo: Instant,
}

pub(super) struct Sessao {
    cliente: String,
    token: Token,
    segredo: String,
    expira: Instant,
}

#[derive(Deserialize)]
struct Token {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: u64,
}

fn aleatorio() -> Result<String, String> {
    let mut bytes = [0; 32];
    rustls::crypto::ring::default_provider()
        .secure_random
        .fill(&mut bytes)
        .map_err(|_| "network_error")?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

impl Login {
    pub fn iniciar(arquivo: &Path) -> Result<(Self, Url), String> {
        let config: Configuracao =
            serde_json::from_slice(&std::fs::read(arquivo).map_err(|_| "not_configured")?)
                .map_err(|_| "not_configured")?;
        let credencial = config.installed;
        if !credencial
            .client_id
            .ends_with(".apps.googleusercontent.com")
            || credencial.client_secret.trim().is_empty()
        {
            return Err("not_configured".into());
        }
        let escuta = TcpListener::bind(("127.0.0.1", 0)).map_err(|_| "network_error")?;
        escuta.set_nonblocking(true).map_err(|_| "network_error")?;
        let porta = escuta.local_addr().map_err(|_| "network_error")?.port();
        let retorno =
            Url::parse(&format!("http://127.0.0.1:{porta}/")).map_err(|_| "network_error")?;
        let estado = aleatorio()?;
        let verificador = aleatorio()?;
        let desafio = URL_SAFE_NO_PAD.encode(Sha256::digest(verificador.as_bytes()));
        let mut url = Url::parse("https://accounts.google.com/o/oauth2/v2/auth")
            .map_err(|_| "network_error")?;
        url.query_pairs_mut().extend_pairs([
            ("client_id", credencial.client_id.as_str()),
            ("redirect_uri", retorno.as_str()),
            ("response_type", "code"),
            (
                "scope",
                "openid email https://www.googleapis.com/auth/drive.appdata",
            ),
            ("access_type", "offline"),
            ("prompt", "select_account"),
            ("state", estado.as_str()),
            ("code_challenge", desafio.as_str()),
            ("code_challenge_method", "S256"),
        ]);
        Ok((
            Self {
                cliente: credencial.client_id,
                escuta,
                retorno,
                estado,
                verificador,
                segredo: credencial.client_secret,
                prazo: Instant::now() + Duration::from_secs(180),
            },
            url,
        ))
    }

    pub fn consultar(&self, client: &Client) -> Result<Option<(Sessao, Conta)>, String> {
        if Instant::now() > self.prazo {
            return Err("session_expired".into());
        }
        let (mut conexao, _) = match self.escuta.accept() {
            Ok(conexao) => conexao,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => return Ok(None),
            Err(_) => return Err("network_error".into()),
        };
        let timeout = Some(Duration::from_secs(1));
        conexao
            .set_read_timeout(timeout)
            .map_err(|_| "network_error")?;
        conexao
            .set_write_timeout(timeout)
            .map_err(|_| "network_error")?;
        let mut linha = String::new();
        let pedido = BufReader::new((&mut conexao).take(8192))
            .read_line(&mut linha)
            .ok()
            .filter(|&n| n < 8192)
            .and_then(|_| codigo_retorno(&linha, &self.retorno, &self.estado));
        let (status, mensagem) = match &pedido {
            Some(Ok(_)) => ("200 OK", "Retorno recebido. Volte ao Exagogeas."),
            Some(Err(_)) => ("400 Bad Request", "Login cancelado. Volte ao Exagogeas."),
            None => ("400 Bad Request", "Solicitacao invalida."),
        };
        let _ = write!(conexao, "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nCache-Control: no-store\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{mensagem}", mensagem.len());
        drop(conexao);
        let Some(codigo) = pedido else {
            return Ok(None);
        };
        let codigo = codigo?;
        let token = trocar(
            client,
            &self.cliente,
            &self.segredo,
            &[
                ("grant_type", "authorization_code"),
                ("code", codigo.as_str()),
                ("redirect_uri", self.retorno.as_str()),
                ("code_verifier", self.verificador.as_str()),
            ],
        )?;
        let conta: Conta = resposta_json(
            client
                .get("https://openidconnect.googleapis.com/v1/userinfo")
                .bearer_auth(&token.access_token)
                .send()
                .map_err(|_| "network_error")?,
            16_384,
        )?;
        if conta.id.is_empty() || conta.email.is_empty() {
            return Err("network_error".into());
        }
        let expira = Instant::now() + Duration::from_secs(token.expires_in.min(3600));
        Ok(Some((
            Sessao {
                cliente: self.cliente.clone(),
                token,
                expira,
                segredo: self.segredo.clone(),
            },
            conta,
        )))
    }
}

fn codigo_retorno(
    linha: &str,
    retorno: &Url,
    estado: &str,
) -> Option<Result<String, &'static str>> {
    let mut partes = linha.split_whitespace();
    if partes.next()? != "GET" {
        return None;
    }
    let alvo = partes.next()?;
    if !alvo.starts_with("/?") {
        return None;
    }
    let url = retorno.join(alvo).ok()?;
    let mut estados = url.query_pairs().filter(|(k, _)| k == "state");
    if estados.next()?.1 != estado || estados.next().is_some() {
        return None;
    }
    Some(
        url.query_pairs()
            .find(|(k, v)| k == "code" && !v.is_empty())
            .map(|(_, v)| v.into_owned())
            .ok_or("session_expired"),
    )
}

fn trocar(
    client: &Client,
    cliente: &str,
    segredo: &str,
    campos: &[(&str, &str)],
) -> Result<Token, String> {
    let mut formulario = vec![("client_id", cliente), ("client_secret", segredo)];
    formulario.extend_from_slice(campos);
    let resposta = client
        .post(TOKEN)
        .form(&formulario)
        .send()
        .map_err(|_| "network_error")?;
    if resposta.status().as_u16() == 400 {
        return Err("session_expired".into());
    }
    let token: Token = resposta_json(resposta, 16_384)?;
    if token.access_token.is_empty() || token.expires_in == 0 {
        return Err("session_expired".into());
    }
    Ok(token)
}

impl Sessao {
    pub fn acesso(&mut self, client: &Client) -> Result<&str, String> {
        let agora = Instant::now();
        if self.expira.saturating_duration_since(agora) <= Duration::from_secs(30) {
            let refresh = self
                .token
                .refresh_token
                .as_deref()
                .ok_or("session_expired")?;
            let mut novo = trocar(
                client,
                &self.cliente,
                &self.segredo,
                &[("grant_type", "refresh_token"), ("refresh_token", refresh)],
            )?;
            if novo.refresh_token.is_none() {
                novo.refresh_token = self.token.refresh_token.take();
            }
            self.expira = agora + Duration::from_secs(novo.expires_in.min(3600));
            self.token = novo;
        }
        Ok(&self.token.access_token)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn callback_exige_estado_e_caminho_corretos() {
        let uri = Url::parse("http://127.0.0.1:12345/").unwrap();
        assert_eq!(
            codigo_retorno("GET /?code=um%2Bdois&state=certo HTTP/1.1", &uri, "certo"),
            Some(Ok("um+dois".into()))
        );
        assert_eq!(
            codigo_retorno("GET /?code=valor&state=errado HTTP/1.1", &uri, "certo"),
            None
        );
        assert_eq!(
            codigo_retorno(
                "GET /?state=certo&state=errado&code=valor HTTP/1.1",
                &uri,
                "certo"
            ),
            None
        );
        assert_eq!(
            codigo_retorno("GET /favicon.ico?state=certo HTTP/1.1", &uri, "certo"),
            None
        );
        assert_eq!(
            codigo_retorno(
                "GET /?error=access_denied&state=certo HTTP/1.1",
                &uri,
                "certo"
            ),
            Some(Err("session_expired"))
        );
    }
}
