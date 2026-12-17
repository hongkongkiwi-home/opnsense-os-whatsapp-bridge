//! Embedded single-page web UI (self-contained, no external assets).
//!
//! State-driven pairing wizard: idle → QR scan → pairing code → connected,
//! with live countdowns, auto QR refresh, live event feed (SSE), message log,
//! text + media test sender, and a token gate. NOTE: rendered inside a Rust
//! r#"…"# raw string — never place a double-quote immediately before '#'.

pub const HTML: &str = r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>WhatsApp Bridge</title>
<link rel="icon" href="data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 16 16'><text y='14' font-size='14'>💬</text></svg>">
<style>
:root{
  --bg:#070d1a; --bg2:#0b1424; --card:#101a2e; --card2:#15213a; --line:#22314f;
  --fg:#e6edf7; --muted:#8aa0bf; --dim:#5b6f8d;
  --ok:#34d399; --err:#f87171; --warn:#fbbf24; --accent:#4cc9f0; --brand:#3b82f6;
}
*{box-sizing:border-box}
html,body{margin:0}
body{
  background:radial-gradient(1200px 600px at 80% -10%, #12233f 0%, var(--bg) 55%) fixed, var(--bg);
  color:var(--fg);
  font:14px/1.55 ui-sans-serif,system-ui,-apple-system,'Segoe UI',Roboto,sans-serif;
  -webkit-font-smoothing:antialiased;min-height:100vh;
}
.wrap{max-width:1020px;margin:0 auto;padding:28px 18px 60px}
header{display:flex;align-items:center;justify-content:space-between;gap:12px;flex-wrap:wrap;margin-bottom:18px}
.brand{display:flex;align-items:center;gap:12px}
.logo{width:42px;height:42px;border-radius:12px;display:grid;place-items:center;font-size:22px;
  background:linear-gradient(135deg,#25D366,#128C7E);box-shadow:0 6px 18px rgba(37,211,102,.25)}
.brand h1{font-size:19px;margin:0;letter-spacing:.2px}
.brand .sub{color:var(--muted);font-size:12px;margin-top:2px}
.head-right{display:flex;align-items:center;gap:10px;flex-wrap:wrap}
.pill{display:inline-flex;align-items:center;gap:7px;padding:5px 12px;border-radius:999px;font-size:12px;font-weight:700;border:1px solid transparent}
.pill .dot{width:8px;height:8px;border-radius:50%;background:currentColor;position:relative}
.pill.ok{background:rgba(52,211,153,.12);color:var(--ok);border-color:rgba(52,211,153,.35)}
.pill.warn{background:rgba(251,191,36,.12);color:var(--warn);border-color:rgba(251,191,36,.35)}
.pill.err{background:rgba(248,113,113,.12);color:var(--err);border-color:rgba(248,113,113,.35)}
.pill.off{background:rgba(138,160,191,.1);color:var(--muted);border-color:rgba(138,160,191,.3)}
.pill.ok .dot::after{content:'';position:absolute;inset:-4px;border-radius:50%;background:currentColor;opacity:.35;animation:pulse 1.6s ease-out infinite}
@keyframes pulse{0%{transform:scale(.5);opacity:.5}100%{transform:scale(1.6);opacity:0}}
.card{background:linear-gradient(180deg,var(--card) 0%,var(--bg2) 100%);border:1px solid var(--line);border-radius:16px;padding:18px;margin-bottom:16px;box-shadow:0 8px 24px rgba(2,6,17,.35)}
.card h2{font-size:12px;text-transform:uppercase;letter-spacing:.12em;color:var(--muted);margin:0 0 14px;display:flex;align-items:center;gap:8px}
.card h2 .badge{font-size:10px;background:var(--card2);border:1px solid var(--line);color:var(--dim);border-radius:6px;padding:1px 7px;letter-spacing:.06em}
.hero{display:flex;gap:18px;align-items:center;flex-wrap:wrap}
.hero .big{font-size:22px;font-weight:800;letter-spacing:.2px}
.hero .phone{font-family:ui-monospace,SFMono-Regular,Menlo,monospace;color:var(--accent);font-size:16px;font-weight:700}
.stats{display:grid;grid-template-columns:repeat(auto-fit,minmax(130px,1fr));gap:10px;margin-top:16px}
.stat{background:var(--card2);border:1px solid var(--line);border-radius:12px;padding:10px 12px}
.stat .k{font-size:10px;text-transform:uppercase;letter-spacing:.1em;color:var(--dim);font-weight:800;margin-bottom:3px}
.stat .v{font-size:13.5px;font-weight:600;font-variant-numeric:tabular-nums;overflow-wrap:anywhere}
.steps{display:flex;gap:8px;margin-bottom:16px;flex-wrap:wrap}
.step{display:flex;align-items:center;gap:7px;font-size:12px;color:var(--dim);padding:5px 12px;border-radius:999px;border:1px dashed var(--line)}
.step .n{width:18px;height:18px;border-radius:50%;display:grid;place-items:center;background:var(--card2);font-size:11px;font-weight:800;border:1px solid var(--line)}
.step.active{color:var(--accent);border-color:rgba(76,201,240,.4);border-style:solid}
.step.active .n{background:rgba(76,201,240,.15);color:var(--accent);border-color:rgba(76,201,240,.4)}
.step.done{color:var(--ok);border-color:rgba(52,211,153,.35);border-style:solid}
.step.done .n{background:rgba(52,211,153,.15);color:var(--ok);border-color:rgba(52,211,153,.4)}
.qrbox{display:flex;gap:22px;align-items:flex-start;flex-wrap:wrap}
.qrpanel{background:#fff;border-radius:18px;padding:14px;position:relative;box-shadow:0 10px 30px rgba(2,6,17,.5)}
.qrpanel svg{display:block;width:216px;height:216px}
.qr-corner{position:absolute;width:22px;height:22px;border:3px solid var(--brand);border-radius:4px}
.qr-corner.tl{top:-3px;left:-3px;border-right:none;border-bottom:none;border-radius:12px 0 0 0}
.qr-corner.tr{top:-3px;right:-3px;border-left:none;border-bottom:none;border-radius:0 12px 0 0}
.qr-corner.bl{bottom:-3px;left:-3px;border-right:none;border-top:none;border-radius:0 0 0 12px}
.qr-corner.br{bottom:-3px;right:-3px;border-left:none;border-top:none;border-radius:0 0 12px 0}
.count{position:relative;height:6px;background:var(--card2);border-radius:999px;overflow:hidden;margin:10px 0 6px}
.count i{position:absolute;inset:0;background:linear-gradient(90deg,var(--accent),#3b82f6);border-radius:999px;transform-origin:left;transition:transform .3s linear}
.hint{color:var(--muted);font-size:12.5px}
.hint b{color:var(--fg)}
.hint ol{margin:8px 0 0;padding-left:18px;display:grid;gap:4px}
.code{font-family:ui-monospace,SFMono-Regular,Menlo,monospace;font-size:44px;font-weight:800;letter-spacing:.14em;color:var(--accent);text-shadow:0 0 24px rgba(76,201,240,.35);user-select:all;cursor:pointer}
.row{display:flex;flex-wrap:wrap;gap:8px;align-items:center;margin-top:12px}
input,select{background:#0a1120;border:1px solid var(--line);color:var(--fg);border-radius:10px;padding:9px 12px;font:inherit;min-width:180px}
input:focus,select:focus{outline:none;border-color:var(--brand);box-shadow:0 0 0 3px rgba(59,130,246,.18)}
button{font:inherit;font-weight:700;border:none;border-radius:10px;padding:9px 16px;cursor:pointer;background:linear-gradient(135deg,#3b82f6,#2563eb);color:#fff;transition:.15s;box-shadow:0 4px 14px rgba(37,99,235,.3)}
button:hover{filter:brightness(1.12)}
button:disabled{opacity:.45;cursor:not-allowed;box-shadow:none}
button.ghost{background:transparent;border:1px solid var(--line);color:var(--fg);box-shadow:none}
button.danger{background:linear-gradient(135deg,#ef4444,#dc2626);box-shadow:0 4px 14px rgba(220,38,38,.3)}
button.big{padding:13px 26px;font-size:15px;border-radius:12px}
.banner{border-radius:12px;padding:10px 14px;font-size:13px;margin-top:12px;display:none}
.banner.err{background:rgba(248,113,113,.1);border:1px solid rgba(248,113,113,.35);color:var(--err)}
.banner.ok{background:rgba(52,211,153,.1);border:1px solid rgba(52,211,153,.35);color:var(--ok)}
.grid2{display:grid;grid-template-columns:1fr 1fr;gap:16px}
@media(max-width:760px){.grid2{grid-template-columns:1fr}}
.feed{max-height:240px;overflow:auto;display:grid;gap:6px}
.msgrow{display:grid;grid-template-columns:auto 1fr auto;gap:10px;align-items:baseline;padding:8px 10px;background:var(--card2);border:1px solid var(--line);border-radius:10px;font-size:12.5px}
.msgrow .who{font-weight:700}
.msgrow .who.me{color:var(--ok)}
.msgrow .txt{color:var(--muted);overflow-wrap:anywhere}
.msgrow .when{color:var(--dim);font-size:11px;white-space:nowrap}
.tag{font-size:10px;font-weight:800;letter-spacing:.08em;text-transform:uppercase;padding:2px 7px;border-radius:6px;background:var(--card2);border:1px solid var(--line);color:var(--muted)}
.tag.err{color:var(--err);border-color:rgba(248,113,113,.35)}
.tag.ok{color:var(--ok);border-color:rgba(52,211,153,.35)}
.tag.warn{color:var(--warn);border-color:rgba(251,191,36,.35)}
.log{max-height:200px;overflow:auto;font-family:ui-monospace,SFMono-Regular,Menlo,monospace;font-size:11.5px;color:var(--muted);display:grid;gap:3px}
.log .ln{display:flex;gap:8px}
.log .t{color:var(--dim);flex-shrink:0}
.mono{font-family:ui-monospace,SFMono-Regular,Menlo,monospace}
.mini{background:var(--card);border:1px solid var(--line);color:var(--muted);border-radius:6px;padding:1px 6px;font-size:11px;cursor:pointer;box-shadow:none}
.mini:hover{color:var(--fg);border-color:var(--accent)}
.minibar{display:inline-flex;gap:3px;margin-left:8px;opacity:.55}
.msgrow:hover .minibar{opacity:1}
.dlink{color:var(--accent);font-size:12px;text-decoration:none}
.toasts{position:fixed;right:18px;bottom:18px;display:grid;gap:8px;z-index:50}
.toast{background:var(--card2);border:1px solid var(--line);border-left:3px solid var(--accent);border-radius:10px;padding:10px 14px;font-size:13px;box-shadow:0 10px 30px rgba(2,6,17,.5);animation:slidein .2s ease-out;max-width:340px}
.toast.ok{border-left-color:var(--ok)} .toast.err{border-left-color:var(--err)} .toast.warn{border-left-color:var(--warn)}
@keyframes slidein{from{transform:translateY(8px);opacity:0}to{transform:none;opacity:1}}
.sk{color:var(--dim)}
.spin{display:inline-block;width:14px;height:14px;border:2px solid var(--line);border-top-color:var(--accent);border-radius:50%;animation:rot .8s linear infinite;vertical-align:-2px;margin-right:6px}
@keyframes rot{to{transform:rotate(360deg)}}
footer{color:var(--dim);font-size:11.5px;margin-top:26px;display:flex;gap:14px;flex-wrap:wrap;align-items:center}
.hidden{display:none!important}
.tokenbox{max-width:430px;margin:40px auto}
label{display:block;font-size:12px;color:var(--muted);margin-bottom:6px;font-weight:600}
curlbox{display:block}
pre.curl{background:#0a1120;border:1px solid var(--line);border-radius:10px;padding:12px;font-family:ui-monospace,Menlo,monospace;font-size:11.5px;color:var(--muted);overflow:auto;white-space:pre-wrap;word-break:break-all;position:relative;margin:8px 0 0}
</style>
</head>
<body>
<div class="wrap">
  <header>
    <div class="brand">
      <div class="logo">&#128172;</div>
      <div>
        <h1>WhatsApp Bridge</h1>
        <div class="sub">os-whatsapp-bridge &middot; daemon <span id="ver" class="mono">—</span></div>
      </div>
    </div>
    <div class="head-right">
      <span id="hero-pill" class="pill off"><span class="dot"></span><span id="hero-text">connecting…</span></span>
      <button class="danger" id="btn-logout" style="display:none">&#128279; Unlink</button>
    </div>
  </header>

  <!-- token gate -->
  <div class="card tokenbox hidden" id="tokenbox">
    <h2>API token required</h2>
    <label for="token">Paste the bridge API token</label>
    <div class="row" style="margin-top:0">
      <input id="token" type="password" placeholder="token from /var/db/whatsapp-bridge/api-token" style="flex:1;min-width:0">
      <button id="btn-token">Unlock</button>
    </div>
    <p class="hint" style="margin-top:10px">The token is generated on first start. In OPNsense, open
    <b>Services → Messaging Bridges → WhatsApp → API &amp; webhooks</b> and select <b>Copy token</b>.</p>
    <div class="banner err" id="token-err"></div>
  </div>

  <div id="app">
    <!-- hero -->
    <div class="card">
      <div class="hero">
        <div>
          <div id="hero-big" class="big sk">Connecting…</div>
          <div style="margin-top:4px"><span id="hero-phone" class="phone"></span></div>
        </div>
        <div style="margin-left:auto"></div>
        <div class="stats" style="margin-top:0;flex:1;min-width:280px">
          <div class="stat"><div class="k">Device</div><div class="v" id="st-device">—</div></div>
          <div class="stat"><div class="k">Uptime</div><div class="v" id="st-uptime">—</div></div>
          <div class="stat"><div class="k">Messages</div><div class="v" id="st-msgs">—</div></div>
          <div class="stat"><div class="k">Webhook</div><div class="v" id="st-webhook">—</div></div>
          <div class="stat"><div class="k">API bind</div><div class="v" id="st-expose">—</div></div>
        </div>
      </div>
      <div id="pair-error" class="banner err"></div>
      <div id="pair-ok" class="banner ok"></div>
    </div>

    <!-- pairing wizard -->
    <div class="card" id="card-pairing">
      <h2>Pair a device <span class="badge">one-time</span></h2>
      <div class="steps">
        <div class="step" id="step1"><span class="n">1</span> Generate QR or code</div>
        <div class="step" id="step2"><span class="n">2</span> Approve on phone</div>
        <div class="step" id="step3"><span class="n">3</span> Connected</div>
      </div>

      <div id="pair-generating" class="hidden">
        <span class="spin"></span><span class="hint">Requesting a pairing session from WhatsApp…</span>
      </div>

      <div id="pair-idle" class="hidden">
        <p class="hint">Link your WhatsApp account to this router as a <b>companion device</b> — the same
        mechanism WhatsApp Web uses. Pick a method below; both run in parallel and whichever you
        finish first wins.</p>
        <div class="row" style="align-items:stretch">
          <button class="big" id="btn-qr-start">&#128247; Pair with QR code</button>
          <div style="display:flex;gap:8px;align-items:center;flex:1;min-width:260px">
            <input id="phone" placeholder="+64 21 234 5678" aria-label="Phone number with country code" style="flex:1;min-width:0">
            <button class="ghost" id="btn-code-get">Pairing code</button>
          </div>
        </div>
        <p class="hint" style="margin-top:10px">No camera handy? Enter your phone number and type the 8-character
        code into <b>WhatsApp → Linked devices → Link with phone number</b>.</p>
      </div>

      <div id="pair-qr" class="hidden">
        <div class="qrbox">
          <div class="qrpanel">
            <div class="qr-corner tl"></div><div class="qr-corner tr"></div>
            <div class="qr-corner bl"></div><div class="qr-corner br"></div>
            <div id="qr"></div>
          </div>
          <div style="flex:1;min-width:240px">
            <div class="hint">
              <b>On your phone:</b>
              <ol>
                <li>Open <b>WhatsApp</b> → <b>Settings</b> → <b>Linked devices</b></li>
                <li>Tap <b>Link a device</b></li>
                <li>Point the camera at this code</li>
              </ol>
            </div>
            <div class="count"><i id="qr-bar"></i></div>
            <div class="hint">Codes rotate automatically &middot; <span id="qr-exp" class="mono"></span></div>
            <div class="row">
              <button class="ghost" id="btn-qr-refresh">&#8635; New code</button>
            </div>
          </div>
        </div>
      </div>

      <div id="pair-code" class="hidden">
        <p class="hint"><b>On your phone:</b> WhatsApp → <b>Linked devices</b> → <b>Link with phone number</b>,
        then enter this code:</p>
        <div class="row" style="margin:14px 0 4px">
          <div class="code" id="code" title="click to copy">——————</div>
          <button class="ghost" id="btn-code-copy">Copy</button>
        </div>
        <div class="count"><i id="code-bar"></i></div>
        <div class="hint">Valid for <span id="code-exp" class="mono"></span> &middot;
        <button class="ghost" id="btn-code-cancel" style="padding:5px 12px;font-size:12px">Cancel</button></div>
      </div>

    <!-- send -->
    <div class="card" id="card-send">
      <h2>Send a message</h2>
      <div class="row" style="margin-top:0">
        <input id="to" placeholder="+64 21 234 5678 or 123456789@g.us" aria-label="Recipient" style="flex:1;min-width:220px">
        <input id="text" placeholder="Hello from your router" aria-label="Message text" style="flex:2;min-width:220px">
        <button id="btn-send">&#10148; Send</button>
      </div>
      <div class="row">
        <select id="mtype" aria-label="Media type" style="min-width:110px">
          <option value="image">image</option>
          <option value="video">video</option>
          <option value="audio">audio</option>
          <option value="voice">voice</option>
          <option value="document">document</option>
          <option value="sticker">sticker</option>
        </select>
        <input id="murl" placeholder="https://example.com/photo.jpg  (media URL)" aria-label="Media URL" style="flex:2;min-width:220px">
        <input id="mcap" placeholder="caption / filename (optional)" aria-label="Caption or filename" style="flex:1;min-width:180px">
        <button class="ghost" id="btn-send-media">Send media</button>
      </div>
      <p class="hint" style="margin-top:8px">Bare numbers go to individual chats; group IDs end in
      <span class="mono">@g.us</span>. The API accepts base64 media too — see
      <span class="mono">/api/v1/send/media</span> in the README.</p>
    </div>

    <!-- mcp -->
    <div class="card" id="card-mcp">
      <h2>MCP for AI agents <span class="badge" id="mcp-state">checking…</span></h2>
      <p class="hint" style="margin-top:0">Agents connect to <span class="mono">/mcp</span> with their own
      scoped tokens (read / send / admin) — not the API token above. OAuth clients register via the
      MCP spec and wait here for approval. Enable the endpoint in
      <b>Services → Messaging Bridges → WhatsApp → Settings → Enable MCP Endpoint</b>.</p>

      <div id="mcp-pending-box" style="display:none">
        <p class="hint" style="margin-bottom:6px"><b>Pending OAuth approvals</b> — approve to let the
        client complete its flow (its waiting page redirects automatically):</p>
        <div id="mcp-pending" class="feed" style="max-height:180px"></div>
      </div>

      <div class="row" style="margin-top:14px">
        <input id="mcp-agent-name" placeholder="agent name (e.g. claude-home)" aria-label="Agent name" style="min-width:220px">
        <select id="mcp-agent-scopes" style="min-width:160px">
          <option value="read">read-only</option>
          <option value="read send">read + send</option>
          <option value="read send admin">full (admin)</option>
        </select>
        <button class="ghost" id="btn-mcp-add">Add agent token</button>
      </div>
      <div class="banner ok" id="mcp-token-banner"></div>
      <div class="feed" id="mcp-agents" style="margin-top:10px;max-height:200px"></div>
      <div class="feed" id="mcp-clients" style="margin-top:6px;max-height:160px"></div>
    </div>

    <div class="grid2">
      <div class="card">
        <h2>Recent messages <span class="badge" id="msg-count">0</span></h2>
        <div class="feed" id="msgs"><div class="hint">No messages received yet.</div></div>
      </div>
      <div class="card">
        <h2>Live events <span class="badge">SSE</span></h2>
        <div class="log" id="log"><div class="ln"><span class="t">—</span><span>waiting for events…</span></div></div>
      </div>
    </div>

    <!-- api token -->
    <div class="card">
      <h2>API access</h2>
      <div class="hint" style="margin-top:0">All <span class="mono">/api/v1/…</span> endpoints need
      <span class="mono">Authorization: Bearer &lt;token&gt;</span>. The token lives in
      <span class="mono">/var/db/whatsapp-bridge/api-token</span> — you used it to open this page — and can
      also be copied in OPNsense (Services → Messaging Bridges → WhatsApp → API &amp; webhooks). &nbsp;
      <button class="ghost" id="btn-curl" style="padding:4px 10px;font-size:11.5px">Copy curl examples</button></div>
      <pre class="curl hidden" id="curl"></pre>
    </div>

    <footer>
      <span>whatsappbridge-daemon <span class="mono" id="ver2"></span></span>
      <span>powered by whatsapp-rust</span>
      <span style="margin-left:auto">Unofficial client — may violate Meta ToS</span>
    </footer>
  </div>

  <div class="toasts" id="toasts" role="status" aria-live="polite"></div>
</div>

<script nonce="__CSP_NONCE__">
'use strict';
const $ = (id) => document.getElementById(id);
let token = localStorage.getItem('wab-token') || '';
let lastStatus = null;
let qrExpiresAt = 0, codeExpiresAt = 0, generatingUntil = 0;
let es = null;

const esc = (s) => (s ?? '').toString().replace(/[&<>"']/g, c => ({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
const now = () => Date.now();
const hhmmss = (ts) => new Date(ts).toLocaleTimeString();
const fmtUptime = (s) => s >= 3600 ? Math.floor(s/3600)+'h '+Math.floor(s%3600/60)+'m' : s >= 60 ? Math.floor(s/60)+' min' : s+'s';

function toast(text, kind) {
  const el = document.createElement('div');
  el.className = 'toast ' + (kind || '');
  el.textContent = text;
  $('toasts').appendChild(el);
  setTimeout(() => { el.style.opacity = '0'; el.style.transition = 'opacity .3s'; }, 3800);
  setTimeout(() => el.remove(), 4200);
}

async function api(path, opts = {}) {
  const headers = Object.assign({ 'Authorization': 'Bearer ' + token }, opts.headers || {});
  // axum's JSON extractor requires this; fetch would otherwise send
  // text/plain and every POST would be rejected with 415.
  if (opts.body != null && !headers['Content-Type']) headers['Content-Type'] = 'application/json';
  const res = await fetch(path, Object.assign({}, opts, { headers }));
  if (res.status === 401) { showTokenGate('Invalid or missing token.'); throw new Error('unauthorized'); }
  return res.json().catch(() => ({ ok: false, error: res.status + ' ' + res.statusText }));
}

let gateShown = false;
function showTokenGate(err) {
  if (es) { es.close(); es = null; }
  $('tokenbox').classList.remove('hidden');
  $('app').classList.add('hidden');
  const box = $('token-err');
  if (err) { box.textContent = err; box.style.display = 'block'; }
  else { box.style.display = 'none'; }
  // A 401 means the stored token is dead: forget it so polling stops instead
  // of hammering the API (and re-showing the gate) every few seconds.
  if (err) { token = ''; localStorage.removeItem('wab-token'); }
  // Focus once, not on every failed poll while the user types/pastes.
  if (!gateShown) { gateShown = true; $('token').focus(); }
}

$('btn-token').onclick = () => {
  token = $('token').value.trim();
  if (!token) return;
  gateShown = false;
  localStorage.setItem('wab-token', token);
  $('tokenbox').classList.add('hidden');
  $('app').classList.remove('hidden');
  $('token-err').style.display = 'none';
  refreshAll();
};

function setHero(kind, text) {
  $('hero-pill').className = 'pill ' + kind;
  $('hero-text').textContent = text;
}

function setSteps(n) {
  ['step1','step2','step3'].forEach((id, i) => {
    const el = $(id);
    el.className = 'step' + (i + 1 < n ? ' done' : i + 1 === n ? ' active' : '');
    el.querySelector('.n').textContent = (i + 1 < n) ? '✓' : String(i + 1);
  });
}

let phase = 'idle';
const GEN_WINDOW = 25000;

function renderStatus(s) {
  lastStatus = s;
  const sess = s.session || {};
  const pairing = s.pairing || {};
  $('ver').textContent = 'v' + s.version;
  $('ver2').textContent = 'v' + s.version;
  $('st-device').textContent = s.device_name || '—';
  $('st-uptime').textContent = fmtUptime(s.uptime_secs || 0);
  $('st-msgs').textContent = s.stored_messages != null ? s.stored_messages : '—';
  $('st-webhook').textContent = s.webhook_enabled ? 'enabled' : 'disabled';
  const exposed = s.listen.startsWith('0.0.0.0') || s.listen.startsWith('::');
  $('st-expose').textContent = exposed ? 'all interfaces' : 'local only';
  $('st-expose').style.color = exposed ? 'var(--warn)' : 'var(--ok)';
  $('msg-count').textContent = s.stored_messages || 0;

  const loggedIn = !!sess.logged_in, conn = !!sess.socket_connected;
  $('btn-logout').style.display = loggedIn ? '' : 'none';
  $('card-send').style.display = loggedIn ? '' : 'none';
  $('hero-phone').textContent = sess.phone || '';

  if (loggedIn && conn) {
    setHero('ok', 'Connected');
    $('hero-big').textContent = 'Linked to WhatsApp';
    if (phase !== 'connected') toast('WhatsApp linked successfully!', 'ok');
    phase = 'connected';
    setSteps(3);
  } else if (loggedIn) {
    setHero('warn', 'Reconnecting…');
    $('hero-big').textContent = 'Linked to WhatsApp';
    phase = 'connected';
    setSteps(3);
  } else if (pairing.qr_active) {
    setHero('warn', 'Waiting for QR scan');
    $('hero-big').textContent = 'Scan the code with your phone';
    phase = 'qr';
    setSteps(2);
    qrExpiresAt = now() + (pairing.qr_expires_secs || 0) * 1000;
  } else if (pairing.code_active) {
    setHero('warn', 'Waiting for pairing code entry');
    $('hero-big').textContent = 'Enter the code on your phone';
    phase = 'code';
    setSteps(2);
    codeExpiresAt = now() + (pairing.pair_code_expires_secs || 0) * 1000;
    $('code').textContent = formatCode(pairing.pair_code || '');
  } else if (now() < generatingUntil) {
    setHero('warn', 'Contacting WhatsApp…');
    $('hero-big').textContent = 'Generating pairing session';
    phase = 'generating';
    setSteps(1);
  } else {
    setHero('err', 'Not paired');
    $('hero-big').textContent = 'Not linked yet';
    phase = 'idle';
    setSteps(1);
  }

  $('pair-error').style.display = pairing.last_error ? 'block' : 'none';
  $('pair-error').textContent = pairing.last_error || '';

  // wizard panels
  const showWizard = !loggedIn;
  $('card-pairing').style.display = showWizard ? '' : 'none';
  $('card-send').style.display = loggedIn ? '' : 'none';
  $('btn-logout').style.display = loggedIn ? '' : 'none';
  if (!showWizard) { hideAllPairPanels(); return; }
  if (phase === 'qr') {
    showPairPanel('pair-qr');
  } else if (phase === 'code') {
    showPairPanel('pair-code');
  } else if (phase === 'generating') {
    showPairPanel('pair-generating');
  } else {
    showPairPanel('pair-idle');
  }
}

function hideAllPairPanels() {
  ['pair-idle','pair-qr','pair-code','pair-generating'].forEach(id => $(id).classList.add('hidden'));
}
function showPairPanel(id) {
  hideAllPairPanels();
  $(id).classList.remove('hidden');
}

function formatCode(code) {
  return code.replace(/(.{4})(?=.)/g, '$1\u2009');
}

function renderQr(data) {
  if (!(data && data.ok && data.active)) return;
  qrExpiresAt = now() + (data.expires_secs || 0) * 1000;
  $('qr').innerHTML = data.qr_svg || '';
}

async function refreshStatus() {
  if (!token) return;
  try {
    const s = await api('/api/v1/status');
    if (s && s.ok) renderStatus(s);
  } catch (e) { if (e.message !== 'unauthorized') toast('status: ' + e.message, 'err'); }
}

async function refreshQr() {
  try {
    const d = await api('/api/v1/qr');
    renderQr(d);
  } catch (_) {}
}

async function refreshMessages() {
  const d = await api('/api/v1/messages?limit=25');
  if (!d.ok) return;
  const box = $('msgs');
  if (!d.messages.length) { box.innerHTML = '<div class="hint">No messages received yet.</div>'; return; }
  box.innerHTML = d.messages.map(m => {
    const kind = m.type || m.kind || 'message';
    return `
    <div class="msgrow">
      <span class="who ${m.from_me ? 'me' : ''}" title="${esc(m.chat)}">${esc(m.from_me ? 'me' : m.sender)}</span>
      <span class="txt">${esc(m.text || '[' + kind + ']')} <span class="tag">${esc(kind)}</span></span>
      <span class="when">${hhmmss(m.ts * 1000)}</span>
    </div>`;
  }).join('');
}

function tick() {
  const t = now();
  const upd = (exp, bar, label, window) => {
    if (!exp || exp <= t) {
      if (exp) { $(bar).style.transform = 'scaleX(0)'; $(label).textContent = 'expired'; }
      return;
    }
    const remainMs = exp - t;
    const frac = Math.max(0, Math.min(1, remainMs / window));
    $(bar).style.transform = 'scaleX(' + frac + ')';
    $(label).textContent = 'expires in ' + Math.ceil(remainMs / 1000) + 's';
  };
  upd(qrExpiresAt, 'qr-bar', 'qr-exp', 60000);
  upd(codeExpiresAt, 'code-bar', 'code-exp', 180000);
}
setInterval(tick, 300);

setInterval(refreshStatus, 2500);
setInterval(() => { if (phase === 'qr') refreshQr(); }, 2000);
setInterval(() => { if (phase === 'connected') refreshMessages(); }, 5000);

function connectSse() {
  if (!token) return;
  // Reconnect with the current token (a stale stream 401s and stays closed).
  if (es) { es.close(); es = null; }
  es = new EventSource('/api/v1/events?token=' + encodeURIComponent(token));
  es.onmessage = (e) => {
    try {
      const v = JSON.parse(e.data);
      const kind = v.event || '?';
      const cls = kind.includes('success') || kind === 'connected' ? 'ok'
        : (kind.includes('error') || kind.includes('out')) ? 'err' : 'warn';
      const ln = document.createElement('div');
      ln.className = 'ln';
      ln.innerHTML = '<span class="t">' + hhmmss(now()) + '</span><span><span class="tag ' + cls + '">' + esc(kind) + '</span> ' +
        esc(v.data && v.data.text ? (v.data.sender + ': ' + v.data.text) : '') + '</span>';
      const log = $('log');
      if (log.querySelector('.hint')) log.innerHTML = '';
      log.prepend(ln);
      while (log.children.length > 150) log.lastChild.remove();
      if (kind === 'pair_success') { toast('Paired successfully!', 'ok'); refreshStatus(); }
      if (kind === 'message') refreshMessages();
    } catch (_) {}
  };
  es.onerror = () => {
    // Browser retries transient drops; a 401 closes the stream permanently.
    if (es && es.readyState === EventSource.CLOSED) { es.close(); es = null; }
  };
}

// ---------- actions ----------
$('btn-qr-start').onclick = $('btn-qr-refresh').onclick = async (e) => {
  // currentTarget is null once the handler awaits: keep the element.
  const btn = e.currentTarget;
  btn.disabled = true;
  generatingUntil = now() + GEN_WINDOW;
  phase = 'generating';
  try {
    const d = await api('/api/v1/pair/restart', { method: 'POST' });
    if (!d.ok) throw new Error(d.error || 'failed');
    toast('Pairing session started — scan the QR.', 'ok');
    refreshStatus();
  } catch (err) {
    toast('Restart pairing: ' + err.message, 'err');
    generatingUntil = 0;
    refreshStatus();
  }
  btn.disabled = false;
};

$('btn-code-get').onclick = async () => {
  const phone = $('phone').value.trim();
  if (!phone) { toast('Enter your phone number first.', 'warn'); return; }
  $('btn-code-get').disabled = true;
  try {
    const d = await api('/api/v1/pair/code', { method: 'POST', body: JSON.stringify({ phone }) });
    if (!d.ok) throw new Error(d.error || 'failed');
    codeExpiresAt = now() + (d.expires_secs || 180) * 1000;
    $('code').textContent = formatCode(d.code || '');
    toast('Enter the code on your phone.', 'ok');
    refreshStatus();
  } catch (err) { toast('Pairing code: ' + err.message, 'err'); }
  $('btn-code-get').disabled = false;
};

$('btn-code-cancel').onclick = async () => {
  await api('/api/v1/pair/cancel', { method: 'POST' });
  toast('Pairing cancelled.', 'warn');
  refreshStatus();
};

$('btn-logout').onclick = async () => {
  if (!confirm('Unlink this device from WhatsApp? You will need to pair again.')) return;
  try {
    await api('/api/v1/logout', { method: 'POST' });
    toast('Device unlinked.', 'warn');
    refreshStatus();
  } catch (err) { toast('Logout: ' + err.message, 'err'); }
};

$('btn-send').onclick = async () => {
  const to = $('to').value.trim(), text = $('text').value;
  if (!to || !text) { toast('Recipient and message required.', 'warn'); return; }
  $('btn-send').disabled = true;
  try {
    const d = await api('/api/v1/send/text', { method: 'POST', body: JSON.stringify({ to, text }) });
    if (!d.ok) throw new Error(d.error || 'failed');
    toast('Sent (' + d.message_id + ').', 'ok');
    $('text').value = '';
  } catch (err) { toast('Send: ' + err.message, 'err'); }
  $('btn-send').disabled = false;
};

$('btn-send-media').onclick = async () => {
  const to = $('to').value.trim(), url = $('murl').value.trim();
  if (!to || !url) { toast('Recipient and media URL required.', 'warn'); return; }
  const body = { to, type: $('mtype').value, url };
  const cap = $('mcap').value.trim();
  if (cap) { if ($('mtype').value === 'document') body.filename = cap; else body.caption = cap; }
  $('btn-send-media').disabled = true;
  try {
    const d = await api('/api/v1/send/media', { method: 'POST', body: JSON.stringify(body) });
    if (!d.ok) throw new Error(d.error || 'failed');
    toast('Media sent (' + d.message_id + ').', 'ok');
    $('murl').value = ''; $('mcap').value = '';
  } catch (err) { toast('Send media: ' + err.message, 'err'); }
  $('btn-send-media').disabled = false;
};

$('code').onclick = $('btn-code-copy').onclick = () => {
  const code = lastStatus && lastStatus.pairing ? lastStatus.pairing.pair_code : '';
  if (code && navigator.clipboard) { navigator.clipboard.writeText(code); toast('Code copied.', 'ok'); }
};

$('btn-curl').onclick = () => {
  const el = $('curl');
  const base = location.origin;
  el.textContent = [
    '# status',
    'curl -s -H "Authorization: Bearer $TOKEN" ' + base + '/api/v1/status',
    '',
    '# send a text',
    'curl -s -X POST -H "Authorization: Bearer $TOKEN" -H \'Content-Type: application/json\' \\',
    "     -d '{\"to\":\"+64211234567\",\"text\":\"Hello\"}' \\",
    '     ' + base + '/api/v1/send/text',
    '',
    '# send an image by URL',
    'curl -s -X POST -H "Authorization: Bearer $TOKEN" -H \'Content-Type: application/json\' \\',
    "     -d '{\"to\":\"+64211234567\",\"type\":\"image\",\"url\":\"https://example.com/cat.jpg\"}' \\",
    '     ' + base + '/api/v1/send/media',
    '',
    '# live events',
    'curl -s -N -H "Authorization: Bearer $TOKEN" ' + base + '/api/v1/events'
  ].join('\n');
  el.classList.toggle('hidden');
};

// ------------------------------------------------------------------ mcp admin

let mcpEnabled = null; // tri-state: null unknown

async function mcpCall(path, opts = {}) {
  const d = await api(path, opts);
  if (d.ok === false && /disabled/i.test(d.error || '')) {
    mcpEnabled = false;
    return null;
  }
  mcpEnabled = true;
  return d;
}

function mcpRow(left, right, actions) {
  const div = document.createElement('div');
  div.className = 'msgrow';
  div.style.gridTemplateColumns = '1fr auto';
  const l = document.createElement('div');
  l.innerHTML = left;
  div.appendChild(l);
  const r = document.createElement('div');
  r.className = 'row';
  r.style.marginTop = '0';
  (actions || []).forEach(a => {
    const b = document.createElement('button');
    b.className = a.danger ? 'danger' : 'ghost';
    b.style.padding = '4px 10px';
    b.style.fontSize = '11.5px';
    b.textContent = a.label;
    b.onclick = a.onclick;
    r.appendChild(b);
  });
  div.appendChild(r);
  return div;
}

async function refreshMcp() {
  try {
    const [pend, agents, clients] = await Promise.all([
      mcpCall('/api/v1/mcp/pending'),
      mcpCall('/api/v1/mcp/agents'),
      mcpCall('/api/v1/mcp/clients')
    ]);
    const st = $('mcp-state');
    if (mcpEnabled === false) {
      st.textContent = 'disabled';
      st.className = 'badge';
      // No point polling three admin endpoints that 409 every time.
      if (mcpTimer) { clearInterval(mcpTimer); mcpTimer = null; }
      return;
    }
    st.textContent = 'enabled';
    st.className = 'badge ok';

    // pending approvals
    const plist = (pend && pend.pending) || [];
    const pbox = $('mcp-pending');
    pbox.innerHTML = '';
    $('mcp-pending-box').style.display = plist.length ? '' : 'none';
    plist.forEach(p => {
      pbox.appendChild(mcpRow(
        '<span class="who">' + esc(p.client_name) + '</span> ' +
        '<span class="txt">requests <b>' + esc(p.scope) + '</b><br>' +
        'redirect: <span class="mono">' + esc(p.redirect_uri) + '</span> · id <span class="mono">' + esc(p.request_id) + '</span></span>',
        '', [
          { label: esc(p.scope).includes('admin') ? 'Approve (incl. admin)' : 'Approve', onclick: () => mcpDecide(p.request_id, 'approve', p.scope) },
          { label: 'Deny', danger: true, onclick: () => mcpDecide(p.request_id, 'deny') }
        ]));
    });

    // agent tokens
    const alist = (agents && agents.agents) || [];
    const abox = $('mcp-agents');
    abox.innerHTML = '';
    if (!alist.length) abox.innerHTML = '<div class="hint">No agent tokens yet.</div>';
    alist.forEach(a => {
      abox.appendChild(mcpRow(
        '<span class="who">' + esc(a.name) + '</span> ' +
        '<span class="txt"><span class="mono">' + esc((a.scopes || []).join(' ')) + '</span>' +
        (a.enabled ? '' : ' <span class="tag err">disabled</span>') + '</span>',
        '', [
          { label: 'Revoke', danger: true, onclick: async () => {
              if (!confirm('Revoke agent token "' + a.name + '"?')) return;
              await mcpCall('/api/v1/mcp/agents/revoke', { method: 'POST', body: JSON.stringify({ name: a.name }) });
              toast('Agent revoked.', 'warn');
              refreshMcp();
            } }
        ]));
    });

    // oauth clients
    const clist = (clients && clients.clients) || [];
    const cbox = $('mcp-clients');
    cbox.innerHTML = '';
    clist.forEach(c => {
      cbox.appendChild(mcpRow(
        '<span class="who">' + esc(c.client_name || 'oauth client') + '</span> ' +
        '<span class="txt">oauth · ' + (c.active_tokens || 0) + ' live token(s) · ' +
        '<span class="mono">' + esc((c.client_id || '').slice(0, 18)) + '…</span></span>',
        '', [
          { label: 'Revoke', danger: true, onclick: async () => {
              if (!confirm('Revoke this OAuth client and all its tokens?')) return;
              await mcpCall('/api/v1/mcp/clients/revoke', { method: 'POST', body: JSON.stringify({ client_id: c.client_id }) });
              toast('Client revoked.', 'warn');
              refreshMcp();
            } }
        ]));
    });
  } catch (e) { /* endpoint absent in older daemons */ }
}

async function mcpDecide(requestId, decision, scope) {
  const body = { request_id: requestId, decision };
  if (decision === 'approve' && scope) {
    const narrowed = prompt('Grant scopes (space separated, may narrow):', scope);
    if (narrowed === null) return;
    body.scopes = narrowed.trim().split(/\s+/).filter(Boolean);
    if (body.scopes.includes('admin') &&
        !confirm('Grant FULL admin access (pairing, unlink, delete messages, group management)?')) return;
  }
  const d = await mcpCall('/api/v1/mcp/approve', { method: 'POST', body: JSON.stringify(body) });
  if (!d || !d.ok) { toast((d && d.error) || 'Failed.', 'err'); return; }
  if (decision === 'approve' && d.redirect_url) {
    const banner = $('mcp-token-banner');
    banner.textContent = 'Approved. If the client tab already closed, hand it this recovery URL: ' + d.redirect_url;
    banner.style.display = 'block';
    if (navigator.clipboard) navigator.clipboard.writeText(d.redirect_url);
  } else {
    toast('Request denied.', 'warn');
  }
  refreshMcp();
}

$('btn-mcp-add').onclick = async () => {
  const name = $('mcp-agent-name').value.trim();
  if (!name) { toast('Enter an agent name.', 'warn'); return; }
  const scopes = $('mcp-agent-scopes').value.trim().split(/\s+/);
  if (scopes.includes('admin') && !confirm('Grant FULL admin access (pairing, logout, delete messages) to "' + name + '"?\n\nThe token is shown once — store it now.')) return;
  const d = await mcpCall('/api/v1/mcp/agents', { method: 'POST', body: JSON.stringify({ name, scopes }) });
  if (!d || !d.ok) { toast((d && d.error) || 'Failed.', 'err'); return; }
  const banner = $('mcp-token-banner');
  banner.textContent = 'Token for "' + d.agent.name + '" (shown once): ' + d.agent.token;
  banner.style.display = 'block';
  if (navigator.clipboard) navigator.clipboard.writeText(d.agent.token);
  $('mcp-agent-name').value = '';
  toast('Agent added — token copied to clipboard.', 'ok');
  refreshMcp();
};

// Do not leave a freshly minted token on screen when the tab is hidden.
document.addEventListener('visibilitychange', () => {
  if (document.hidden) {
    const banner = $('mcp-token-banner');
    banner.textContent = '';
    banner.style.display = 'none';
  }
});

if (!token) showTokenGate();
else refreshAll();

let mcpTimer = null;
async function refreshAll() {
  try { await refreshStatus(); } catch (e) { return; }
  refreshMcp();
  connectSse();
  if (!mcpTimer) mcpTimer = setInterval(refreshMcp, 8000);
}
</script>
</body>
</html>"#;
