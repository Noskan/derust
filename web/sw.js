const CACHE_NAME = 'derust-assets-v1';

self.addEventListener('install', (event) => {
  self.skipWaiting();
});

self.addEventListener('activate', (event) => {
  event.waitUntil(self.clients.claim());
});

self.addEventListener('fetch', (event) => {
  const url = new URL(event.request.url);
  if (event.request.method !== 'GET') return;
  if (!url.pathname.startsWith('/assets/')) return;
  // Let Range requests (e.g. MP3 BGM streaming) bypass Cache API (206 Partial Content cannot be cached directly)
  if (event.request.headers.has('range')) return;

  event.respondWith(
    caches.open(CACHE_NAME).then(async (cache) => {
      const hit = await cache.match(event.request);
      if (hit) return hit;
      const resp = await fetch(event.request);
      if (resp && resp.status === 200) {
        cache.put(event.request, resp.clone());
      }
      return resp;
    })
  );
});
