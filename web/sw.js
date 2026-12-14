const CACHE_PREFIX = 'derust-assets-';
const LEGACY_CACHE = 'derust-assets-v1';

let activeCacheName = null;

async function pruneOldCaches(keepName) {
  const keys = await caches.keys();
  await Promise.all(
    keys
      .filter((k) => k.startsWith(CACHE_PREFIX) && k !== keepName)
      .map((k) => caches.delete(k))
  );
}

async function resolveCacheName() {
  if (activeCacheName) return activeCacheName;
  const keys = await caches.keys();
  const versioned = keys.find((k) => k.startsWith(CACHE_PREFIX) && k !== LEGACY_CACHE);
  if (versioned) {
    activeCacheName = versioned;
    return activeCacheName;
  }
  return LEGACY_CACHE;
}

self.addEventListener('install', () => {
  self.skipWaiting();
});

self.addEventListener('activate', (event) => {
  event.waitUntil(self.clients.claim());
});

self.addEventListener('message', (event) => {
  const data = event.data;
  if (data && data.type === 'SET_ASSETS_TAG' && typeof data.tag === 'string' && data.tag.length > 0) {
    activeCacheName = `${CACHE_PREFIX}${data.tag}`;
    event.waitUntil(
      (async () => {
        await caches.open(activeCacheName);
        await pruneOldCaches(activeCacheName);
        if (event.ports && event.ports[0]) {
          event.ports[0].postMessage({ ok: true, cache: activeCacheName });
        }
      })()
    );
  }
});

self.addEventListener('fetch', (event) => {
  const url = new URL(event.request.url);
  if (event.request.method !== 'GET') return;
  if (!url.pathname.startsWith('/assets/')) return;
  // Let Range requests (e.g. MP3 BGM streaming) bypass Cache API (206 Partial Content cannot be cached directly)
  if (event.request.headers.has('range')) return;

  event.respondWith(
    (async () => {
      const cacheName = await resolveCacheName();
      const cache = await caches.open(cacheName);
      const hit = await cache.match(event.request);
      if (hit) return hit;
      const resp = await fetch(event.request);
      if (resp && resp.status === 200) {
        cache.put(event.request, resp.clone());
      }
      return resp;
    })()
  );
});
