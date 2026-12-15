(() => {
  // 1) Aviso amigável se o visitante estiver no celular ou em navegador sem WebGPU.
  const compatBanner = document.getElementById('compatBanner');
  if (compatBanner) {
    const isTouch = window.matchMedia && window.matchMedia('(pointer: coarse)').matches;
    const hasGpu = typeof navigator !== 'undefined' && Boolean(navigator.gpu);
    if (isTouch || !hasGpu) {
      compatBanner.textContent = isTouch
        ? 'Você está em um dispositivo móvel. O cliente WebGPU do jogo roda no computador (Chrome, Edge, Firefox ou Safari atualizado), mas você já pode criar sua conta e acompanhar o ranking por aqui.'
        : 'Este navegador não reportou suporte a WebGPU. Para jogar em /jogar, use Chrome, Edge, Brave, Firefox ou Safari atualizado no computador com aceleração de hardware ativada — sua conta pode ser criada normalmente aqui.';
      compatBanner.classList.add('visible');
    }
  }

  // 2) Botões "Copiar ID" no painel de conta.
  document.querySelectorAll('[data-copy]').forEach((btn) => {
    btn.addEventListener('click', async () => {
      const value = btn.getAttribute('data-copy') || '';
      if (!value) return;
      const original = btn.textContent;
      try {
        await navigator.clipboard.writeText(value);
        btn.textContent = 'Copiado!';
      } catch (_) {
        btn.textContent = value;
      }
      setTimeout(() => {
        btn.textContent = original;
      }, 1600);
    });
  });

  // 3) Validação imediata da confirmação de senha nos formulários do portal.
  document.querySelectorAll('form[data-match-passwords]').forEach((form) => {
    const p1 = form.querySelector('input[name="password"]');
    const p2 = form.querySelector('input[name="password2"]');
    if (!p1 || !p2) return;
    const sync = () => {
      if (p2.value && p1.value !== p2.value) {
        p2.setCustomValidity('As senhas não coincidem.');
      } else {
        p2.setCustomValidity('');
      }
    };
    p1.addEventListener('input', sync);
    p2.addEventListener('input', sync);
  });
})();
