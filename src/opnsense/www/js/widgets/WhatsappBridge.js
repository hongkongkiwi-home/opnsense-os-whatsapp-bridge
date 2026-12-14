/*
 * OPNsense Dashboard Widget for os-whatsapp-bridge — setup & status only.
 * Deliberately shows no message content; activity is a timestamp only.
 */

const esc = (v) => $('<div>').text(v == null ? '' : String(v)).html();
const relTime = (ts) => {
    const d = Date.now() / 1000 - Number(ts);
    if (d < 90) return 'just now';
    if (d < 3600) return Math.round(d / 60) + ' min ago';
    if (d < 86400) return Math.round(d / 3600) + ' h ago';
    return Math.round(d / 86400) + ' d ago';
};

const injectStyles = () => {
    if (document.getElementById('wb-widget-styles')) return;
    const style = document.createElement('style');
    style.id = 'wb-widget-styles';
    style.textContent = `
        .wb-w-root { container-type: inline-size; min-width: 0; overflow: hidden; padding: 10px 12px 12px; display: flex; flex-direction: column; gap: 10px; font-variant-numeric: tabular-nums; }
        .wb-w-top { display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: 8px; }
        .wb-w-pill { display: inline-flex; align-items: center; gap: 5px; padding: 3px 9px; border-radius: 999px; font-size: 11.5px; font-weight: 600; line-height: 1.3; white-space: nowrap; }
        .wb-w-pill.ok { background: rgba(34, 197, 94, 0.16); color: #22c55e; border: 1px solid rgba(34, 197, 94, 0.38); }
        .wb-w-pill.warn { background: rgba(245, 158, 11, 0.16); color: #f59e0b; border: 1px solid rgba(245, 158, 11, 0.40); }
        .wb-w-pill.err { background: rgba(239, 68, 68, 0.16); color: #ef4444; border: 1px solid rgba(239, 68, 68, 0.40); }
        .wb-w-pill.muted { background: rgba(148, 163, 184, 0.12); color: #9ca3af; border: 1px solid rgba(148, 163, 184, 0.28); }
        .wb-w-dot { width: 7px; height: 7px; border-radius: 50%; flex-shrink: 0; background: currentColor; }
        .wb-w-dot.glow { box-shadow: 0 0 0 3px rgba(34, 197, 94, 0.22); }
        .wb-w-dot.warn.glow { box-shadow: 0 0 0 3px rgba(245, 158, 11, 0.24); }
        .wb-w-meta { display: grid; grid-template-columns: repeat(auto-fit, minmax(110px, 1fr)); gap: 8px; padding-top: 8px; border-top: 1px solid rgba(148, 163, 184, 0.18); }
        .wb-w-meta-item { display: flex; flex-direction: column; gap: 3px; min-width: 0; }
        .wb-w-meta-label { font-size: 10.5px; font-weight: 700; text-transform: uppercase; letter-spacing: 0.05em; opacity: 0.65; }
        .wb-w-meta-val { font-size: 12px; font-weight: 600; line-height: 1.35; overflow-wrap: anywhere; word-break: normal; }
        .wb-w-empty { text-align: center; padding: 14px 10px; opacity: 0.75; font-size: 12.5px; }
    `;
    document.head.appendChild(style);
};

export default class WhatsappBridge extends BaseTableWidget {
    constructor() {
        super();
        this.tickTimeout = 15;
        this._lastData = null;
        this._retryCount = 0;
    }

    getGridOptions() {
        return {
            minW: 4,
            sizeToContent: 300
        };
    }

    getMarkup() {
        injectStyles();
        const $container = $('<div class="wb-w-root" id="whatsappbridge-widget-body"></div>');
        $container.html('<div class="wb-w-empty">Loading...</div>');
        return $container;
    }

    async onWidgetTick() {
        const $root = $('#whatsappbridge-widget-body');
        let data = null;
        try {
            data = await this.ajaxCall('/api/whatsappbridge/service/status');
        } catch (_e) {
            data = null;
        }
        if (!data || !data.ok) {
            if (this._lastData) return;
            if (!this._retryCount) {
                this._retryCount = 1;
                setTimeout(() => { this.onWidgetTick(); }, 800);
                return;
            }
            $root.html(`<div class="wb-w-empty"><span class="wb-w-pill muted"><span class="wb-w-dot"></span>${esc(this.translations.unavailable || 'Unavailable')}</span></div>`);
            return;
        }
        this._retryCount = 0;
        this._lastData = data;

        const sess = data.session || {};
        const pairing = data.pairing || {};
        let cls = 'err';
        let text = this.translations.not_paired || 'Not paired';
        let dot = 'wb-w-dot err glow';
        if (data.ban) {
            cls = 'err';
            text = this.translations.banned || 'Banned';
            dot = 'wb-w-dot err glow';
        } else if (data.client_outdated) {
            cls = 'err';
            text = this.translations.outdated || 'Update required';
            dot = 'wb-w-dot err glow';
        } else if (sess.logged_in && sess.socket_connected) {
            cls = 'ok';
            text = this.translations.connected || 'Connected';
            dot = 'wb-w-dot glow';
        } else if (sess.logged_in) {
            cls = 'warn';
            text = this.translations.reconnecting || 'Reconnecting';
            dot = 'wb-w-dot warn glow';
        } else if (pairing.qr_active || pairing.code_active) {
            cls = 'warn';
            text = this.translations.waiting_pair || 'Waiting to pair';
            dot = 'wb-w-dot warn glow';
        }

        const meta = (label, val) => `
            <div class="wb-w-meta-item">
                <span class="wb-w-meta-label">${esc(label)}</span>
                <span class="wb-w-meta-val">${val}</span>
            </div>`;

        const up = Number(data.uptime_secs || 0);
        const upStr = up >= 3600 ? Math.floor(up / 3600) + ' h' : Math.round(up / 60) + ' min';
        const webhookStr = data.webhook_enabled
            ? (this.translations.webhook_on || 'On')
            : (this.translations.webhook_off || 'Off');
        const lastTs = Number(data.last_message_ts || 0);
        const lastStr = lastTs > 0 ? relTime(lastTs) : '—';
        // When the bridge needs attention (not paired / stopped / reconnecting),
        // the state pill links to the setup page.
        const pill = `<span class="wb-w-pill ${cls}"><span class="${dot}"></span>${esc(text)}</span>`;
        const stateHtml = cls === 'ok'
            ? pill
            : `<a href="/ui/whatsappbridge/index" style="text-decoration:none;" title="${esc(this.translations.needs_setup || 'Needs setup')}">${pill}</a>`;

        $root.html(`
            <div class="wb-w-top">
                ${stateHtml}
                <span class="wb-w-pill ${data.installed ? 'muted' : 'err'}">${data.installed ? 'v' + esc(data.version || '?') : esc(this.translations.not_installed || 'Not installed')}</span>
            </div>
            <div class="wb-w-meta">
                ${meta(this.translations.phone || 'Phone', esc(sess.phone || '—'))}
                ${meta(this.translations.uptime || 'Uptime', esc(upStr))}
                ${meta(this.translations.messages || 'Messages', esc(data.stored_messages != null ? data.stored_messages : '—'))}
                ${meta(this.translations.last_activity || 'Last activity', esc(lastStr))}
                ${meta(this.translations.webhook || 'Webhook', esc(webhookStr))}
            </div>
        `);
    }
}
