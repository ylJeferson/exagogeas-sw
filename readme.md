<p align="center"><img src="src-tauri/icons/icon.svg" alt="Exagogeas" width="72"></p>
<h1 align="center">Exagogeas SW</h1>

---

Aplicativo portátil para Windows que exporta um perfil de Summoners War a partir de um JSON completo ou de uma resposta de login já decodificada. Não lê a instalação do jogo nem intercepta tráfego.

<p align="center">
  <a href="https://github.com/ylJeferson/exagogeas-sw/archive/refs/heads/main.zip">Download do código</a> ·
  <a href="https://github.com/ylJeferson/exagogeas-sw/issues/new?title=Bug%3A%20">Reportar Bug</a> ·
  <a href="https://github.com/ylJeferson/exagogeas-sw/issues/new?title=Ideia%3A%20">Sugerir Ideias</a>
</p>

Gostou do projeto? Considere fazer uma [doação](https://www.paypal.com/donate/?business=3G3JKT9E3ZKXU&no_recurring=0&currency_code=BRL).

## Exportação

- Selecione um JSON com identificação do jogador, monstros, construções, runas e materiais de fabricação de runas. Limite de entrada: 64 MiB.
- O arquivo de saída contém os campos de perfil permitidos. O nome e o ID do jogador continuam sendo dados pessoais. Não compartilhe o arquivo em issues ou no Git.
- Uma entrada incompleta não substitui a exportação anterior.
- O login Google é opcional. Ao exportar pela interface com uma conta conectada, o aplicativo também tenta enviar o perfil filtrado ao Drive. A troca de jogador exige confirmação. Uma falha no envio não remove a cópia local.
- A sincronização exige a credencial OAuth de aplicativo para computador em **configuracao\google_desktop.json**. Ela não é distribuída com o projeto. Somente clientes do mesmo projeto Google Cloud usam o mesmo espaço privado no Drive. O login dura apenas a sessão atual.

## Execução

Requisitos de compilação no Windows: Node.js, pnpm, Rust com MSVC, ferramentas de compilação C++ e WebView2 Runtime.

~~~powershell
pnpm install --frozen-lockfile
pnpm desktop:build
~~~

Execute **src-tauri\target\release\exagogeas_sw.exe**. Para usar em outro computador com Windows e WebView2, leve apenas o executável. Não é necessário instalar o aplicativo nem iniciar um servidor local.

As duas edições usam a mesma raiz **C:\config\programas\exagogeas-sw**. Os perfis ficam em **exportacoes**. A pasta de saída e a opção **Iniciar minimizado** ficam em **configuracao\exagogeas.ini** e são compartilhadas com o Administrador. O arquivo vazio **exagogeas.lock** evita gravações simultâneas. Os dados da interface ficam em **configuracao\webview\exagogeas_sw**.

Ao atualizar, feche as versões antigas. A primeira abertura importa o destino de **exportacao.ini** e o estado da bandeja de **exagogeas_sw.ini**, mantendo a preferência de inicialização do Administrador se já definida. Arquivos com chaves desconhecidas são preservados. A edição Usuário não utiliza as configurações administrativas nem lê arquivos da instalação do jogo.

Em Configurações, **Iniciar minimizado** abre o aplicativo apenas na bandeja. Fechar a janela também a oculta. Clique no ícone **E** para restaurá-la ou escolha **Sair** no menu da bandeja para encerrar.

No Windows 11, ao registrar um novo ícone, o aplicativo tenta exibi-lo ao lado do relógio uma única vez. A posição final depende do Explorador. O menu do ícone também permite abrir **Configurações** e alternar **Iniciar minimizado**.

Para mudar a raiz de **todos** os dados, feche o programa e crie **exagogeas_sw.portatil.ini** ao lado do executável. Exemplo:

~~~ini
pasta_dados=D:\MeusDados
~~~

Nesse exemplo o destino padrão passa a ser **D:\MeusDados\exportacoes**. Para manter as exportações em comum, use a mesma raiz nas duas edições. Também é possível usar **pasta_dados=.\dados**, relativo ao executável. Não use pastas acessíveis a outras pessoas. O redirecionamento não move os arquivos existentes. Remova o INI portátil para voltar ao padrão.

Exportação local por linha de comando, sem login nem envio ao Drive:

~~~powershell
.\exagogeas_sw.exe --importar-login "D:\entrada.json"
.\exagogeas_sw.exe --importar-login "D:\entrada.json" "D:\perfis"
~~~

Um código de saída zero indica sucesso. O nome do arquivo é **perfil_&lt;id&gt;.json**.

## Tecnologias

Tauri, Rust, React, TypeScript e Vite.
