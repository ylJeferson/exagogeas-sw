import { invoke } from "@tauri-apps/api/core";
import { Link2, LoaderCircle, LogOut } from "lucide-react";
import { useEffect, useState } from "react";
import simboloGoogle from "./simbolo_google.svg";
import type { Copy } from "./idiomas";

type Vinculo = {
  status: "disconnected" | "pending" | "connected";
  conta: { id: string; email: string } | null;
};
export function SincronizacaoGoogle({ copy, onAccount }: { copy: Copy; onAccount: (email: string) => void }) {
  const [vinculo, setVinculo] = useState<Vinculo>();
  const [ocupado, setOcupado] = useState(false);
  const [mensagem, setMensagem] = useState("");

  function erro(error: unknown) {
    switch (String(error)) {
      case "not_configured": return copy.googleUnavailable;
      case "session_expired":
        setVinculo(undefined);
        return copy.googleExpired;
      default: return copy.googleError;
    }
  }

  useEffect(() => {
    let montado = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    async function atualizar() {
      try {
        const estado = await invoke<Vinculo>("google_estado");
        if (!montado) return;
        setVinculo(estado);
        if (estado.status === "pending") timer = setTimeout(atualizar, 1000);
      } catch (error) {
        if (!montado) return;
        setVinculo(undefined);
        setMensagem(String(error) === "session_expired" ? copy.googleExpired : copy.googleError);
      }
    }
    void atualizar();
    return () => { montado = false; if (timer) clearTimeout(timer); };
  }, [vinculo?.status, copy]);

  async function acao(comando: "google_iniciar" | "google_sair") {
    setOcupado(true);
    setMensagem("");
    try {
      setVinculo(await invoke<Vinculo>(comando));
    } catch (error) {
      setMensagem(erro(error));
    } finally {
      setOcupado(false);
    }
  }

  const conectado = vinculo?.status === "connected";
  useEffect(() => { onAccount(vinculo?.conta?.email ?? ""); }, [vinculo, onAccount]);
  const pendente = vinculo?.status === "pending";
  const entrar = !conectado && !pendente;
  return (
    <>
      <div className="settings-row">
        <span className="settings-icon"><Link2 size={20} /></span>
        <div className="settings-copy">
          <strong>{copy.googleAccount}</strong>
          {conectado && <p>{vinculo?.conta?.email}</p>}
          {pendente && <p>{copy.googlePending}</p>}
          {!conectado && !pendente && <p>{copy.googleDisconnected}</p>}
        </div>
        <button type="button" disabled={ocupado} aria-label={entrar ? copy.googleConnect : undefined} title={entrar ? copy.googleConnect : undefined} onClick={() => void acao(entrar ? "google_iniciar" : "google_sair")}>
          {ocupado ? <LoaderCircle className="spin" size={18} /> : entrar ? <img src={simboloGoogle} alt="" width={18} height={18} /> : <LogOut size={17} />}
          {!entrar && (conectado ? copy.googleLogout : copy.googleCancel)}
        </button>
      </div>
      {mensagem && <div className="privacy-row" role="status">{mensagem}</div>}
    </>
  );
}
