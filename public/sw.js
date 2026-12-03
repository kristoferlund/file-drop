self.addEventListener("fetch", (event) => {
  if (event.request.method !== "GET" || event.request.mode !== "navigate") return;

  event.respondWith(fetch(event.request).catch(() => new Response(
    `<!doctype html><html lang="en"><meta charset="utf-8">
    <meta name="viewport" content="width=device-width, initial-scale=1">
    <meta name="color-scheme" content="dark">
    <meta name="theme-color" content="#0e0e10">
    <style>body{margin:2rem;font:1rem/1.5 system-ui,sans-serif;background:#0e0e10;color:#f2f2f3}a{color:inherit}</style>
    <title>Offline · File Drop</title><main>
    <h1>Server unreachable</h1>
    <p>Reconnect to your network or Tailscale, then <a href="/">try again</a>.</p>
    </main></html>`,
    { status: 503, headers: { "Content-Type": "text/html; charset=utf-8", "Cache-Control": "no-store" } },
  )));
});
