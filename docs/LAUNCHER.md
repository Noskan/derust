# Launcher do cliente

O `Launcher.exe` fica na pasta do jogo dos jogadores. Ao abrir, ele baixa o manifest publicado na
VPS, deixa a pasta igual a ele e libera o botão Jogar, que abre o `TMProject.exe`. Assim uma
correção no cliente chega aos jogadores sem um `.zip` novo: basta publicar.

O código fica em `services/launcher` (Rust, no mesmo workspace do `w2db`):

| Parte | O que faz |
|---|---|
| `src/manifest.rs` | formato do manifest e validação dos caminhos |
| `src/update.rs` | atualização: conferência, download verificado, remoções, troca do próprio launcher e versão em `Launcher.idx` |
| `src/config.rs` | leitura de `launcher.cfg` (URL) e `Launcher.prefs` (quantidade de clientes `1..=5`) |
| `src/game_config.rs` | leitura e gravação atômica do `Config.bin` (resolução, janela/tela cheia, som e música) |
| `src/status.rs` | consulta de status do servidor (`serverlist.bin`, `serv00.htm` e porta `8281`) |
| `src/publish.rs` e `client-update` | manifest e objetos a partir da pasta do pacote |
| `src/gui.rs` e `src/main.rs` | o `Launcher` (`Launcher.exe` no Windows): interface multiplataforma em `eframe`/`egui` (`#![forbid(unsafe_code)]`, tema escuro, High-DPI) e o modo `--headless` |
| `assets/` e `build.rs` | brasão `crest_128.rgba.gz`, ícone Win32, manifesto High-DPI (`PerMonitorV2`) e metadados do `.exe` |
| `tests/end_to_end.rs` | publicação e atualização de ponta a ponta contra um servidor HTTP local |

## Formato

Na VPS, `/srv/derust/update` (servido pelo Caddy em `https://<domínio>/update/`):

- `manifest.txt`: uma linha por arquivo. `F <sha256> <tamanho> <caminho>` é arquivo do jogo,
  `K` é arquivo do jogador (só baixado quando falta: o `Config.bin`), `D <caminho>`
  é arquivo que saiu do jogo e deve ser apagado, e `L <sha256> <tamanho>` é o próprio
  `Launcher.exe`. O cabeçalho do `src/manifest.rs` tem o formato completo.
- `objects/<sha256>.gz`: o conteúdo de cada arquivo, compactado. O nome é o hash do arquivo
  descompactado, então um objeto nunca muda e arquivos iguais viram um objeto só. O pacote de
  934 MB vira 384 MB de objetos (o `.zip` tem 418 MB).

Os caminhos do manifest são relativos, em ASCII, sem `..`, sem letra de unidade e sem nomes de
dispositivo do Windows. O launcher recusa o manifest inteiro se um caminho sair da pasta do jogo.

## O que o launcher faz

1. Baixa o `manifest.txt`. Sem conexão, mostra o erro e deixa jogar mesmo assim ou tentar de novo.
2. Se o `Launcher.exe` publicado for outro, baixa o novo, troca os dois de nome (o Windows deixa
   renomear um `.exe` em uso), abre o novo e fecha. O novo apaga o `Launcher.exe.old`.
3. Confere cada arquivo: falta, tamanho diferente ou hash diferente vira download. Os hashes ficam
   no `Launcher.idx` com o tamanho e a data de cada arquivo; na abertura seguinte, um arquivo com o
   mesmo tamanho e a mesma data não é relido. A primeira conferência da pasta inteira leva uns
   20 s; as seguintes, uns 3 s.
4. Baixa cada objeto num `<arquivo>.derust-tmp`, confere tamanho e SHA-256 (três tentativas) e só
   então o põe no lugar. Com o jogo aberto, a troca falha com o aviso para fechar o jogo.
5. Apaga os arquivos `D`.

Na janela (que abre nativamente tanto no Windows quanto no Linux — no Linux, o botão **Jogar**
executa o `TMProject.exe` via `wine`), o jogador também vê a versão instalada/publicada, o status
do servidor (lido do `serv00.htm` e confirmado na porta `8281` do `serverlist.bin`), escolhe
quantos clientes abrir (`1×` a `5×`, alinhado ao limite por IP do `TMSrv` e forçando Modo Janela
acima de `1×`) e ajusta resolução, modo janela/tela cheia e volumes de som e música direto no
`Config.bin`.

Arquivos que o manifest não cita (prints, `WYD.log`) não são tocados. O registro vai para
`Launcher.log`, na pasta do jogo.

A URL vem do `launcher.cfg`, na pasta do jogo (`url = https://<domínio>/update/`). O HTTPS usa o
rustls com as raízes do `webpki-roots`, sem depender dos certificados do Windows.

Para testes e diagnóstico: `Launcher.exe --headless [--dir <pasta>] [--url <url>]` só atualiza e
escreve o andamento na saída.

## Publicar uma atualização

1. Monte a pasta dos jogadores com o launcher (o `TMProject.exe` e o `Launcher.exe` são os
   artefatos `derust-win32-Release` e `derust-launcher-win32` do CI):

   ```sh
   python3 tools/global_client_data.py package "<instalação do Global>" build/vps_client_overlay \
       TMProject.exe build/derust-cliente --site https://<domínio> \
       --launcher Launcher.exe --update-url https://<domínio>/update/
   ```

2. Gere o manifest e os objetos. Use sempre a mesma saída: os objetos que já existem não são
   refeitos e o manifest anterior, que fica lá, decide o que vira `D`.

   ```sh
   cargo run --release --manifest-path services/Cargo.toml --bin client-update -- \
       build build/derust-cliente/Derust build/client-update
   ```

   `--delete <caminho>` manda apagar um arquivo que nenhum manifest listou (o `extraitem.bin` do
   `.zip` antigo, por exemplo). Os `D` passam de uma publicação para a outra, para quem pular
   versões.

3. Envie para a VPS: os objetos primeiro, o manifest por último.

   ```sh
   tools/publish_client_update.sh build/client-update <host ssh>
   ```

   O rsync remoto roda como o usuário `derust`, com `sudo`. Um launcher que baixe durante a
   publicação vê o manifest antigo ou o novo inteiro, e os objetos dos dois existem.

4. De tempos em tempos, `client-update prune build/client-update` apaga os objetos que o manifest
   atual não usa. Na VPS, apague os mesmos depois (um `rsync --delete` dos objetos), quando ninguém
   estiver no meio de uma atualização.

## Limites

- O manifest não é assinado: a confiança é a do HTTPS do domínio. Para o teste fechado basta; para
  algo aberto, assine o manifest e confira a assinatura no launcher.
- O primeiro download pelo launcher, numa pasta vazia, baixa os 384 MB de objetos. O `.zip`
  continua sendo o caminho da primeira instalação; o launcher cuida das seguintes.
- Um download parado não tem tempo limite (só a conexão e a resposta têm). O jogador fecha o
  launcher e abre de novo.
