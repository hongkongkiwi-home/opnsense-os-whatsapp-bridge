<script>
$(document).ready(function () {
    function esc(s) {
        return $('<div>').text(s == null ? '' : String(s)).html();
    }

    function showMsg(text, level) {
        $('#wb-action-msg')
            .removeClass('alert-success alert-danger alert-info alert-warning')
            .addClass('alert-' + (level || 'info'))
            .text(text)
            .show();
    }

    function statusPill(data) {
        const sess = data.session || {};
        const pairing = data.pairing || {};
        if (sess.logged_in && sess.socket_connected) return '<span class="label label-success">Connected</span>';
        if (sess.logged_in) return '<span class="label label-warning">Reconnecting…</span>';
        if (pairing.qr_active || pairing.code_active) return '<span class="label label-warning">Waiting to pair</span>';
        if (data.service_running) return '<span class="label label-warning">Not paired</span>';
        return '<span class="label label-danger">Stopped</span>';
    }

    function loadStatus() {
        ajaxGet('/api/whatsappbridge/service/status', {}, function (data) {
            if (!data || !data.ok) return;
            const sess = data.session || {};
            const pairing = data.pairing || {};
            $('#wb-install-warning').toggle(!data.installed);
            $('#wb-not-enabled-warning').toggle(data.status === 'stopped' && !data.service_running);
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
            $('#btn-wb-pair').prop('disabled', sess.logged_in);
            $('#btn-wb-code').prop('disabled', sess.logged_in);
            $('#wb-pair-error').text(pairing.last_error || '');
            if (pairing.qr_active) {
                $('#wb-qr-exp').text('expires in ' + pairing.qr_expires_secs + 's');
            } else {
                $('#wb-qr-exp').text('');
                $('#wb-qr-box').attr('src', '').hide();
            }
            if (pairing.code_active) {
                $('#wb-pair-code').text(pairing.pair_code || '').show();
                $('#wb-pair-code-exp').text('expires in ' + pairing.pair_code_expires_secs + 's');
            } else {
                $('#wb-pair-code').hide();
                $('#wb-pair-code-exp').text('');
            }
        });
    }

    function loadQr() {
        ajaxGet('/api/whatsappbridge/service/qr', {}, function (data) {
            if (data && data.ok && data.active) {
                $('#wb-qr-box')
                    .attr('src', 'data:image/svg+xml;base64,' + btoa(unescape(encodeURIComponent(data.qr_svg))))
                    .show();
                $('#wb-qr-exp').text('expires in ' + data.expires_secs + 's');
            } else {
                $('#wb-qr-box').hide();
            }
        });
    }

    function loadLogs() {
        ajaxGet('/api/whatsappbridge/service/logs?lines=200', {}, function (data) {
            if (data && data.ok) {
                $('#wb-log-output').text(data.lines || '(no log output)');
            }
        });
    }

    mapDataToFormUI({ frm_general_settings: '/api/whatsappbridge/general/get' }).done(function () {
        formatTokenizersUI();
        $('.selectpicker').selectpicker('refresh');
    });

    loadStatus();
    loadQr();
    loadLogs();
    setInterval(loadStatus, 5000);
    setInterval(loadQr, 15000);

    $('#btn-wb-refresh').click(function () { loadStatus(); loadQr(); });
    $('#btn-wb-logs-refresh').click(loadLogs);

    $('#btn-wb-start').click(function () {
        ajaxCall('/api/whatsappbridge/service/start', {}, function () {
            showMsg('Service started.', 'success');
            setTimeout(loadStatus, 1500);
        });
    });
    $('#btn-wb-stop').click(function () {
        ajaxCall('/api/whatsappbridge/service/stop', {}, function () {
            showMsg('Service stopped.', 'warning');
            setTimeout(loadStatus, 1500);
        });
    });
    $('#btn-wb-restart').click(function () {
        ajaxCall('/api/whatsappbridge/service/restart', {}, function () {
            showMsg('Service restarted.', 'success');
            setTimeout(loadStatus, 1500);
        });
    });

    $('#btn-wb-save').click(function () {
        saveFormToEndpoint('/api/whatsappbridge/general/set', 'frm_general_settings', function () {
            ajaxCall('/api/whatsappbridge/service/reconfigure', {}, function () {
                showMsg('Settings saved and services reloaded.', 'success');
                setTimeout(function () { loadStatus(); loadLogs(); }, 1500);
            });
        });
    });

    $('#btn-wb-pair').click(function () {
        ajaxCall('/api/whatsappbridge/service/pairRestart', {}, function () {
            showMsg('Pairing session restarted. Scan the QR below with your phone.', 'info');
            setTimeout(function () { loadStatus(); loadQr(); }, 1500);
        });
    });

    $('#btn-wb-pair-code').click(function () {
        const phone = $('#wb-phone-number').val().trim();
        if (!phone) {
            showMsg('Enter your phone number first.', 'warning');
            return;
        }
        ajaxCall('/api/whatsappbridge/service/pairCode', { phone: phone }, function (data) {
            if (data && data.ok) {
                showMsg('Enter this code on your phone (WhatsApp → Linked devices → Link with phone number): ' + data.code, 'success');
                loadStatus();
            } else {
                showMsg('Pairing code request failed: ' + ((data && data.error) || 'unknown error'), 'danger');
            }
        });
    });

    $('#btn-wb-pair-cancel').click(function () {
        ajaxCall('/api/whatsappbridge/service/pairCancel', {}, function () {
            showMsg('Pairing cancelled.', 'warning');
            loadStatus();
        });
    });

    $('#btn-wb-logout').click(function () {
        if (!confirm('Unlink this device from WhatsApp? You will need to pair again to use the bridge.')) return;
        ajaxCall('/api/whatsappbridge/service/logout', {}, function () {
            showMsg('Device unlinked. Start a fresh pairing when ready.', 'warning');
            loadStatus();
            loadQr();
        });
    });

    $('#btn-wb-send').click(function () {
        const to = $('#wb-send-to').val().trim();
        const text = $('#wb-send-text').val();
        if (!to || !text) {
            showMsg('Recipient and message are required.', 'warning');
            return;
        }
        ajaxCall('/api/whatsappbridge/service/sendText', { to: to, text: text }, function (data) {
            if (data && data.ok) {
                showMsg('Message sent (id ' + data.message_id + ').', 'success');
                $('#wb-send-text').val('');
            } else {
                showMsg('Send failed: ' + ((data && data.error) || 'unknown error'), 'danger');
            }
        });
    });

    $('#btn-wb-webhook-test').click(function () {
        ajaxCall('/api/whatsappbridge/service/webhookTest', {}, function (data) {
            showMsg(data && data.ok ? 'Webhook test event dispatched.' : 'Webhook test failed (check the daemon log).', data && data.ok ? 'success' : 'danger');
        });
    });

    $('#btn-wb-token-reveal').click(function () {
        ajaxGet('/api/whatsappbridge/service/token', {}, function (data) {
            if (data && data.ok) {
                $('#wb-token').val(data.token).show();
                $('#btn-wb-token-copy').show();
            } else {
                showMsg('Token not generated yet — start the service first.', 'warning');
            }
        });
    });

    $('#btn-wb-token-copy').click(function () {
        const val = $('#wb-token').val();
        if (val && navigator.clipboard) {
            navigator.clipboard.writeText(val);
            showMsg('API token copied to clipboard.', 'info');
        }
    });
});
</script>

<ul class="nav nav-tabs" role="tablist">
    <li class="active"><a id="wb-tab-overview" href="#overview" role="tab" data-toggle="tab">{{ lang._('Overview') }}</a></li>
    <li><a id="wb-tab-settings" href="#settings" role="tab" data-toggle="tab">{{ lang._('Settings') }}</a></li>
    <li><a id="wb-tab-logs" href="#logs" role="tab" data-toggle="tab">{{ lang._('Logs') }}</a></li>
</ul>

<div class="tab-content content-box tab-content">
    <div id="wb-action-msg" class="alert alert-info" style="display:none; margin:15px 15px 0 15px;"></div>

    <div id="overview" class="tab-pane fade in active" style="padding:15px;">
        <div id="wb-install-warning" class="alert alert-warning" style="display:none;">
            <strong>{{ lang._('whatsappbridge-daemon is not installed.') }}</strong>
            {{ lang._('Install the daemon binary at /usr/local/bin/whatsappbridge-daemon (see the repository README).') }}
        </div>

        <div style="display:flex; flex-wrap:wrap; justify-content:space-between; align-items:center; gap:8px; margin-bottom:14px;">
            <div style="display:flex; flex-wrap:wrap; gap:6px;">
                <button id="btn-wb-start" class="btn btn-success btn-sm"><i class="fa fa-play"></i> {{ lang._('Start') }}</button>
                <button id="btn-wb-restart" class="btn btn-warning btn-sm"><i class="fa fa-refresh"></i> {{ lang._('Restart') }}</button>
                <button id="btn-wb-stop" class="btn btn-danger btn-sm"><i class="fa fa-stop"></i> {{ lang._('Stop') }}</button>
            </div>
            <button id="btn-wb-refresh" class="btn btn-default btn-sm"><i class="fa fa-sync"></i> {{ lang._('Refresh') }}</button>
        </div>

        <div class="table-responsive" style="overflow-x:auto; max-width:100%;">
            <table class="table table-condensed table-striped">
                <tbody>
                    <tr><td style="width:28%; min-width:160px;"><strong>{{ lang._('Session') }}</strong></td><td id="wb-status">-</td></tr>
                    <tr><td><strong>{{ lang._('Daemon PID') }}</strong></td><td id="wb-pid">-</td></tr>
                    <tr><td><strong>{{ lang._('API Port') }}</strong></td><td id="wb-port">-</td></tr>
                    <tr><td><strong>{{ lang._('Linked Phone') }}</strong></td><td id="wb-phone" style="word-break:break-word;">-</td></tr>
                    <tr><td><strong>{{ lang._('Device Name') }}</strong></td><td id="wb-device">-</td></tr>
                    <tr><td><strong>{{ lang._('Uptime') }}</strong></td><td id="wb-uptime">-</td></tr>
                    <tr><td><strong>{{ lang._('Stored Messages') }}</strong></td><td id="wb-stored">-</td></tr>
                    <tr><td><strong>{{ lang._('Webhook') }}</strong></td><td id="wb-webhook">-</td></tr>
                    <tr><td><strong>{{ lang._('Daemon Version') }}</strong></td><td id="wb-version">-</td></tr>
                </tbody>
            </table>
        </div>

        <h4>{{ lang._('Pair a device') }}</h4>
        <p class="help-block">{{ lang._('Open WhatsApp on the phone → Settings → Linked devices → Link a device, then scan this QR. A pairing code can be used instead on devices without a camera.') }}</p>
        <div id="wb-pair-error" class="text-danger" style="margin-bottom:8px;"></div>
        <div style="display:flex; flex-wrap:wrap; gap:24px; align-items:flex-start;">
            <div style="text-align:center;">
                <img id="wb-qr-box" alt="WhatsApp pairing QR" style="width:230px; height:230px; background:#fff; border-radius:8px; padding:8px; border:1px solid #ccc; display:none;" />
                <div id="wb-qr-exp" class="text-muted" style="margin-top:4px;"></div>
                <button id="btn-wb-pair" class="btn btn-primary btn-sm" style="margin-top:8px;"><i class="fa fa-qrcode"></i> {{ lang._('New QR') }}</button>
            </div>
            <div>
                <div class="input-group" style="max-width:340px;">
                    <input id="wb-phone-number" type="text" class="form-control" placeholder="+64211234567" />
                    <span class="input-group-btn">
                        <button id="btn-wb-pair-code" class="btn btn-primary">{{ lang._('Pairing code') }}</button>
                    </span>
                </div>
                <div id="wb-pair-code" style="display:none; font-family:ui-monospace,SFMono-Regular,Menlo,monospace; font-size:28px; letter-spacing:0.3em; font-weight:700; margin-top:12px;"></div>
                <div id="wb-pair-code-exp" class="text-muted"></div>
                <div style="margin-top:12px; display:flex; gap:6px;">
                    <button id="btn-wb-pair-cancel" class="btn btn-default btn-sm">{{ lang._('Cancel pairing') }}</button>
                    <button id="btn-wb-logout" class="btn btn-danger btn-sm">{{ lang._('Unlink device') }}</button>
                </div>
            </div>
        </div>

        <h4 style="margin-top:28px;">{{ lang._('Send a test message') }}</h4>
        <div class="input-group" style="max-width:640px;">
            <span class="input-group-addon">To</span>
            <input id="wb-send-to" type="text" class="form-control" placeholder="+64211234567 or 123456789@g.us" />
        </div>
        <div class="input-group" style="max-width:640px; margin-top:8px;">
            <span class="input-group-addon">Text</span>
            <input id="wb-send-text" type="text" class="form-control" placeholder="{{ lang._('Hello from your router!') }}" />
            <span class="input-group-btn">
                <button id="btn-wb-send" class="btn btn-primary"><i class="fa fa-paper-plane"></i> {{ lang._('Send') }}</button>
            </span>
        </div>

        <h4 style="margin-top:28px;">{{ lang._('API access') }}</h4>
        <p class="help-block">
            {{ lang._('Point automations at http://<router>:<port>/api/v1/… with header Authorization: Bearer <token>. Endpoints: status, qr, pair/code, send/text, send/media, messages, events (SSE), webhook/test. Full reference in the repository README.') }}
        </p>
        <div class="input-group" style="max-width:640px;">
            <input id="wb-token" type="text" readonly class="form-control" style="display:none; font-family:ui-monospace,SFMono-Regular,Menlo,monospace;" />
            <span class="input-group-btn">
                <button id="btn-wb-token-reveal" class="btn btn-default"><i class="fa fa-eye"></i> {{ lang._('Reveal token') }}</button>
                <button id="btn-wb-token-copy" class="btn btn-default" style="display:none;"><i class="fa fa-copy"></i> {{ lang._('Copy') }}</button>
                <button id="btn-wb-webhook-test" class="btn btn-default" title="{{ lang._('POST a test event to the configured webhook URL') }}"><i class="fa fa-bell"></i> {{ lang._('Webhook test') }}</button>
            </span>
        </div>
    </div>

    <div id="settings" class="tab-pane fade" style="padding:15px;">
        {{ partial("layout_partials/base_form", ['fields': generalForm, 'id': 'frm_general_settings']) }}
        <div style="margin-top:12px; padding-top:10px; border-top:1px solid rgba(148,163,184,0.2);">
            <button id="btn-wb-save" class="btn btn-primary"><i class="fa fa-save"></i> {{ lang._('Save & Apply') }}</button>
        </div>
    </div>

    <div id="logs" class="tab-pane fade" style="padding:15px;">
        <div style="margin-bottom:12px;">
            <button id="btn-wb-logs-refresh" class="btn btn-default"><i class="fa fa-refresh"></i> {{ lang._('Refresh') }}</button>
        </div>
        <pre id="wb-log-output" style="background:rgba(15,23,42,0.72); color:#e2e8f0; border:1px solid rgba(148,163,184,0.24); border-radius:6px; padding:12px; max-height:460px; overflow:auto; font-family:ui-monospace,SFMono-Regular,Menlo,monospace; font-size:12px; white-space:pre-wrap; word-break:break-word;">{{ lang._('Loading...') }}</pre>
    </div>
</div>
