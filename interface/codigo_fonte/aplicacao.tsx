import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { FileJson, Settings, FolderOpen, Globe2, FileCheck2, ShieldCheck, History, Cloud, HardDrive, LoaderCircle, MonitorCog, Power } from "lucide-react";
import { COPY } from "./idiomas";
import { SincronizacaoGoogle } from "./sincronizacao_google";

type Nuvem = { status: "synced" | "replace_required"; incomingId: string; currentId: string | null };
type Resultado = { destino: string; nuvem: Nuvem | null; falha: boolean };
type Idioma = keyof typeof COPY;

export default function App() {
  const [config, setConfig] = useState(false);
  const [idioma, setIdioma] = useState<Idioma>(() => {
    const idioma = localStorage.getItem("idioma") || navigator.language;
    return idioma.startsWith("pt") ? "pt-BR" : "en";
  });
  const [pasta, setPasta] = useState("");
  const [email, setEmail] = useState("");
  const [ultima, setUltima] = useState<Resultado>();
  const [erro, setErro] = useState<"invalid" | "failed" | "same" | "preferenceFailed">();
  const [ocupado, setOcupado] = useState(false);
  const [minimizado, setMinimizado] = useState<boolean>();
  const dialogo = useRef<HTMLDialogElement>(null);
  const t = COPY[idioma];

  useEffect(() => {
    document.documentElement.lang = idioma;
    localStorage.setItem("idioma", idioma);
  }, [idioma]);
  useEffect(() => {
    let ativo = true;
    const atualizarPreferencias = () => {
      void invoke<string>("pasta_saida").then(valor => { if (ativo) setPasta(valor); })
        .catch(() => { if (ativo) setErro("failed"); });
      void invoke<boolean>("iniciar_minimizado").then(valor => { if (ativo) setMinimizado(valor); })
        .catch(() => { if (ativo) setErro("preferenceFailed"); });
    };
    atualizarPreferencias();
    window.addEventListener("focus", atualizarPreferencias);
    const abrir = listen("abrir-configuracoes", () => setConfig(true));
    const inicio = listen<boolean>("inicio-alterado", ({ payload }) => setMinimizado(payload));
    return () => {
      ativo = false;
      window.removeEventListener("focus", atualizarPreferencias);
      for (const registro of [abrir, inicio]) void registro.then(remover => remover()).catch(() => {});
    };
  }, []);

  async function alternarInicio() {
    setOcupado(true);
    setErro(undefined);
    try {
      await invoke("definir_inicio_minimizado", { ativado: !minimizado });
      setMinimizado(!minimizado);
    } catch { setErro("preferenceFailed"); }
    finally { setOcupado(false); }
  }

  async function mudarPasta() {
    setOcupado(true);
    try {
      const nova = await invoke<string | null>("escolher_pasta");
      if (nova) { setPasta(nova); setErro(undefined); }
    } catch { setErro("failed"); }
    finally { setOcupado(false); }
  }

  async function exportar() {
    setOcupado(true);
    setErro(undefined);
    try {
      const resultado = await invoke<Resultado | null>("exportar_perfil");
      if (!resultado) return;
      setUltima(resultado);
      if (resultado.nuvem?.status === "replace_required") dialogo.current?.showModal();
    } catch (e) {
      setErro(e === "same_file" ? "same" : ["write_failed", "invalid_path"].includes(String(e)) ? "failed" : "invalid");
    } finally { setOcupado(false); }
  }

  async function resolver(substituir: boolean) {
    if (!ultima || ocupado) return;
    setOcupado(true);
    try {
      const nuvem = await invoke<Nuvem | null>("google_resolver_troca", { substituir });
      setUltima({ ...ultima, nuvem });
    } catch { setUltima({ ...ultima, nuvem: null, falha: true }); }
    finally { dialogo.current?.close(); setOcupado(false); }
  }

  return (
    <div className="app-shell">
      <aside>
        <div className="brand"><span>E</span><div>Exagogeas<small>{t.portable}</small></div></div>
        <nav>
          <button disabled={ocupado} aria-current={!config} onClick={() => setConfig(false)}><FileJson />{t.title}</button>
          <button disabled={ocupado} aria-current={config} onClick={() => setConfig(true)}><Settings />{t.settings}</button>
        </nav>
        <footer>{email ? <Cloud /> : <HardDrive />}<div>{email ? t.connected : t.session}{email && <small>{email}</small>}</div></footer>
      </aside>
      <main>
        <header>
          <label><Globe2 /><select value={idioma} aria-label={t.language} onChange={e => setIdioma(e.target.value as Idioma)}>
            <option value="pt-BR">PT</option><option value="en">EN</option>
          </select></label>
        </header>
        <div className="page">
          <h1>{config ? t.settings : t.title}</h1>
          {erro && <p role="alert">{t[erro]}</p>}
          <section hidden={!config}>
            <SincronizacaoGoogle key={ultima?.falha ? "erro" : "conta"} copy={t} onAccount={setEmail} />
            <div className="settings-row">
              <span className="settings-icon"><MonitorCog /></span>
              <div><strong>{t.startMinimized}</strong><p>{t.startMinimizedDescription}</p></div>
              <button type="button" className="settings-toggle" role="switch" aria-label={t.startMinimized}
                aria-checked={minimizado ?? false} disabled={ocupado || minimizado === undefined} onClick={alternarInicio}>
                <span className="toggle-track" aria-hidden="true" />
                {minimizado ? t.enabled : t.disabled}
              </button>
            </div>
            <div className="settings-row">
              <span className="settings-icon"><Power /></span>
              <div><strong>{t.startEngineAutomatically}</strong><p>{t.desktopCaptureUnavailable}</p></div>
            </div>
            <div className="settings-row">
              <span className="settings-icon"><ShieldCheck /></span>
              <div><strong>{t.tlsTermination}</strong><p>{t.desktopCaptureUnavailable}</p></div>
            </div>
            <div className="settings-row">
              <span className="settings-icon"><FolderOpen /></span>
              <div><strong>{t.folder}</strong><p>{pasta}</p></div>
              <button disabled={ocupado} onClick={mudarPasta} title={t.change} aria-label={t.change}><FolderOpen /></button>
            </div>
            <div className="privacy-row"><ShieldCheck />{t.privacy}</div>
          </section>
          <section hidden={config}>
            <div className="stage">
              <div className="symbol"><FileJson /></div>
              <h2>{t.input}</h2>
              <p>{t.format}</p>
              <button className="primary" disabled={ocupado || !pasta} onClick={exportar}>
                {ocupado ? <LoaderCircle className="spin" /> : <FolderOpen />}{ocupado ? t.saving : t.select}
              </button>
            </div>
            <div className="settings-row">
              <span className="settings-icon">{ultima ? <FileCheck2 /> : <History />}</span>
              <div role="status"><strong>{ultima ? ultima.falha ? t.saved : ultima.nuvem?.status === "synced" ? t.synced : t.local : t.recent}</strong>
                <p>{ultima?.destino || t.empty}</p>
              </div>
              <button title={t.folder} aria-label={t.folder} disabled={ocupado} onClick={() => setConfig(true)}><Settings /></button>
            </div>
          </section>
        </div>
      </main>
      <dialog ref={dialogo} aria-labelledby="troca" onCancel={e => { e.preventDefault(); void resolver(false); }}>
        <h2 id="troca">{t.other}</h2>
        <p>{t.from}: {ultima?.nuvem?.currentId || "?"}</p>
        <p>{t.to}: {ultima?.nuvem?.incomingId}</p>
        <div className="actions">
          <button disabled={ocupado} onClick={() => void resolver(false)}>{t.cancel}</button>
          <button className="primary" disabled={ocupado} onClick={() => void resolver(true)}>{t.replace}</button>
        </div>
      </dialog>
    </div>
  );
}
