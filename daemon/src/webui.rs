//! Embedded single-page web UI (self-contained, no external assets).

pub const HTML: &str = r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>WhatsApp Bridge</title>
<style>
:root { --bg:#0f172a; --card:#1e293b; --line:#334155; --fg:#e2e8f0; --muted:#94a3b8; --ok:#22c55e; --err:#ef4444; --warn:#f59e0b; --accent:#38bdf8; }
* { box-sizing:border-box; }
body { margin:0; background:var(--bg); color:var(--fg); font:14px/1.5 ui-sans-serif,system-ui,Segoe UI,Roboto,sans-serif; }
.wrap { max-width:960px; margin:0 auto; padding:24px 16px 48px; }
h1 { font-size:20px; margin:0 0 4px; } h2 { font-size:15px; margin:0 0 10px; color:var(--accent); }
.sub { color:var(--muted); font-size:12.5px; margin-bottom:20px; }
.card { background:var(--card); border:1px solid var(--line); border-radius:10px; padding:16px; margin-bottom:16px; }
.grid { display:grid; grid-template-columns:repeat(auto-fit,minmax(220px,1fr)); gap:12px; }
.kv { display:flex; flex-direction:column; gap:2px; }
.k { font-size:11px; text-transform:uppercase; letter-spacing:.05em; color:var(--muted); font-weight:700; }
.v { font-family:ui-monospace,SFMono-Regular,Menlo,monospace; font-size:13px; word-break:break-all; }
.pill { display:inline-flex; align-items:center; gap:6px; padding:3px 10px; border-radius:999px; font-size:12px; font-weight:700; }
.pill.ok { background:rgba(34,197,94,.15); color:var(--ok); border:1px solid rgba(34,197,94,.4); }
.pill.err { background:rgba(239,68,68,.15); color:var(--err); border:1px solid rgba(239,68,68,.4); }
.pill.warn { background:rgba(245,158,11,.15); color:var(--warn); border:1px solid rgba(245,158,11,.4); }
.row { display:flex; flex-wrap:wrap; gap:8px; align-items:center; margin-top:12px; }
input,button { font:inherit; }
input { background:#0f172a; border:1px solid var(--line); color:var(--fg); border-radius:8px; padding:8px 10px; min-width:200px; }
button { background:#2563eb; border:none; color:#fff; border-radius:8px; padding:8px 14px; font-weight:600; cursor:pointer; }
button.ghost { background:transparent; border:1px solid var(--line); color:var(--fg); }
button.danger { background:#dc2626; }
button:disabled { opacity:.5; cursor:not-allowed; }
#qr { background:#fff; border-radius:8px; padding:10px; display:inline-block; }
#qr svg { display:block; width:220px; height:220px; }
.pcode { font-family:ui-monospace,monospace; font-size:26px; letter-spacing:.2em; color:var(--accent); font-weight:800; }
table { width:100%; border-collapse:collapse; font-size:12.5px; }
td,th { text-align:left; padding:5px 8px; border-bottom:1px solid var(--line); vertical-align:top; }
th { color:var(--muted); font-size:11px; text-transform:uppercase; }
.mono { font-family:ui-monospace,Menlo,monospace; }
.msg { margin-top:10px; font-size:12.5px; color:var(--muted); min-height:18px; }
.token-row { display:flex; gap:8px; }
label { font-size:12px; color:var(--muted); }
</style>
</head>
<body>
<div class="wrap">
  <h1>WhatsApp Bridge</h1>
  <div class="sub">os-whatsapp-bridge &middot; OPNsense daemon &middot; powered by whatsapp-rust</div>

  <div class="card">
    <h2>Connection</h2>
    <div id="status-pill" class="pill err">checking…</div>
    <div class="grid" style="margin-top:12px" id="status-grid"></div>
  </div>

  <div class="card">
    <h2>Pair a device</h2>
    <div class="grid">
      <div>
        <label>QR code (WhatsApp → Linked devices → Link a device)</label>
        <div class="row"><div id="qr"></div></div>
        <div class="row">
          <button id="btn-qr">Start / refresh QR</button>
          <span id="qr-exp" class="mono"></span>
        </div>
      </div>
      <div>
        <label>…or link with a phone-number code</label>
        <div class="row"><input id="phone" placeholder="+64211234567"></div>
        <div class="row">
          <button id="btn-code">Get pairing code</button>
          <button id="btn-cancel" class="ghost">Cancel</button>
        </div>
        <div class="row"><span id="pcode" class="pcode"></span></div>
        <div class="row">
          <button id="btn-logout" class="danger">Unlink device</button>
        </div>
      </div>
    </div>
  </div>

  <div class="card">
    <h2>Send a test message</h2>
    <div class="row">
      <input id="to" placeholder="+64211234567 or group jid">
      <input id="text" placeholder="Hello from your router" style="flex:1">
      <button id="btn-send">Send</button>
    </div>
  </div>

  <div class="card">
    <h2>Recent messages</h2>
    <table><thead><tr><th>Time</th><th>Chat</th><th>Sender</th><th>Type</th><th>Text</th></tr></thead>
    <tbody id="msgs"><tr><td colspan="5">—</td></tr></tbody></table>
  </div>

  <div class="card">
    <h2>API token</h2>
    <div class="token-row">
      <input id="token" type="password" placeholder="api token (stored locally in your browser)">
      <button id="btn-token" class="ghost">Save</button>
    </div>
    <div class="msg">The token lives in <span class="mono">WHATSAPP_DATA_DIR/api-token</span> on the router. Requests use <span class="mono">Authorization: Bearer &lt;token&gt;</span>.</div>
  </div>

  <div id="note" class="msg"></div>
</div>
<script>
const $ = (id) => document.getElementById(id);
const esc = (s) => (s ?? '').toString().replace(/[&<>"']/g, (c) => ({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
let token = localStorage.getItem('wab_token') || '';
$('token').value = token;

function note(text) { $('note').textContent = text || ''; }
async function api(path, opts = {}) {
  const res = await fetch(path, {
    ...opts,
    headers: { 'Authorization': 'Bearer ' + token, 'Content-Type': 'application/json', ...(opts.headers || {}) },
  });
  const data = await res.json().catch(() => ({ ok: false, error: 'invalid response' }));
  if (!res.ok || data.ok === false) throw new Error(data.error || ('HTTP ' + res.status));
  return data;
}

$('btn-token').onclick = () => { token = $('token').value.trim(); localStorage.setItem('wab_token', token); note('token saved'); refresh(); };

async function refresh() {
  try {
    const s = await api('/api/v1/status');
    const pill = $('status-pill');
    if (s.logged_in && s.connected) { pill.className = 'pill ok'; pill.textContent = 'connected'; }
    else if (s.logged_in) { pill.className = 'pill warn'; pill.textContent = 'reconnecting'; }
    else if (s.pairing && (s.pairing.qr_active || s.pairing.code_active)) { pill.className = 'pill warn'; pill.textContent = 'waiting to pair'; }
    else { pill.className = 'pill err'; pill.textContent = 'not paired'; }
    $('status-grid').innerHTML = [
      ['Phone', s.phone || '—'], ['Device', s.device_name], ['Uptime', Math.round(s.uptime_secs) + 's'],
      ['Version', s.version], ['Stored msgs', s.stored_messages], ['Webhook', s.webhook],
    ].map(([k, v]) => `<div class="kv"><span class="k">${esc(k)}</span><span class="v">${esc(v)}</span></div>`).join('');
    if (s.pairing && s.pairing.qr_active && s.pairing.qr_svg) { $('qr').innerHTML = s.pairing.qr_svg; $('qr-exp').textContent = 'expires in ' + s.pairing.qr_expires_secs + 's'; }
    else if (!(s.pairing && s.pairing.qr_active)) { $('qr').innerHTML = ''; $('qr-exp').textContent = ''; }
    $('pcode').textContent = (s.pairing && s.pairing.code_active) ? s.pairing.pair_code : '';
  } catch (e) { note('status: ' + e.message); }
}

async function loadMsgs() {
  try {
    const d = await api('/api/v1/messages?limit=20');
    $('msgs').innerHTML = d.messages.length
      ? d.messages.map((m) => `<tr><td class="mono">${esc(new Date(m.ts * 1000).toLocaleTimeString())}</td><td class="mono">${esc(m.chat)}</td><td class="mono">${esc(m.sender)}${m.from_me ? ' (me)' : ''}</td><td>${esc(m.kind)}</td><td>${esc(m.text)}</td></tr>`).join('')
      : '<tr><td colspan="5">no messages received yet</td></tr>';
  } catch (_) {}
}

$('btn-qr').onclick = async () => { try { await api('/api/v1/pair/restart', { method: 'POST', body: '{}' }); note('pairing restarted; scan the qr with your phone'); refresh(); } catch (e) { note(e.message); } };
$('btn-code').onclick = async () => { try { const d = await api('/api/v1/pair/code', { method: 'POST', body: JSON.stringify({ phone: $('phone').value }) }); note('enter the code on the phone within 3 minutes'); refresh(); } catch (e) { note('pair code: ' + e.message); } };
$('btn-cancel').onclick = async () => { try { await api('/api/v1/pair/cancel', { method: 'POST', body: '{}' }); note('pairing cancelled'); refresh(); } catch (e) { note(e.message); } };
$('btn-logout').onclick = async () => { if (!confirm('Unlink this device from WhatsApp?')) return; try { await api('/api/v1/logout', { method: 'POST', body: '{}' }); note('device unlinked'); refresh(); } catch (e) { note('logout: ' + e.message); } };
$('btn-send').onclick = async () => { try { const d = await api('/api/v1/send/text', { method: 'POST', body: JSON.stringify({ to: $('to').value, text: $('text').value }) }); note('sent ' + d.message_id); } catch (e) { note('send: ' + e.message); } };

setInterval(refresh, 3000);
setInterval(loadMsgs, 8000);
refresh(); loadMsgs();
</script>
</body>
</html>
"#;
