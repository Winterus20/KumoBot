// Authentication gate for exposing kumod to a network.
//
// `kumod` itself has no HTTP authentication: every /api route and the /ws socket
// are open to anyone who can reach the port. That is fine on loopback, but a
// tunnel, a LAN bind or a VPS puts the daemon on a reachable address. This proxy
// sits in front of it and requires a session cookie, because a browser cannot
// attach an Authorization header to a WebSocket handshake.
//
//   PROXY_PASS=<parola> node scripts/kumo-auth-proxy.js
//   cloudflared tunnel --url http://127.0.0.1:8788
//
// Environment:
//   PROXY_PASS   required; the login password
//   PROXY_USER   optional; username for HTTP Basic clients (CLI, curl); default "kumo"
//   PROXY_PORT   optional; listen port; default 8788
//   KUMO_UPSTREAM optional; default "127.0.0.1:8787"
//   KUMO_PROXY_BIND optional; listen host; default "127.0.0.1" (use 0.0.0.0 only
//                       behind a firewall/overlay like Tailscale)
const http = require("node:http");
const net = require("node:net");
const crypto = require("node:crypto");

const [TARGET_HOST, TARGET_PORT_RAW] = (process.env.KUMO_UPSTREAM || "127.0.0.1:8787").split(":");
const TARGET_PORT = Number(TARGET_PORT_RAW || 8787);
const LISTEN_PORT = Number(process.env.PROXY_PORT || 8788);
const LISTEN_HOST = process.env.KUMO_PROXY_BIND || "127.0.0.1";
const USER = process.env.PROXY_USER || "kumo";
const PASS = process.env.PROXY_PASS || "";

if (!PASS) {
  console.error("PROXY_PASS is required");
  process.exit(1);
}

const COOKIE = "kumo_session";
const SESSION = crypto.createHmac("sha256", PASS).update("kumo-session-v1").digest("hex");

// Static assets the login page needs. Nothing behind them exposes daemon state.
const PUBLIC_PATHS = new Set(["/favicon.ico", "/icon.svg", "/manifest.webmanifest"]);

// Simple per-IP throttle so a public URL is not a free password oracle.
const FAIL_WINDOW_MS = 10 * 60 * 1000;
const FAIL_LIMIT = 10;
const failures = new Map();

function clientIp(req) {
  const forwarded = String(req.headers["x-forwarded-for"] || "").split(",")[0].trim();
  return forwarded || req.socket.remoteAddress || "unknown";
}

function tooManyFailures(ip) {
  const entry = failures.get(ip);
  if (!entry) return false;
  if (Date.now() - entry.since > FAIL_WINDOW_MS) {
    failures.delete(ip);
    return false;
  }
  return entry.count >= FAIL_LIMIT;
}

function recordFailure(ip) {
  const entry = failures.get(ip);
  if (!entry || Date.now() - entry.since > FAIL_WINDOW_MS) {
    failures.set(ip, { count: 1, since: Date.now() });
    return;
  }
  entry.count += 1;
}

function safeEqual(a, b) {
  const ab = Buffer.from(a);
  const bb = Buffer.from(b);
  return ab.length === bb.length && crypto.timingSafeEqual(ab, bb);
}

function parseCookies(header) {
  const out = {};
  for (const part of String(header || "").split(";")) {
    const idx = part.indexOf("=");
    if (idx < 0) continue;
    out[part.slice(0, idx).trim()] = decodeURIComponent(part.slice(idx + 1).trim());
  }
  return out;
}

function cookieAuthorized(req) {
  const token = parseCookies(req.headers.cookie)[COOKIE];
  return typeof token === "string" && token.length > 0 && safeEqual(token, SESSION);
}

function basicAuthorized(req) {
  const match = /^Basic\s+(.+)$/i.exec(req.headers["authorization"] || "");
  if (!match) return false;
  let decoded;
  try {
    decoded = Buffer.from(match[1], "base64").toString("utf8");
  } catch {
    return false;
  }
  const sep = decoded.indexOf(":");
  if (sep < 0) return false;
  return safeEqual(decoded.slice(0, sep), USER) && safeEqual(decoded.slice(sep + 1), PASS);
}

function sessionCookie(req) {
  const secure = req.headers["x-forwarded-proto"] === "https" ? "; Secure" : "";
  return `${COOKIE}=${SESSION}; Path=/; HttpOnly; SameSite=Lax; Max-Age=2592000${secure}`;
}

const LOGIN_PAGE = `<!doctype html>
<html lang="tr"><head><meta charset="utf-8" />
<meta name="viewport" content="width=device-width, initial-scale=1" />
<link rel="icon" type="image/svg+xml" href="/icon.svg" />
<title>KumoBot — Giriş</title>
<style>
  :root { color-scheme: dark; }
  body { margin:0; min-height:100vh; display:grid; place-items:center; background:#09090b; color:#e4e4e7;
         font:15px/1.5 ui-sans-serif, system-ui, -apple-system, "Segoe UI", sans-serif; }
  form { width:min(92vw, 340px); background:#111113; border:1px solid #27272a; border-radius:14px; padding:26px; }
  h1 { margin:0 0 4px; font-size:19px; letter-spacing:-0.01em; }
  p  { margin:0 0 18px; font-size:13px; color:#a1a1aa; }
  label { display:block; font-size:12px; color:#a1a1aa; margin-bottom:6px; }
  input { width:100%; box-sizing:border-box; padding:9px 11px; border-radius:9px; border:1px solid #3f3f46;
          background:#09090b; color:#e4e4e7; font-size:14px; outline:none; }
  input:focus { border-color:#6366f1; }
  button { width:100%; margin-top:16px; padding:10px; border:0; border-radius:9px; background:#4f46e5;
           color:#fff; font-size:14px; font-weight:600; cursor:pointer; }
  button:hover { background:#6366f1; }
  .err { margin-top:14px; font-size:13px; color:#fca5a5; }
</style></head>
<body>
  <form method="POST" action="/__kumo_login">
    <h1>KumoBot</h1>
    <p>Devam etmek için erişim parolasını gir.</p>
    <label for="password">Parola</label>
    <input id="password" name="password" type="password" autocomplete="current-password" autofocus required />
    <button type="submit">Giriş</button>
    __ERROR__
  </form>
</body></html>`;

function sendLogin(res, status, error) {
  const body = LOGIN_PAGE.replace("__ERROR__", error ? `<div class="err">${error}</div>` : "");
  res.writeHead(status, {
    "content-type": "text/html; charset=utf-8",
    "content-length": Buffer.byteLength(body),
    "cache-control": "no-store",
  });
  res.end(body);
}

function readBody(req) {
  return new Promise((resolve) => {
    let data = "";
    req.on("data", (chunk) => {
      data += chunk;
      if (data.length > 64 * 1024) req.destroy();
    });
    req.on("end", () => resolve(data));
  });
}

function proxyRequest(req, res) {
  const upstream = http.request(
    {
      host: TARGET_HOST,
      port: TARGET_PORT,
      method: req.method,
      path: req.url,
      headers: { ...req.headers, host: `${TARGET_HOST}:${TARGET_PORT}` },
    },
    (upstreamRes) => {
      res.writeHead(upstreamRes.statusCode || 502, upstreamRes.headers);
      upstreamRes.pipe(res);
    },
  );
  upstream.on("error", () => {
    if (!res.headersSent) res.writeHead(502, { "content-type": "text/plain" });
    res.end("Bad gateway\n");
  });
  req.pipe(upstream);
}

const server = http.createServer(async (req, res) => {
  if (req.url === "/__kumo_login" && req.method === "POST") {
    const ip = clientIp(req);
    if (tooManyFailures(ip)) {
      sendLogin(res, 429, "Çok fazla hatalı deneme. 10 dakika sonra tekrar dene.");
      return;
    }
    const body = await readBody(req);
    const password = new URLSearchParams(body).get("password") || "";
    if (!safeEqual(password, PASS)) {
      recordFailure(ip);
      sendLogin(res, 401, "Parola hatalı.");
      return;
    }
    failures.delete(ip);
    res.writeHead(303, { location: "/", "set-cookie": sessionCookie(req), "cache-control": "no-store" });
    res.end();
    return;
  }

  if (req.url === "/__kumo_diag" && (cookieAuthorized(req) || basicAuthorized(req))) {
    if (!cookieAuthorized(req)) res.setHeader("set-cookie", sessionCookie(req));
    const body = "<!doctype html><html lang=\"tr\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>Kumo Baglanti Testi</title><style>body{font-family:system-ui;margin:16px;background:#111;color:#eee}pre{white-space:pre-wrap;background:#1b1b22;padding:12px;border-radius:10px}button{padding:12px 16px;font-size:16px}</style></head><body><h3>Kumo baglanti testi</h3><p>Once ana sayfadan giris yapin; sonra butona basin. Ciktiyi aynen gonderin.</p><button id=b>Teste basla</button><pre id=o>hazir</pre><script>" +
      "var out=document.getElementById(\"o\");function log(m){out.textContent+='\\n'+m;} " +
      "async function login(){var pw=prompt('Parola');if(!pw)return false;var r=await fetch('/__kumo_login',{method:'POST',headers:{'content-type':'application/x-www-form-urlencoded'},body:'password='+encodeURIComponent(pw),redirect:'manual'});log('login='+r.status);return r.status===303;} " +
      "async function health(){try{var c=new AbortController();var to=setTimeout(function(){c.abort()},15000);var r=await fetch('/api/health',{signal:c.signal});clearTimeout(to);var t=await r.text();log('health='+r.status+' '+t.slice(0,160));return r.status;}catch(e){log('health HATA '+e.name+' '+e.message);return 0;}} " +
      "async function api(path){try{var c=new AbortController();var to=setTimeout(function(){c.abort()},15000);var r=await fetch(path,{signal:c.signal});clearTimeout(to);var t=await r.text();log(path+'='+r.status+' len='+t.length+' '+t.slice(0,220));return r.status;}catch(e){log(path+' HATA '+e.name+' '+e.message);return 0;}} " +
      "function testWs(url,label){return new Promise(function(res){log(label+' deneniyor: '+url);var ws=new WebSocket(url);var done=false;var to=setTimeout(function(){if(!done){done=true;log(label+' TIMEOUT');try{ws.close()}catch(e){}res(false)}},8000);ws.onopen=function(){if(done)return;done=true;clearTimeout(to);log(label+' OPEN');try{ws.close()}catch(e){}res(true)};ws.onerror=function(){log(label+' ERROR')};ws.onclose=function(e){if(done)return;done=true;clearTimeout(to);log(label+' CLOSE code='+e.code+' reason='+(e.reason||''));res(false)};});} " +
      "document.getElementById('b').onclick=async function(){out.textContent='basladi';try{log('sayfa='+location.href);log('connectionProfile='+(localStorage.getItem('kumo_ui_connection_v1')||'yok'));log('profileRoot='+(localStorage.getItem('kumo_ui_profile_v1')||'yok'));var s=await health();if(s===401){await login();s=await health();}var same=(location.protocol==='https:'?'wss:':'ws:')+'//'+location.host+'/ws?resume_from=0';await testWs(same,'same-origin');await api('/api/providers');await api('/api/telemetry');await api('/api/sessions');log('bitti');}catch(e){log('HATA '+e.message);}};" +
      "</script></body></html>";
    res.writeHead(200, { "content-type": "text/html; charset=utf-8", "cache-control": "no-store" });
    res.end(body);
    return;
  }
  if (req.url === "/__kumo_logout") {
    res.writeHead(303, {
      location: "/",
      "set-cookie": `${COOKIE}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0`,
      "cache-control": "no-store",
    });
    res.end();
    return;
  }

  if (cookieAuthorized(req) || basicAuthorized(req)) {
    if (!cookieAuthorized(req)) res.setHeader("set-cookie", sessionCookie(req));
    proxyRequest(req, res);
    return;
  }

  const barePath = String(req.url || "/").split("?")[0];
  if ((req.method === "GET" || req.method === "HEAD") && PUBLIC_PATHS.has(barePath)) {
    proxyRequest(req, res);
    return;
  }

  const wantsHtml = String(req.headers.accept || "").includes("text/html");
  if ((req.method === "GET" || req.method === "HEAD") && (wantsHtml || barePath === "/")) {
    sendLogin(res, 200, "");
    return;
  }
  res.writeHead(401, {
    "content-type": "text/plain; charset=utf-8",
    "cache-control": "no-store",
  });
  res.end("KumoBot: authentication required\n");
});

server.on("upgrade", (req, socket, head) => {
  if (!cookieAuthorized(req) && !basicAuthorized(req)) {
    socket.write("HTTP/1.1 401 Unauthorized\r\nConnection: close\r\n\r\n");
    socket.destroy();
    return;
  }

  const upstream = net.connect(TARGET_PORT, TARGET_HOST, () => {
    const lines = Object.entries(req.headers)
      .filter(([key]) => key.toLowerCase() !== "host")
      .map(([key, value]) => `${key}: ${value}`);
    upstream.write(
      `${req.method} ${req.url} HTTP/1.1\r\nHost: ${TARGET_HOST}:${TARGET_PORT}\r\n${lines.join("\r\n")}\r\n\r\n`,
    );
    if (head && head.length) upstream.write(head);
    upstream.pipe(socket);
    socket.pipe(upstream);
  });
  upstream.on("error", () => socket.destroy());
  socket.on("error", () => upstream.destroy());
});

server.on("clientError", (_err, socket) => {
  if (socket.writable) socket.end("HTTP/1.1 400 Bad Request\r\n\r\n");
});

server.listen(LISTEN_PORT, LISTEN_HOST, () => {
  console.log(`kumo auth proxy on ${LISTEN_HOST}:${LISTEN_PORT} -> ${TARGET_HOST}:${TARGET_PORT}`);
});