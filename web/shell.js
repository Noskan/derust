(() => {
  const GAME_WIDTH = 1440;
  const GAME_HEIGHT = 1080;

  const stage = document.getElementById('stage');
  const canvas = document.getElementById('canvas');
  const overlay = document.getElementById('overlay');
  const progressFill = document.getElementById('progressFill');
  const statusLine = document.getElementById('statusLine');
  const errorBox = document.getElementById('errorBox');
  const statsEl = document.getElementById('stats');
  const debugGroup = document.getElementById('debugGroup');
  const wsInput = document.getElementById('wsUrl');
  const btnStart = document.getElementById('btnStart');
  const btnClearCache = document.getElementById('btnClearCache');
  const btnFullscreen = document.getElementById('btnFullscreen');
  const btnMute = document.getElementById('btnMute');
  const btnPreload = document.getElementById('btnPreload');
  const netToast = document.getElementById('netToast');
  const netToastMsg = document.getElementById('netToastMsg');
  const btnReconnect = document.getElementById('btnReconnect');
  const btnDismissToast = document.getElementById('btnDismissToast');

  const params = new URLSearchParams(window.location.search);
  const debugMode = params.get('debug') === '1';
  if (debugMode) {
    debugGroup.classList.add('visible');
  }

  const proto = window.location.protocol === 'https:' ? 'wss://' : 'ws://';
  const defaultWs = `${proto}${window.location.host}/ws`;
  wsInput.value = (debugMode && (params.get('ws') || localStorage.getItem('derust.wsUrl'))) || defaultWs;

  let shellMuted = localStorage.getItem('derust.muted') === '1';
  let lazyFetchedCount = 0;
  let lazyFetchedBytes = 0;
  let booted = false;
  let activeModule = null;
  let manifestLazyFiles = [];
  let preloadRunning = false;
  let preloadAbort = false;
  let preloadDoneCount = 0;
  let activeAssetsCache = 'derust-assets-v1';
  let opfsWriteChain = Promise.resolve();

  function showNetToast(msg) {
    netToastMsg.textContent = msg;
    netToast.classList.add('visible');
  }
  function hideNetToast() {
    netToast.classList.remove('visible');
  }
  btnReconnect.addEventListener('click', () => window.location.reload());
  btnDismissToast.addEventListener('click', () => {
    hideNetToast();
    canvas.focus();
  });
  window.onDerustDisconnect = (msg) => {
    showNetToast(msg || 'Conexão com o servidor perdida.');
  };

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
    setStatus('Pronto — entrando no mundo...', 100);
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
        const keys = await caches.keys();
        await Promise.all(
          keys
            .filter((k) => k.startsWith('derust-assets-'))
            .map((k) => caches.delete(k))
        );
      }
      setStatus('Cache local limpo. Suas configurações foram preservadas.', 0);
    } catch (e) {
      showError(`Erro ao limpar cache: ${e}`);
    }
  });

  async function syncAssetsCacheTag(tag) {
    if (!tag || typeof tag !== 'string') return;
    const nextCache = `derust-assets-${tag}`;
    activeAssetsCache = nextCache;
    if ('caches' in window) {
      try {
        await caches.open(nextCache);
        const keys = await caches.keys();
        await Promise.all(
          keys
            .filter((k) => k.startsWith('derust-assets-') && k !== nextCache)
            .map((k) => caches.delete(k))
        );
      } catch (e) {
        console.warn('[derust] cache tag prune skipped:', e);
      }
    }
    if ('serviceWorker' in navigator) {
      try {
        const target = navigator.serviceWorker.controller
          || (await navigator.serviceWorker.ready.catch(() => null))?.active;
        if (target) {
          target.postMessage({ type: 'SET_ASSETS_TAG', tag });
        }
      } catch (e) {
        console.warn('[derust] SW cache tag sync skipped:', e);
      }
    }
  }

  // Register Service Worker for persistent /assets/* cache and request persistent storage quota
  if ('serviceWorker' in navigator) {
    navigator.serviceWorker.register('/sw.js').catch((e) => {
      console.warn('[derust] SW register skipped:', e);
    });
  }
  if (navigator.storage?.persist) {
    navigator.storage.persist().catch(() => {});
  }

  async function loadCorePackWithOpfs(expectedBytes, expectedEtag) {
    let opfsRoot = null;
    try {
      if (navigator.storage?.getDirectory) {
        opfsRoot = await navigator.storage.getDirectory();
        const metaHandle = await opfsRoot.getFileHandle('core.meta.json');
        const metaText = await (await metaHandle.getFile()).text();
        const meta = JSON.parse(metaText);
        const hashMatches = !expectedEtag || meta.etag === expectedEtag;
        if (hashMatches && meta.bytes === expectedBytes) {
          setStatus('Carregando arquivos do cache local...', 35);
          const packHandle = await opfsRoot.getFileHandle('core.pack');
          const buf = await (await packHandle.getFile()).arrayBuffer();
          if (buf.byteLength === expectedBytes) {
            return new Uint8Array(buf);
          }
        }
      }
    } catch (_) {
      // Cache miss or outdated hash — fall through to network download
    }

    setStatus('Baixando pacote inicial...', 15);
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
      const pct = 15 + Math.min(1, received / total) * 45;
      setStatus(`Baixando pacote inicial: ${(received / 1048576).toFixed(1)} / ${(total / 1048576).toFixed(1)} MB`, pct);
    }

    const merged = new Uint8Array(received);
    let offset = 0;
    for (const c of chunks) {
      merged.set(c, offset);
      offset += c.byteLength;
    }

    // Save to OPFS with SHA-1 ETag for instant reloads & automatic update invalidation
    if (opfsRoot) {
      try {
        setStatus('Salvando no cache local...', 64);
        const packHandle = await opfsRoot.getFileHandle('core.pack', { create: true });
        const writable = await packHandle.createWritable();
        await writable.write(merged);
        await writable.close();

        const metaHandle = await opfsRoot.getFileHandle('core.meta.json', { create: true });
        const mw = await metaHandle.createWritable();
        await mw.write(JSON.stringify({ bytes: merged.byteLength, etag: expectedEtag || '' }));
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

  // Anti-freeze + background keepalive:
  // 1) Hold a unique per-tab Web Lock while the game is running. Chromium's FreezingPolicy
  //    explicitly exempts tabs holding a Web Lock from the 5-minute background tab freeze
  //    (CannotFreezeReason::kHoldingWebLock), without blocking multi-tab sessions.
  // 2) Track requestAnimationFrame timestamps and run a lightweight 250 ms Web Worker
  //    watchdog once booted: whenever rAF stalls (> 500 ms) — whether the tab is hidden,
  //    minimized, or merely occluded behind another desktop window — call
  //    _tm_web_background_tick() so auto-farm, personal shops, RX packet drain, and the
  //    30 s MSG_Ping keepalive never pause (with zero WebGPU rendering while stalled).
  let bgWorker = null;
  let bgFallbackTimer = null;
  let lastRafMs = performance.now();
  let rafMonitorId = 0;
  let releaseTabLock = null;

  function acquireAntiFreezeLock() {
    if (releaseTabLock || !navigator.locks || typeof navigator.locks.request !== 'function') return;
    const tabId = (crypto && typeof crypto.randomUUID === 'function')
      ? crypto.randomUUID()
      : `${Date.now()}-${Math.random().toString(36).slice(2)}`;
    try {
      navigator.locks.request(`derust-active-tab-${tabId}`, () => new Promise((resolve) => {
        releaseTabLock = resolve;
      })).catch(() => {});
    } catch (_) {}
  }

  function releaseAntiFreezeLock() {
    if (releaseTabLock) {
      try { releaseTabLock(); } catch (_) {}
      releaseTabLock = null;
    }
  }

  function startRafMonitor() {
    if (rafMonitorId) return;
    const onFrame = () => {
      lastRafMs = performance.now();
      rafMonitorId = window.requestAnimationFrame(onFrame);
    };
    lastRafMs = performance.now();
    rafMonitorId = window.requestAnimationFrame(onFrame);
  }

  function stopRafMonitor() {
    if (rafMonitorId) {
      window.cancelAnimationFrame(rafMonitorId);
      rafMonitorId = 0;
    }
  }

  function runBackgroundTick() {
    if (!booted || !activeModule || typeof activeModule._tm_web_background_tick !== 'function') return;
    const stalled = document.visibilityState === 'hidden' || (performance.now() - lastRafMs) > 500;
    if (!stalled) return;
    try {
      activeModule._tm_web_background_tick();
    } catch (e) {
      console.warn('[derust] background tick error:', e);
    }
  }

  function startBackgroundTicker() {
    startRafMonitor();
    if (bgWorker || bgFallbackTimer) return;
    try {
      const code = 'let t=null;onmessage=e=>{if(e.data==="start"&&!t)t=setInterval(()=>postMessage(1),250);else if(e.data==="stop"&&t){clearInterval(t);t=null;}};';
      const blob = new Blob([code], { type: 'application/javascript' });
      const url = URL.createObjectURL(blob);
      bgWorker = new Worker(url);
      URL.revokeObjectURL(url);
      bgWorker.onmessage = runBackgroundTick;
      bgWorker.postMessage('start');
    } catch (_) {
      bgWorker = null;
      bgFallbackTimer = window.setInterval(runBackgroundTick, 1000);
    }
  }

  function stopBackgroundTicker() {
    stopRafMonitor();
    if (bgWorker) {
      try {
        bgWorker.postMessage('stop');
        bgWorker.terminate();
      } catch (_) {}
      bgWorker = null;
    }
    if (bgFallbackTimer !== null) {
      window.clearInterval(bgFallbackTimer);
      bgFallbackTimer = null;
    }
  }

  document.addEventListener('visibilitychange', () => {
    if (document.visibilityState === 'hidden') {
      flushKnownConfigsToOpfs();
    } else {
      lastRafMs = performance.now();
    }
  });
  document.addEventListener('freeze', () => {
    console.warn('[derust] browser froze tab; flushing configs');
    flushKnownConfigsToOpfs();
  });
  document.addEventListener('resume', () => {
    console.info('[derust] browser resumed tab');
    lastRafMs = performance.now();
  });
  window.addEventListener('pagehide', () => {
    stopBackgroundTicker();
    releaseAntiFreezeLock();
    flushKnownConfigsToOpfs();
  });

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

    const cache = await caches.open(activeAssetsCache);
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
          statsEl.textContent = `cache ${pct}%`;
        }
      }
    }

    await Promise.all(Array.from({ length: workers }, () => worker()));
    preloadRunning = false;
    if (preloadDoneCount >= total) {
      btnPreload.textContent = 'Cache 100%';
      btnPreload.disabled = true;
      statsEl.textContent = 'cache 100%';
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

  function handleEngineLog(txt) {
    if (debugMode) console.log('[wyd]', txt);
    if (typeof txt === 'string') {
      if (txt.includes('[tm_net/ws] open ')) {
        hideNetToast();
      } else if (txt.includes('[tm_net/ws] closed') || txt.includes('[tm_net/ws] error')) {
        showNetToast('Conexão com o servidor encerrada.');
      }
    }
  }

  async function bootGame() {
    if (booted) return;
    btnStart.disabled = true;
    errorBox.style.display = 'none';
    hideNetToast();

    if (!navigator.gpu) {
      showError(
        'Seu navegador não suporta WebGPU.\n' +
        'Use Google Chrome, Microsoft Edge, Brave, Firefox ou Safari atualizado em um computador desktop com aceleração de hardware ativada.'
      );
      btnStart.disabled = false;
      return;
    }

    // Unlock Web Audio synchronously inside the user click gesture before async awaits
    ensureWebAudio();

    canvas.width = GAME_WIDTH;
    canvas.height = GAME_HEIGHT;
    if (stage) {
      stage.style.setProperty('--game-w', String(GAME_WIDTH));
      stage.style.setProperty('--game-h', String(GAME_HEIGHT));
    }

    const wsVal = (debugMode ? wsInput.value.trim() : defaultWs) || defaultWs;
    if (debugMode && wsVal) localStorage.setItem('derust.wsUrl', wsVal);

    try {
      setStatus('Verificando atualizações do cliente...', 5);
      const manifestResp = await fetch('/manifest.json');
      if (!manifestResp.ok) throw new Error(`HTTP ${manifestResp.status} em /manifest.json`);
      const manifest = await manifestResp.json();
      await syncAssetsCacheTag(manifest.assetsTag);

      const corePack = await loadCorePackWithOpfs(manifest.corePackBytes, manifest.corePackEtag);

      setStatus('Preparando motor gráfico...', 70);
      const Module = await createDerustModule({
        canvas,
        wsUrl: wsVal,
        locateFile: (path) => `/dist/${path}`,
        print: handleEngineLog,
        printErr: handleEngineLog,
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
            statsEl.textContent = debugMode
              ? `${GAME_WIDTH}×${GAME_HEIGHT} | +${lazyFetchedCount} (${(lazyFetchedBytes / 1048576).toFixed(1)} MB)`
              : `${GAME_WIDTH}×${GAME_HEIGHT}`;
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

      setStatus('Montando dados do jogo...', 82);
      const unpacked = unpackCorePack(Module.FS, '/wyd', corePack);
      await restoreUserFilesFromOpfs(Module.FS, '/wyd');

      setStatus('Registrando recursos sob demanda...', 90);
      const regEntry = Module.cwrap('tm_vfs_register_manifest_entry', null, ['string']);
      manifestLazyFiles = [];
      for (const item of manifest.files) {
        if (!item.c) {
          regEntry(item.p);
          if (!item.p.toLowerCase().startsWith('music/')) {
            manifestLazyFiles.push(item.p);
          }
        }
      }

      if (manifestLazyFiles.length > 0 && 'caches' in window) {
        btnPreload.disabled = false;
      }

      statsEl.textContent = debugMode ? `${GAME_WIDTH}×${GAME_HEIGHT} | core ${unpacked}` : `${GAME_WIDTH}×${GAME_HEIGHT}`;
      setStatus('Inicializando WebGPU...', 96);
      booted = true;

      Module.ccall(
        'tm_web_start',
        null,
        ['string', 'string', 'number', 'number'],
        ['/wyd', wsVal, GAME_WIDTH, GAME_HEIGHT]
      );
      acquireAntiFreezeLock();
      startBackgroundTicker();
    } catch (e) {
      booted = false;
      btnStart.disabled = false;
      console.error(e);
      showError(String(e && e.stack ? e.stack : e));
    }
  }

  // Initial capability check
  if (!navigator.gpu) {
    setStatus('WebGPU indisponível neste navegador.', 0);
    btnStart.disabled = true;
    showError(
      'Este jogo requer um navegador desktop com suporte a WebGPU (Chrome, Edge, Brave, Firefox ou Safari atualizado) e aceleração de hardware ativada.'
    );
  } else {
    setStatus(`Pronto para jogar (${GAME_WIDTH}×${GAME_HEIGHT}).`, 100);
  }

  btnStart.addEventListener('click', bootGame);
})();
