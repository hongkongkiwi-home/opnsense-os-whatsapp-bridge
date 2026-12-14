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
        .wb-w-pill { display: inline-flex; align-items: center; gap: 5px; padding: 3px 9px; border-radius: 999px; font-size: 13px; font-weight: 600; line-height: 1.35; overflow-wrap: anywhere; }
        .wb-w-pill.ok { background: rgba(34, 197, 94, 0.16); color: inherit; border: 1px solid rgba(34, 197, 94, 0.38); }
        .wb-w-pill.warn { background: rgba(245, 158, 11, 0.16); color: inherit; border: 1px solid rgba(245, 158, 11, 0.40); }
        .wb-w-pill.err { background: rgba(239, 68, 68, 0.16); color: inherit; border: 1px solid rgba(239, 68, 68, 0.40); }
        .wb-w-pill.muted { background: rgba(148, 163, 184, 0.12); color: inherit; border: 1px solid rgba(148, 163, 184, 0.28); }
        .wb-w-dot { width: 7px; height: 7px; border-radius: 50%; flex-shrink: 0; background: currentColor; }
        .wb-w-pill.ok .wb-w-dot { background: #15945a; }
        .wb-w-pill.warn .wb-w-dot { background: #db8c0b; }
        .wb-w-pill.err .wb-w-dot { background: #d64545; }
        .wb-w-meta { display: grid; grid-template-columns: repeat(auto-fit, minmax(110px, 1fr)); gap: 8px; padding-top: 8px; border-top: 1px solid rgba(148, 163, 184, 0.18); }
        .wb-w-meta-item { display: flex; flex-direction: column; gap: 3px; min-width: 0; }
        .wb-w-meta-label { font-size: 12px; line-height: 1.4; }
        .wb-w-meta-val { font-size: 14px; font-weight: 600; line-height: 1.35; overflow-wrap: anywhere; word-break: normal; }
        .wb-w-empty { text-align: center; padding: 14px 10px; opacity: 0.75; font-size: 12.5px; }
    `;
    document.head.appendChild(style);
};

export default class WhatsappBridge extends BaseTableWidget {
    constructor() {
        super();
        this.tickTimeout = 15;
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
            // Replace stale status after one quick retry.
            if (!this._retryCount) {
                this._retryCount = 1;
                setTimeout(() => { this.onWidgetTick(); }, 800);
                return;
            }
            $root.html(`<div class="wb-w-empty"><a href="/ui/whatsappbridge/index" class="wb-w-pill warn"><span class="wb-w-dot"></span>${esc(this.translations.unavailable || 'Unavailable')}</a></div>`);
            return;
        }
        this._retryCount = 0;

        const sess = data.session || {};
        const pairing = data.pairing || {};
        let cls = 'err';
        let text = this.translations.not_paired || 'Not paired';
        if (data.installed === false) {
            text = this.translations.not_installed || 'Not installed';
        } else if (!data.session) {
            cls = 'warn';
            text = data.service_running ? this.translations.unavailable || 'Unavailable' : this.translations.stopped || 'Stopped';
        } else if (data.ban) {
            cls = 'err';
            text = this.translations.banned || 'Banned';
        } else if (data.client_outdated) {
            cls = 'err';
            text = this.translations.outdated || 'Update required';
        } else if (sess.logged_in && sess.socket_connected) {
            cls = 'ok';
            text = this.translations.connected || 'Connected';
        } else if (sess.logged_in) {
            cls = 'warn';
            text = this.translations.reconnecting || 'Reconnecting';
        } else if (pairing.qr_active || pairing.code_active) {
            cls = 'warn';
            text = this.translations.waiting_pair || 'Waiting to pair';
        }

        const meta = (label, val) => `
            <div class="wb-w-meta-item">
                <span class="wb-w-meta-label">${esc(label)}</span>
                <span class="wb-w-meta-val">${val}</span>
            </div>`;

        const up = Number(data.uptime_secs || 0);
        const upStr = data.uptime_secs == null ? '—' : up >= 3600 ? Math.floor(up / 3600) + ' h' : Math.round(up / 60) + ' min';
        const webhookStr = data.webhook_enabled == null ? '—' : data.webhook_enabled
            ? (this.translations.webhook_on || 'On')
            : (this.translations.webhook_off || 'Off');
        const lastTs = Number(data.last_message_ts || 0);
        const lastStr = lastTs > 0 ? relTime(lastTs) : '—';
        $root.html(`
            <div class="wb-w-top">
                <a href="/ui/whatsappbridge/index" class="wb-w-pill ${cls}"><span class="wb-w-dot"></span>${esc(text)}</a>
                ${data.version ? `<span class="wb-w-pill muted">v${esc(data.version)}</span>` : ''}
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
