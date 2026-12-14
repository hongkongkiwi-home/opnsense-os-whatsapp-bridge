<script>
$(document).ready(function () {
    // ---------- helpers ----------
    function esc(s) {
        return $('<div>').text(s == null ? '' : String(s)).html();
    }
    function showMsg(text, level) {
        $('#wb-action-msg')
            .removeClass('alert-success alert-danger alert-info alert-warning')
            .addClass('alert-' + (level || 'info'))
            .text(text)
            .show();
        clearTimeout(showMsg._t);
        showMsg._t = setTimeout(function () { $('#wb-action-msg').fadeOut(); }, 6000);
    }
    function decodeHtmlEntities(str) {
        var ta = document.createElement('textarea');
        ta.innerHTML = str == null ? '' : String(str);
        return ta.value;
    }

    // ---------- state ----------
    var qrExpiresAt = 0, codeExpiresAt = 0;
    var lastPairing = null;

    function statusPill(s) {
        var sess = s.session || {}, pairing = s.pairing || {};
        if (sess.logged_in && sess.socket_connected) return '<span class="label label-success">Paired &amp; connected</span>';
        if (sess.logged_in) return '<span class="label label-warning">Reconnecting…</span>';
        if (pairing.qr_active) return '<span class="label label-warning">Waiting for QR scan</span>';
        if (pairing.code_active) return '<span class="label label-warning">Waiting for pairing code</span>';
        if (s.service_running) return '<span class="label label-warning">Not paired</span>';
        return '<span class="label label-danger">Service stopped</span>';
    }

    // ---------- status ----------
    function loadStatus() {
        ajaxGet('/api/whatsappbridge/service/status', {}, function (data) {
            if (!data || !data.ok) return;
            var sess = data.session || {}, pairing = data.pairing || {};
            lastPairing = pairing;
            $('#wb-install-warning').toggle(!data.installed);
            $('#wb-status').html(statusPill(data));
            $('#wb-pid').text(data.service_running ? (data.pid || 'running') : '—');
            $('#wb-port').text(data.listen_port || '9510');
            $('#wb-phone').text(sess.phone || '—');
            $('#wb-device').text(data.device_name || '—');
            $('#wb-uptime').text(Math.round((data.uptime_secs || 0) / 60) + ' min');
            $('#wb-stored').text(data.stored_messages != null ? data.stored_messages : '—');
            $('#wb-webhook').text(data.webhook_enabled ? 'enabled' : 'disabled');
            $('#wb-version').text(data.version || '—');
            $('#btn-wb-logout').prop('disabled', !sess.logged_in);
            $('#btn-wb-pair').prop('disabled', !!sess.logged_in);
            $('#btn-wb-pair-code').prop('disabled', !!sess.logged_in);

            $('#wb-pair-error').text(pairing.last_error || '').toggle(!!pairing.last_error);

            // pairing panels
            var showQr = pairing.qr_active && !sess.logged_in;
            $('#wb-qr-panel').toggle(!!showQr);
            $('#wb-code-panel').toggle(!!(pairing.code_active && !sess.logged_in) || !sess.logged_in);
            if (pairing.code_active && !sess.logged_in) {
                $('#wb-pair-code').text(formatCode(pairing.pair_code || ''));
                codeExpiresAt = Date.now() + (pairing.pair_code_expires_secs || 0) * 1000;
            }
            if (showQr) {
                qrExpiresAt = Date.now() + (pairing.qr_expires_secs || 0) * 1000;
            }
            // tick countdowns immediately
            tickCountdowns();
            // faster QR polling while a QR is live
            if (showQr) loadQr();
        });
    }

    function formatCode(code) {
        return (code || '').replace(/(.{4})(?=.)/g, '$1-$2');
    }

    function tickCountdowns() {
        var t = Date.now();
        if (qrExpiresAt > t) {
            $('#wb-qr-exp').text('expires in ' + Math.ceil((qrExpiresAt - t) / 1000) + 's');
        } else if (qrExpiresAt) {
            $('#wb-qr-exp').text('expired — click "New QR"');
        }
        if (codeExpiresAt > t) {
            $('#wb-code-exp').text('valid for ' + Math.ceil((codeExpiresAt - t) / 1000) + 's');
        } else if (codeExpiresAt) {
            $('#wb-code-exp').text('expired — request a new code');
        }
    }
    setInterval(tickCountdowns, 500);

    // ---------- QR ----------
    function loadQr() {
        ajaxGet('/api/whatsappbridge/service/qr', {}, function (data) {
            if (data && data.ok && data.active && data.qr_svg) {
                var svg64 = btoa(unescape(encodeURIComponent(data.qr_svg)));
                $('#wb-qr-box').html('<img src="data:image/svg+xml;base64,' + svg64 + '" style="width:230px;height:230px;display:block;">');
                $('#wb-qr-exp').text('expires in ' + data.expires_secs + 's');
            }
        });
    }

    // ---------- logs ----------
    function loadLogs() {
        var lines = $('#wab-log-lines').val() || 150;
        ajaxGet('/api/whatsappbridge/service/logs?lines=' + encodeURIComponent(lines), {}, function (data) {
            if (data && data.ok) {
                $('#wab-log-output').text(decodeHtmlEntities(data.lines) || '(no log output)');
            }
        });
    }

    // ---------- form binding ----------
    mapDataToFormUI({'frm_general_settings': '/api/whatsappbridge/general/get'}).done(function () {
        formatTokenizersUI();
        $('.selectpicker').selectpicker('refresh');
    });

    loadStatus();
    loadLogs();
    setInterval(loadStatus, 3000);
    // QR refresh cadence: fast while a QR is live (codes rotate every 20-60s)
    setInterval(function () {
        if (qrExpiresAt > Date.now() && lastPairing && lastPairing.qr_active) loadQr();
    }, 3000);

    // ---------- actions ----------
    $('#btn-wab-refresh').click(function () { loadStatus(); });
    $('#btn-wab-start').click(function () {
        ajaxCall('/api/whatsappbridge/service/start', {}, function () { showMsg('Daemon started.', 'success'); loadStatus(); });
    });
    $('#btn-wab-stop').click(function () {
        ajaxCall('/api/whatsappbridge/service/stop', {}, function () { showMsg('Daemon stopped.', 'warning'); loadStatus(); });
    });
    $('#btn-wab-restart').click(function () {
        ajaxCall('/api/whatsappbridge/service/restart', {}, function () { showMsg('Daemon restarted.', 'success'); setTimeout(loadStatus, 1200); });
    });

    $('#btn-wab-save').click(function () {
        saveFormToEndpoint('/api/whatsappbridge/general/set', 'frm_general_settings', function () {
            ajaxCall('/api/whatsappbridge/service/reconfigure', {}, function () {
                showMsg('Settings saved and daemon reconfigured.', 'success');
                loadStatus();
                loadLogs();
            });
        });
    });

    $('#btn-wab-qr').click(function () {
        ajaxCall('/api/whatsappbridge/service/pairRestart', {}, function (data) {
            if (data && data.ok === false) { showMsg(data.error || 'Failed to restart pairing.', 'danger'); return; }
            showMsg('Fresh pairing session requested — scan the QR with your phone.', 'info');
            setTimeout(function () { loadStatus(); loadQr(); }, 1500);
        });
    });

    $('#btn-wab-pair-code').click(function () {
        var phone = $('#wab-phone-input').val();
        if (!phone) { showMsg('Enter your phone number first.', 'warning'); return; }
        ajaxCall('/api/whatsappbridge/service/pairCode', { phone: phone }, function (data) {
            if (data && data.ok === false) { showMsg(data.error || 'Pairing code request failed.', 'danger'); return; }
            if (data && data.code) {
                $('#wb-pair-code').text(formatCode(data.code));
                codeExpiresAt = Date.now() + (data.expires_secs || 180) * 1000;
                $('#wb-code-panel').show();
                showMsg('Enter this code in WhatsApp → Linked devices → Link with phone number.', 'info');
            }
            loadStatus();
        });
    });

    $('#btn-wab-pair-cancel').click(function () {
        ajaxCall('/api/whatsappbridge/service/pairCancel', {}, function () { showMsg('Pairing cancelled.', 'warning'); loadStatus(); });
    });

    $('#btn-wab-logout').click(function () {
        if (!confirm('Unlink this device from WhatsApp? You will need to pair again.')) { return; }
        ajaxCall('/api/whatsappbridge/service/logout', {}, function () { showMsg('Device unlinked.', 'warning'); loadStatus(); loadQr(); });
    });

    $('#btn-wab-token').click(function () {
        ajaxGet('/api/whatsappbridge/service/token', {}, function (data) {
            if (data && data.ok) {
                $('#wab-token').val(data.token || '');
            } else {
                showMsg((data && data.error) || 'Token not found; start the daemon once.', 'danger');
            }
        });
    });

    $('#btn-wab-copy-token').click(function () {
        var val = $('#wab-token').val();
        if (val && navigator.clipboard) {
            navigator.clipboard.writeText(val);
            showMsg('API token copied.', 'info');
        }
    });

    $('#btn-wab-send').click(function () {
        var to = $('#wab-send-to').val();
        var text = $('#wab-send-text').val();
        if (!to || !text) { showMsg('Recipient and message are required.', 'warning'); return; }
        ajaxCall('/api/whatsappbridge/service/sendText', { to: to, text: text }, function (data) {
            if (data && data.ok === false) { showMsg(data.error || 'Send failed.', 'danger'); return; }
            showMsg('Message sent (' + (data && data.message_id ? data.message_id : 'ok') + ').', 'success');
            $('#wab-send-text').val('');
        });
    });

    $('#btn-wab-webhook-test').click(function () {
        ajaxCall('/api/whatsappbridge/service/webhookTest', {}, function (data) {
            showMsg(data && data.ok !== false ? 'Test event dispatched to the webhook URL.' : 'Dispatch failed.', data && data.ok !== false ? 'success' : 'danger');
        });
    });

    $('#btn-wab-logs-refresh').click(loadLogs);
});
</script>

<div id="wab-action-msg" class="alert alert-info" style="display:none; margin:15px 15px 0 15px;"></div>

<div class="content-box" style="padding:15px;">
    <div id="wab-installed-warning" class="alert alert-danger" style="display:none;">
        <strong>{{ lang._('whatsappbridge-daemon is not installed.') }}</strong>
        {{ lang._('Deploy it with scripts/deploy.sh or install the release package.') }}
    </div>

    <div style="display:flex; flex-wrap:wrap; justify-content:space-between; align-items:center; gap:8px; margin-bottom:14px;">
        <div style="display:flex; flex-wrap:wrap; gap:6px;">
            <button id="btn-wab-start" class="btn btn-success btn-sm"><i class="fa fa-play"></i> {{ lang._('Start') }}</button>
            <button id="btn-wab-restart" class="btn btn-warning btn-sm"><i class="fa fa-refresh"></i> {{ lang._('Restart') }}</button>
            <button id="btn-wab-stop" class="btn btn-danger btn-sm"><i class="fa fa-stop"></i> {{ lang._('Stop') }}</button>
        </div>
        <button id="btn-wab-refresh" class="btn btn-default btn-sm"><i class="fa fa-sync"></i> {{ lang._('Refresh') }}</button>
    </div>

    <div class="row" style="margin-bottom:4px;">
        <div class="col-md-6">
            <table class="table table-condensed table-striped">
                <tbody>
                    <tr><td style="width:35%"><strong>{{ lang._('Daemon status') }}</strong></td><td id="wab-daemon-status">-</td></tr>
                    <tr><td><strong>{{ lang._('Linked phone') }}</strong></td><td id="wab-phone" style="word-break:break-all;">-</td></tr>
                    <tr><td><strong>{{ lang._('Device name') }}</strong></td><td id="wab-device">-</td></tr>
                    <tr><td><strong>{{ lang._('API port') }}</strong></td><td id="wab-port">-</td></tr>
                </tbody>
            </table>
        </div>
        <div class="col-md-6">
            <table class="table table-condensed table-striped">
                <tbody>
                    <tr><td style="width:35%"><strong>{{ lang._('Stored messages') }}</strong></td><td id="wab-stored">-</td></tr>
                    <tr><td><strong>{{ lang._('Webhook') }}</strong></td><td id="wab-webhook">-</td></tr>
                    <tr><td><strong>{{ lang._('Uptime') }}</strong></td><td id="wab-uptime">-</td></tr>
                    <tr><td><strong>{{ lang._('Daemon version') }}</strong></td><td id="wab-version">-</td></tr>
                </tbody>
            </table>
        </div>
    </div>

    <hr />
    <h4>{{ lang._('Pair a device') }} <small class="text-muted" style="font-weight:400;">{{ lang._('(WhatsApp → Linked devices)') }}</small></h4>
    <div id="wab-pair-error" class="alert alert-danger" style="display:none;"></div>
    <div class="row">
        <div class="col-md-6" id="wab-qr-panel">
            <p class="help-block" style="margin-bottom:8px;">
                <strong>1.</strong> {{ lang._('Generate the QR.') }}
                <strong>2.</strong> {{ lang._('On the phone: WhatsApp → Settings → Linked devices → Link a device.') }}
                <strong>3.</strong> {{ lang._('Scan. Codes rotate automatically.') }}
            </p>
            <div id="wab-qr-box" style="background:#fff; padding:12px; border-radius:12px; display:inline-block; box-shadow:0 6px 18px rgba(0,0,0,.25);">
                <div class="text-muted">{{ lang._('No QR yet — click "New QR".') }}</div>
            </div>
            <div style="margin-top:8px;">
                <button id="btn-wab-qr" class="btn btn-primary btn-sm"><i class="fa fa-qrcode"></i> {{ lang._('New QR') }}</button>
                <span id="wab-qr-exp" class="text-muted" style="margin-left:8px;"></span>
            </div>
        </div>
        <div class="col-md-6" id="wab-code-panel">
            <p class="help-block" style="margin-bottom:8px;">
                {{ lang._('No camera? Link with your phone number:') }} {{ lang._('WhatsApp → Linked devices → Link with phone number.') }}
            </p>
            <div class="input-group" style="max-width:360px;">
                <input id="wab-phone-input" type="text" class="form-control" placeholder="+64211234567" />
                <span class="input-group-btn">
                    <button id="btn-wab-pair-code" class="btn btn-primary">{{ lang._('Get code') }}</button>
                    <button id="btn-wab-pair-cancel" class="btn btn-default">{{ lang._('Cancel') }}</button>
                </span>
            </div>
            <div id="wab-pair-code" style="font-size:32px; letter-spacing:5px; font-weight:bold; margin-top:14px; font-family:ui-monospace,SFMono-Regular,Menlo,monospace; color:#2563eb; cursor:pointer;" title="{{ lang._('Click to copy') }}"></div>
            <div id="wab-code-exp" class="text-muted" style="margin-top:4px;"></div>
            <div style="margin-top:16px;">
                <button id="btn-wab-logout" class="btn btn-danger btn-sm" disabled><i class="fa fa-unlink"></i> {{ lang._('Unlink device') }}</button>
            </div>
        </div>
    </div>

    <script>
    $(document).ready(function () {
        $('#wab-pair-code').click(function () {
            var t = $(this).text().replace(/-/g, '');
            if (t && navigator.clipboard) {
                navigator.clipboard.writeText(t);
                $('#wab-action-msg').removeClass('alert-info').addClass('alert-success').text('Pairing code copied.').show();
            }
        });
    });
    </script>

    <hr />
    <h4>{{ lang._('API token & test send') }}</h4>
    <div class="row">
        <div class="col-md-6">
            <p class="text-muted">{{ lang._('Bearer token for the REST API on http://&lt;router-ip&gt;:&lt;port&gt;/api/v1/... (full reference in the repo README).') }}</p>
            <div class="input-group" style="max-width:460px;">
                <input id="wab-token" type="text" class="form-control" readonly placeholder="••••••••" style="font-family:ui-monospace,SFMono-Regular,Menlo,monospace;" />
                <span class="input-group-btn">
                    <button id="btn-wab-token" class="btn btn-default">{{ lang._('Show') }}</button>
                    <button id="btn-wab-copy-token" class="btn btn-default" title="{{ lang._('Copy') }}"><i class="fa fa-copy"></i></button>
                </span>
            </div>
        </div>
        <div class="col-md-6">
            <div class="input-group" style="max-width:460px;">
                <input id="wab-send-to" type="text" class="form-control" placeholder="+64211234567 or 123456789@g.us" />
            </div>
            <div class="input-group" style="max-width:460px; margin-top:6px;">
                <input id="wab-send-text" type="text" class="form-control" placeholder="{{ lang._('Test message from your router') }}" />
                <span class="input-group-btn">
                    <button id="btn-wab-send" class="btn btn-primary">{{ lang._('Send') }}</button>
                </span>
            </div>
            <div style="margin-top:6px;">
                <button id="btn-wab-webhook-test" class="btn btn-default btn-sm">{{ lang._('Test webhook') }}</button>
            </div>
        </div>
    </div>
</div>

<div class="content-box" style="padding:15px; margin-top:15px;">
    <ul class="nav nav-tabs" role="tablist">
        <li class="active"><a id="tab-settings-link" href="#wab-settings" role="tab" data-toggle="tab">{{ lang._('Settings') }}</a></li>
        <li><a id="tab-logs-link" href="#wab-logs" role="tab" data-toggle="tab">{{ lang._('Logs') }}</a></li>
    </ul>
    <div class="tab-content tab-content">
        <div id="wab-settings" class="tab-pane fade in active" style="padding:15px 0 0 0;">
            {{ partial("layout_partials/base_form",['fields':generalForm,'id':'frm_general_settings']) }}
            <div style="margin-top:12px; padding-top:10px; border-top:1px solid rgba(148,163,184,0.2);">
                <button id="btn-wab-save" class="btn btn-primary"><i class="fa fa-save"></i> {{ lang._('Save & Apply') }}</button>
            </div>
        </div>
        <div id="wab-logs" class="tab-pane fade" style="padding:15px 0 0 0;">
            <div style="display:flex; flex-wrap:wrap; gap:8px; align-items:center; margin-bottom:12px;">
                <select id="wab-log-lines" class="form-control" style="width:auto;">
                    <option value="100">100 {{ lang._('lines') }}</option>
                    <option value="250">250 {{ lang._('lines') }}</option>
                    <option value="500">500 {{ lang._('lines') }}</option>
                </select>
                <button id="btn-wab-logs-refresh" class="btn btn-default"><i class="fa fa-refresh"></i> {{ lang._('Refresh') }}</button>
            </div>
            <pre id="wab-log-output" style="background:rgba(15,23,42,0.72); color:#e2e8f0; border:1px solid rgba(148,163,184,0.24); border-radius:6px; padding:12px; max-height:460px; overflow:auto; font-family:ui-monospace,SFMono-Regular,Menlo,monospace; font-size:12px; white-space:pre-wrap; word-break:break-word;">{{ lang._('Loading...') }}</pre>
        </div>
    </div>
</div>
