# Cliente Web Oficial (WebAssembly + WebGPU)

O cliente oficial do **Derust** roda diretamente no navegador desktop moderno via **Emscripten (WebAssembly)** + **WebGPU** (`emdawnwebgpu`), reutilizando o motor C++ original (`client/src/`) acoplado à camada de núcleo em Safe Rust (`services/tmclient-ffi`, 11 crates `tmclient-*`) e uma fina camada de tradução de plataforma em `client/src/platform/`.

O alvo nativo Linux (`wgpu-native` / `NULL`) é mantido como alvo de desenvolvimento, testes automatizados (`tmproject_characterization_tests`, `LoginClient`) e captura headless de screenshots. O legado Win32/D3D9/Launcher foi arquivado na tag Git `archive/win32-d3d9`.

---

## Arquitetura

```
Navegador Desktop (WebGPU + WASM, 1440×1080 4:3)
  web/index.html + web/shell.js + web/sw.js + TMProject.{js,wasm}
  ├─ GPU:    client/src/platform/d3d9_wgpu/ (D3D9 FFP → WGSL / WebGPU)
  ├─ Janela: client/src/platform/sdl_host.cpp (SDL2 + teclado/mouse + ImGui)
  ├─ Áudio:  client/src/platform/audio_sdl.cpp (Web Audio API + <audio> BGM)
  ├─ VFS:    client/src/platform/vfs.cpp (MEMFS + core.pack em OPFS + fetch sob demanda)
  └─ Rede:   client/src/platform/net_transport.cpp (WebSocket binário)
                 │ WSS (HTTPS 443)
                 ▼
Caddy (deploy/caddy/Caddyfile — TLS automático, bloqueio de /metrics)
                 │ HTTP/WS loopback (127.0.0.1:8080)
                 ▼
ws-bridge (services/ws-bridge — Safe Rust, gzip, Range 206, ETag, limites anti-DoS, /metrics)
                 │ TCP loopback (127.0.0.1:8281, fechado no firewall externo)
                 ▼
TMSrv + DBSrv + w2db (PostgreSQL)
```

---

## Pré-requisitos locais

- **Rust** estável com alvos `x86_64-unknown-linux-gnu` e `wasm32-unknown-emscripten`.
- **Emscripten SDK (`emsdk`)** instalado (ex.: `~/.local/emsdk`) para o build Web.
- **Linux dev/testes**: `cmake >= 3.24`, `ninja-build`, `pkg-config`, `libsdl2-dev`, `libfreetype-dev` e `wgpu-native` (opcional, em `~/.local/wgpu-native`, apenas para o alvo `TM_BACKEND=WEBGPU` nativo).

---

## Build de Desenvolvimento

### 1. Cliente Web (WASM + WebGPU)

```bash
source ~/.local/emsdk/emsdk_env.sh
emcmake cmake -S . -B build/wasm-webgpu -G Ninja \
  -DCMAKE_BUILD_TYPE=Release \
  -DTM_BACKEND=WEBGPU \
  -DDERUST_BUILD_TESTS=OFF
ninja -C build/wasm-webgpu -j 4
```

Saída: `build/wasm-webgpu/client/TMProject.js` e `build/wasm-webgpu/client/TMProject.wasm`.

### 2. Ponte HTTP + WebSocket (`ws-bridge`)

```bash
cargo build --manifest-path services/Cargo.toml --release --locked -p ws-bridge -j 4
```

### 3. Executar localmente

Com `DBSrv` e `TMSrv` rodando em `127.0.0.1:8281`:

```bash
./services/target/release/ws-bridge \
  --listen 127.0.0.1:8080 \
  --tmsrv 127.0.0.1:8281 \
  --web web \
  --dist build/wasm-webgpu/client \
  --assets build/derust-cliente/Derust
```

Abra `http://localhost:8080` em Chrome/Edge/Firefox com WebGPU habilitado. Para exibir o seletor manual de URL WebSocket na barra superior, abra `http://localhost:8080/?debug=1`.

### 4. Alvo Linux nativo (testes, `LoginClient` e smoke headless)

```bash
# Testes de caracterização e LoginClient (sem wgpu-native)
cmake --preset linux-tests
ninja -C build/linux-tests -j 4
ctest --test-dir build/linux-tests --output-on-failure

# Cliente Linux WebGPU (para depuração local e smoke headless)
cmake --preset linux-webgpu
ninja -C build/linux-webgpu -j 4
./build/linux-webgpu/client/TMProject \
  --dir build/derust-cliente/Derust \
  --headless --smoke-frames 5
```

---

## Deploy em Produção (VPS Linux)

O `tools/linux_deploy.py` empacota a árvore completa do servidor junto com o cliente Web (`WebClient/`) e gera a unit endurecida `systemd/w2-ws-bridge.service` + `systemd/ws-bridge.env.example`:

```bash
python3 tools/linux_deploy.py /opt/derust \
  --dbsrv services/target/release/DBSrv \
  --tmsrv services/target/release/TMSrv \
  --w2db services/target/release/w2db \
  --w2gm services/target/release/w2gm \
  --ws-bridge services/target/release/ws-bridge \
  --web-dir web \
  --wasm-dist build/wasm-webgpu/client \
  --client-assets /caminho/para/assets-do-cliente
```

### Checklist de VPS

1. **Firewall (`deploy/nftables/derust.nft`)**: apenas portas TCP `22`, `80` e `443` ficam expostas externamente. A porta `8281` do `TMSrv` e a `8080` do `ws-bridge` ficam 100% restritas ao loopback (`127.0.0.1`).
2. **Proxy reverso (`deploy/caddy/Caddyfile`)**: configure `play.<seu-dominio>` apontando para `127.0.0.1:8080` (com `/metrics` respondendo `403` para clientes externos e `flush_interval -1` para WebSockets).
3. **Variáveis de ambiente (`/etc/derust/ws-bridge.env`)**: ajuste `WS_BRIDGE_ALLOWED_ORIGIN=https://play.<seu-dominio>` e mantenha `--trust-proxy` habilitado atrás do Caddy.
4. **Observabilidade (`deploy/prometheus/`)**: o Prometheus local coleta `http://127.0.0.1:8080/metrics` (`derust_ws_bridge_*`) e dispara os alertas `WsBridgeFora` e `WsBridgeSaturado`.
