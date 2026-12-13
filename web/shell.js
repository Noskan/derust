(() => {
  const stage = document.getElementById('stage');
  const canvas = document.getElementById('canvas');
  const overlay = document.getElementById('overlay');
  const progressFill = document.getElementById('progressFill');
  const statusLine = document.getElementById('statusLine');
  const errorBox = document.getElementById('errorBox');
  const statsEl = document.getElementById('stats');
  const wsInput = document.getElementById('wsUrl');
  const resSelect = document.getElementById('resolution');
  const btnStart = document.getElementById('btnStart');
  const btnClearCache = document.getElementById('btnClearCache');
  const btnFullscreen = document.getElementById('btnFullscreen');
  const btnMute = document.getElementById('btnMute');
  const btnPreload = document.getElementById('btnPreload');

  const proto = window.location.protocol === 'https:' ? 'wss://' : 'ws://';
  const defaultWs = `${proto}${window.location.host}/ws`;
  wsInput.value = localStorage.getItem('derust.wsUrl') || defaultWs;
  const savedRes = localStorage.getItem('derust.resolution');
  if (savedRes && Array.from(resSelect.options).some((o) => o.value === savedRes)) {
    resSelect.value = savedRes;
  }

  let shellMuted = localStorage.getItem('derust.muted') === '1';
  let lazyFetchedCount = 0;
  let lazyFetchedBytes = 0;
  let booted = false;
  let activeModule = null;
  let manifestLazyFiles = [];
  let preloadRunning = false;
  let preloadAbort = false;
  let preloadDoneCount = 0;
  let opfsWriteChain = Promise.resolve();

  function applyMuteState() {
    btnMute.textContent = shellMuted ? 'Som: Mudo' : 'Som: ON';
    const st = window.__tmAudio;
    if (!st) return;
    st.shellMuted = shellMuted;
    if (st.masterGain) {
      const sfxGain = typeof st.sfxGainValue === 'number' ? st.sfxGainValue : 1.0;
      st.masterGain.gain.value = shellMuted ? 0.0 : sfxGain;
    }
    if (st.bgmEl) {
      st.bgmEl.muted = shellMuted;
      const bgmGain = typeof st.bgmGainValue === 'number' ? st.bgmGainValue : 0.7;
      st.bgmEl.volume = shellMuted ? 0.0 : bgmGain;
    }
  }
  applyMuteState();

  btnMute.addEventListener('click', () => {
    shellMuted = !shellMuted;
    localStorage.setItem('derust.muted', shellMuted ? '1' : '0');
    applyMuteState();
    canvas.focus();
  });

  wsInput.addEventListener('change', () => {
    const val = wsInput.value.trim();
    if (val) localStorage.setItem('derust.wsUrl', val);
  });

  resSelect.addEventListener('change', () => {
    localStorage.setItem('derust.resolution', resSelect.value);
  });

  function setStatus(msg, pct = null) {
    statusLine.textContent = msg;
    if (pct !== null) {
      progressFill.style.width = `${Math.max(0, Math.min(100, pct))}%`;
    }
  }

  function showError(msg) {
    errorBox.style.display = 'block';
    errorBox.textContent = msg;
    overlay.classList.remove('hidden');
  }

  function toggleFullscreen() {
    const target = stage || canvas;
    if (!document.fullscreenElement) {
      target.requestFullscreen?.().catch(() => {});
    } else {
      document.exitFullscreen?.().catch(() => {});
    }
  }

  window.onDerustError = (msg) => showError(msg);
  window.onDerustBooting = () => {
    setStatus('WebGPU pronto — iniciando cenas do WYD...', 100);
    setTimeout(() => {
      overlay.classList.add('hidden');
      canvas.focus();
    }, 250);
  };

  // Prevent browser shortcuts from stealing game keys when canvas is active
  window.addEventListener('keydown', (e) => {
    if (!booted) return;
    if (e.altKey && e.key === 'Enter') {
      e.preventDefault();
      toggleFullscreen();
      return;
    }
    if (e.key === 'Tab' || e.key === 'Alt' || /^F([1-9]|10)$/.test(e.key)) {
      e.preventDefault();
    }
  }, { passive: false });

  btnFullscreen.addEventListener('click', () => {
    toggleFullscreen();
    canvas.focus();
  });

  btnClearCache.addEventListener('click', async () => {
    try {
      if (navigator.storage?.getDirectory) {
        const root = await navigator.storage.getDirectory();
        await root.removeEntry('core.pack').catch(() => {});
        await root.removeEntry('core.meta.json').catch(() => {});
      }
      if ('caches' in window) {
        await caches.delete('derust-assets-v1');
      }
      setStatus('Cache OPFS (core.pack) + Service Worker limpo. Configs preservadas.', 0);
    } catch (e) {
      showError(`Erro ao limpar cache: ${e}`);
    }
  });

  // Register Service Worker for persistent /assets/* cache
  if ('serviceWorker' in navigator) {
    navigator.serviceWorker.register('/sw.js').catch((e) => {
      console.warn('[derust] SW register skipped:', e);
    });
  }

  async function loadCorePackWithOpfs(expectedBytes) {
    let opfsRoot = null;
    try {
      if (navigator.storage?.getDirectory) {
        opfsRoot = await navigator.storage.getDirectory();
        const metaHandle = await opfsRoot.getFileHandle('core.meta.json');
        const metaText = await (await metaHandle.getFile()).text();
        const meta = JSON.parse(metaText);
        if (meta.bytes === expectedBytes) {
          setStatus('Carregando Core Pack do cache OPFS local...', 35);
          const packHandle = await opfsRoot.getFileHandle('core.pack');
          const buf = await (await packHandle.getFile()).arrayBuffer();
          if (buf.byteLength === expectedBytes) {
            return new Uint8Array(buf);
          }
        }
      }
    } catch (_) {
      // Cache miss — fall through to network download
    }

    setStatus(`Baixando Core Pack (${(expectedBytes / 1048576).toFixed(1)} MB)...`, 15);
    const resp = await fetch('/pack/core.pack');
    if (!resp.ok) throw new Error(`HTTP ${resp.status} ao baixar /pack/core.pack`);

    // Prefer uncompressed expectedBytes because Fetch reader yields decompressed chunks even when gzip is active
    const total = expectedBytes || Number(resp.headers.get('content-length')) || 1;
    const reader = resp.body.getReader();
    const chunks = [];
    let received = 0;
    while (true) {
      const { done, value } = await reader.read();
      if (done) break;
      chunks.push(value);
      received += value.byteLength;
      const pct = 15 + (received / total) * 45;
      setStatus(`Baixando Core Pack: ${(received / 1048576).toFixed(1)} / ${(total / 1048576).toFixed(1)} MB`, pct);
    }

    const merged = new Uint8Array(received);
    let offset = 0;
    for (const c of chunks) {
      merged.set(c, offset);
      offset += c.byteLength;
    }

    // Save to OPFS for instant reloads
    if (opfsRoot) {
      try {
        setStatus('Salvando Core Pack no OPFS local...', 64);
        const packHandle = await opfsRoot.getFileHandle('core.pack', { create: true });
        const writable = await packHandle.createWritable();
        await writable.write(merged);
        await writable.close();

        const metaHandle = await opfsRoot.getFileHandle('core.meta.json', { create: true });
        const mw = await metaHandle.createWritable();
        await mw.write(JSON.stringify({ bytes: merged.byteLength }));
        await mw.close();
      } catch (e) {
        console.warn('[derust] OPFS write skipped:', e);
      }
    }

    return merged;
  }

  // Persistent OPFS user_files/ store (Config.bin, QolLootFilter.cfg, etc.)
  async function restoreUserFilesFromOpfs(FS, rootMount) {
    let restored = 0;
    try {
      if (!navigator.storage?.getDirectory) return 0;
      const root = await navigator.storage.getDirectory();
      const userDir = await root.getDirectoryHandle('user_files', { create: true });
      for await (const [name, handle] of userDir.entries()) {
        if (handle.kind !== 'file') continue;
        const file = await handle.getFile();
        const bytes = new Uint8Array(await file.arrayBuffer());
        const rel = name.replace(/__/g, '/');
        const full = `${rootMount}/${rel}`;
        mkdirp(FS, full);
        FS.writeFile(full, bytes);
        restored++;
      }
      if (restored > 0) {
        console.log(`[derust] Restaurados ${restored} arquivo(s) de configuração do OPFS`);
      }
    } catch (e) {
      console.warn('[derust] OPFS restoreUserFiles skipped:', e);
    }
    return restored;
  }

  function queuePersistUserFile(relPath, bytesCopy) {
    if (!navigator.storage?.getDirectory) return;
    const safeName = relPath.replace(/\\/g, '/').replace(/^\/+/, '').replace(/\//g, '__');
    if (!safeName) return;
    opfsWriteChain = opfsWriteChain.then(async () => {
      try {
        const root = await navigator.storage.getDirectory();
        const userDir = await root.getDirectoryHandle('user_files', { create: true });
        const fh = await userDir.getFileHandle(safeName, { create: true });
        const w = await fh.createWritable();
        await w.write(bytesCopy);
        await w.close();
      } catch (e) {
        console.warn('[derust] OPFS persist failed for', relPath, e);
      }
    });
  }

  function flushKnownConfigsToOpfs() {
    if (!activeModule || !activeModule.FS) return;
    for (const rel of ['QolLootFilter.cfg', 'Config.bin']) {
      try {
        const data = activeModule.FS.readFile(`/wyd/${rel}`);
        if (data && data.byteLength > 0) {
          queuePersistUserFile(rel, new Uint8Array(data));
        }
      } catch (_) {}
    }
  }

  document.addEventListener('visibilitychange', () => {
    if (document.visibilityState === 'hidden') {
      flushKnownConfigsToOpfs();
    }
  });
  window.addEventListener('pagehide', flushKnownConfigsToOpfs);

  function mkdirp(FS, fullPath) {
    const parts = fullPath.split('/').filter(Boolean);
    let cur = '';
    for (let i = 0; i < parts.length - 1; i++) {
      cur += '/' + parts[i];
      try {
        FS.mkdir(cur);
      } catch (_) {}
    }
  }

  function unpackCorePack(FS, rootMount, packBytes) {
    const dv = new DataView(packBytes.buffer, packBytes.byteOffset, packBytes.byteLength);
    const dec = new TextDecoder('utf-8');
    let off = 0;
    let count = 0;
    try { FS.mkdir(rootMount); } catch (_) {}
    while (off + 8 <= packBytes.byteLength) {
      const plen = dv.getUint32(off, true);
      off += 4;
      const rel = dec.decode(packBytes.subarray(off, off + plen));
      off += plen;
      const dlen = dv.getUint32(off, true);
      off += 4;
      const data = packBytes.subarray(off, off + dlen);
      off += dlen;

      const full = `${rootMount}/${rel}`;
      mkdirp(FS, full);
      FS.writeFile(full, data);
      count++;
    }
    return count;
  }

  function ensureWebAudio() {
    try {
      if (window.__tmAudio && window.__tmAudio.ctx && window.__tmAudio.ctx.state !== 'closed') {
        if (window.__tmAudio.ctx.state === 'suspended') {
          window.__tmAudio.ctx.resume().catch(() => {});
        }
        applyMuteState();
        return window.__tmAudio;
      }
      const AudioCtx = window.AudioContext || window.webkitAudioContext;
      if (!AudioCtx) return null;
      const ctx = new AudioCtx();
      const masterGain = ctx.createGain();
      masterGain.gain.value = shellMuted ? 0.0 : 1.0;
      masterGain.connect(ctx.destination);
      if (ctx.state === 'suspended') {
        ctx.resume().catch(() => {});
      }
      window.__tmAudio = {
        ctx,
        masterGain,
        clips: new Map(),
        voices: [],
        unlockBound: false,
        shellMuted,
        sfxGainValue: 1.0,
        bgmGainValue: 0.7,
        bgmEl: null,
        bgmUrl: '',
        bgmWantPlay: false,
        bgmUserPaused: false,
      };
      return window.__tmAudio;
    } catch (e) {
      console.warn('[derust] Web Audio pre-unlock skipped:', e);
      return null;
    }
  }

  async function runBackgroundPreload() {
    if (!('caches' in window) || manifestLazyFiles.length === 0) return;
    preloadRunning = true;
    preloadAbort = false;
    btnPreload.textContent = 'Pausar Cache';

    const cache = await caches.open('derust-assets-v1');
    const total = manifestLazyFiles.length;
    let idx = preloadDoneCount;
    const workers = 4;

    async function worker() {
      while (!preloadAbort && idx < total) {
        const myIdx = idx++;
        const rel = manifestLazyFiles[myIdx];
        const encoded = rel.split('/').map(encodeURIComponent).join('/');
        const url = `/assets/${encoded}`;
        try {
          const existing = await cache.match(url);
          if (!existing) {
            const resp = await fetch(url);
            if (resp && resp.status === 200) {
              await cache.put(url, resp);
            }
          }
        } catch (_) {}
        preloadDoneCount++;
        if (preloadDoneCount % 25 === 0 || preloadDoneCount === total) {
          const pct = Math.floor((preloadDoneCount / total) * 100);
          statsEl.textContent = `cache: ${preloadDoneCount}/${total} (${pct}%) | sob demanda: ${lazyFetchedCount}`;
        }
      }
    }

    await Promise.all(Array.from({ length: workers }, () => worker()));
    preloadRunning = false;
    if (preloadDoneCount >= total) {
      btnPreload.textContent = 'Cache 100%';
      btnPreload.disabled = true;
      statsEl.textContent = `cache local completo (${total} assets)`;
    } else {
      btnPreload.textContent = 'Retomar Cache';
    }
  }

  btnPreload.addEventListener('click', () => {
    if (preloadRunning) {
      preloadAbort = true;
      btnPreload.textContent = 'Pausando...';
    } else {
      runBackgroundPreload();
    }
    canvas.focus();
  });

  async function bootGame() {
    if (booted) return;
    btnStart.disabled = true;
    errorBox.style.display = 'none';

    if (!navigator.gpu) {
      showError('WebGPU nao esta disponivel neste navegador (navigator.gpu ausente).\nAbra no Chrome/Edge/Firefox moderno em http://localhost:8080.');
      btnStart.disabled = false;
      return;
    }

    // Unlock Web Audio synchronously inside the user click gesture before async awaits
    ensureWebAudio();

    const [wStr, hStr] = resSelect.value.split('x');
    const width = parseInt(wStr, 10) || 800;
    const height = parseInt(hStr, 10) || 600;
    canvas.width = width;
    canvas.height = height;
    if (stage) {
      stage.style.setProperty('--game-w', String(width));
      stage.style.setProperty('--game-h', String(height));
    }

    const wsVal = wsInput.value.trim();
    if (wsVal) localStorage.setItem('derust.wsUrl', wsVal);
    localStorage.setItem('derust.resolution', resSelect.value);

    try {
      setStatus('Carregando manifesto de assets...', 5);
      const manifestResp = await fetch('/manifest.json');
      if (!manifestResp.ok) throw new Error(`HTTP ${manifestResp.status} em /manifest.json`);
      const manifest = await manifestResp.json();

      const corePack = await loadCorePackWithOpfs(manifest.corePackBytes);

      setStatus('Instanciando modulo WebAssembly (TMProject.wasm)...', 70);
      const Module = await createDerustModule({
        canvas,
        wsUrl: wsVal,
        locateFile: (path) => `/dist/${path}`,
        print: (txt) => console.log('[wyd]', txt),
        printErr: (txt) => console.log('[wyd]', txt),
      });
      activeModule = Module;

      // On-demand synchronous asset fetcher (backed by Service Worker Cache Storage)
      Module.fetchAssetSync = (relPath, fsPath) => {
        try {
          const encoded = relPath.split('/').map(encodeURIComponent).join('/');
          const xhr = new XMLHttpRequest();
          xhr.open('GET', `/assets/${encoded}`, false);
          xhr.overrideMimeType('text/plain; charset=x-user-defined');
          xhr.send(null);
          if (xhr.status !== 200) return false;
          const text = xhr.responseText;
          const bytes = new Uint8Array(text.length);
          for (let i = 0; i < text.length; i++) {
            bytes[i] = text.charCodeAt(i) & 0xff;
          }
          mkdirp(Module.FS, fsPath);
          Module.FS.writeFile(fsPath, bytes);
          lazyFetchedCount++;
          lazyFetchedBytes += bytes.byteLength;
          if (!preloadRunning) {
            statsEl.textContent = `streamed: ${lazyFetchedCount} arquivos (${(lazyFetchedBytes / 1048576).toFixed(1)} MB)`;
          }
          return true;
        } catch (e) {
          console.warn('[derust] fetchAssetSync failed for', relPath, e);
          return false;
        }
      };

      // Asynchronous OPFS persistence hook called by C++ tm_vfs::persist_file()
      Module.persistUserFile = (relPath, fsPath) => {
        try {
          const data = Module.FS.readFile(fsPath);
          queuePersistUserFile(relPath, new Uint8Array(data));
        } catch (e) {
          console.warn('[derust] persistUserFile read failed:', fsPath, e);
        }
      };

      setStatus('Montando Core Pack no VFS (/wyd)...', 82);
      const unpacked = unpackCorePack(Module.FS, '/wyd', corePack);
      await restoreUserFilesFromOpfs(Module.FS, '/wyd');

      setStatus(`Registrando manifesto (${manifest.files.length} assets sob demanda)...`, 90);
      const regEntry = Module.cwrap('tm_vfs_register_manifest_entry', null, ['string']);
      manifestLazyFiles = [];
      for (const item of manifest.files) {
        if (!item.c) {
          regEntry(item.p);
          // Skip music/*.mp3 from SW pre-cache since <audio> streams them via HTTP Range
          if (!item.p.toLowerCase().startsWith('music/')) {
            manifestLazyFiles.push(item.p);
          }
        }
      }

      if (manifestLazyFiles.length > 0 && 'caches' in window) {
        btnPreload.disabled = false;
      }

      statsEl.textContent = `core: ${unpacked} arquivos | sob demanda: 0`;
      setStatus('Inicializando WebGPU no navegador...', 96);
      booted = true;
      resSelect.disabled = true;

      Module.ccall(
        'tm_web_start',
        null,
        ['string', 'string', 'number', 'number'],
        ['/wyd', wsVal, width, height]
      );
    } catch (e) {
      booted = false;
      btnStart.disabled = false;
      resSelect.disabled = false;
      console.error(e);
      showError(String(e && e.stack ? e.stack : e));
    }
  }

  // Initial capability check
  if (!navigator.gpu) {
    setStatus('WebGPU indisponivel neste navegador.', 0);
    showError('navigator.gpu nao encontrado. Use Chrome/Edge/Firefox com WebGPU habilitado.');
  } else {
    setStatus('WebGPU detectado! Clique em "Jogar Agora" para iniciar.', 100);
  }

  btnStart.addEventListener('click', bootGame);
})();
