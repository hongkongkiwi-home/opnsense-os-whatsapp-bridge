<style>
#wab-bridge {
    --line: rgba(128, 138, 150, .32);
    container-type: inline-size;
    font-variant-numeric: tabular-nums;
    overflow-wrap: anywhere;
}
#wab-bridge .bridge-row { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }
#wab-bridge .bridge-head { justify-content: space-between; padding: 16px 18px; gap: 12px; }
#wab-bridge h3, #wab-bridge h4 { margin: 0; line-height: 1.4; font-family: inherit; font-weight: 600; }
#wab-bridge h3 { font-size: 19px; }
#wab-bridge h4 { font-size: 16px; margin-bottom: 12px; }
#wab-bridge .bridge-brand { color: #148454; font-size: 24px; }
#wab-bridge .bridge-status {
    display: inline-flex; gap: 7px; align-items: center; border: 1px solid var(--line);
    padding: 4px 10px; border-radius: 16px; font-size: 13px; font-weight: 600;
}
#wab-bridge .bridge-status::before {
    content: ""; width: 9px; height: 9px; border-radius: 50%; background: var(--indicator, #8594a4);
}
#wab-bridge [data-tone="ok"] { --indicator: #15945a; background: rgba(22, 163, 95, .09); }
#wab-bridge [data-tone="warn"] { --indicator: #db8c0b; background: rgba(219, 140, 11, .09); }
#wab-bridge [data-tone="error"] { --indicator: #d64545; background: rgba(214, 69, 69, .09); }
#wab-bridge .nav-tabs { padding-left: 12px; display: flex; flex-wrap: wrap; }
#wab-bridge .nav-tabs > li > a { padding: 10px 14px; }
#wab-bridge .nav-tabs .active > a { font-weight: 600; box-shadow: inset 0 3px #d34b16; }
#wab-bridge .tab-pane { padding: 20px; }
#wab-bridge .bridge-grid { display: grid; grid-template-columns: minmax(0, 3fr) minmax(0, 2fr); gap: 24px; }
#wab-bridge .bridge-side { border-left: 1px solid var(--line); padding-left: 24px; }
#wab-bridge .bridge-fields { display: grid; gap: 14px; min-width: 0; }
#wab-bridge .bridge-fields .form-control { width: 100%; min-width: 0; max-width: none; }
#wab-bridge .bridge-fields label { display: block; margin: 0 0 5px; }
#wab-bridge .bridge-hint { font-size: 13px; line-height: 1.5; margin: 5px 0 0; }
#wab-bridge .bridge-steps { padding-left: 20px; line-height: 1.55; margin-bottom: 16px; }
#wab-bridge .bridge-steps li + li { margin-top: 6px; }
#wab-bridge .bridge-qr { display: grid; grid-template-columns: 248px minmax(0, 1fr); align-items: center; gap: 24px; }
#wab-bridge .bridge-frame {
    aspect-ratio: 1; width: 100%; max-width: 248px; background: #fff; color: #485361;
    border: 1px solid #cbd1d7; border-radius: 6px; display: grid; place-items: center;
    padding: 8px; margin: auto; text-align: center;
}
#wab-bridge .bridge-frame img { display: block; width: 100%; height: auto; }
#wab-bridge .bridge-frame i { display: block; font-size: 52px; margin-bottom: 14px; }
#wab-bridge .bridge-meta {
    display: grid; grid-template-columns: repeat(auto-fit, minmax(min(130px, 100%), 1fr)); gap: 14px;
    border-top: 1px solid var(--line); padding: 14px 0 0; margin: 20px 0 0;
}
#wab-bridge .bridge-meta dt { font-size: 13px; font-weight: 400; margin-bottom: 3px; }
#wab-bridge .bridge-meta dd { font-size: 15px; font-weight: 600; margin: 0; }
#wab-bridge .bridge-list { display: grid; grid-template-columns: auto minmax(0, 1fr); gap: 9px 14px; }
#wab-bridge .bridge-list dd { margin: 0; }
#wab-bridge .bridge-rule { border-top: 1px solid var(--line); padding-top: 16px; margin-top: 16px; }
#wab-bridge .bridge-side .bridge-hint { margin-bottom: 12px; }
#wab-bridge .bridge-log {
    margin: 14px 0 0; max-height: 55vh; overflow: auto; white-space: pre-wrap;
    background: #18212c; color: #f0f4f8; border: 0; padding: 14px; font-size: 13px;
}
#wab-bridge .alert {
    background: rgba(90, 140, 190, .10); color: inherit; padding: 10px 14px;
    border: 1px solid var(--line); border-left: 4px solid #4988c6;
}
#wab-bridge .alert-success { background: rgba(22, 163, 95, .09); border-left-color: #15945a; }
#wab-bridge .alert-warning { background: rgba(219, 140, 11, .10); border-left-color: #db8c0b; }
#wab-bridge .alert-danger { background: rgba(214, 69, 69, .10); border-left-color: #d64545; }
#wab-bridge .bridge-feedback { margin: 14px 18px 0; }
#wab-bridge .bridge-feedback:empty { display: none; }
#wab-bridge .btn { white-space: normal; min-height: 32px; }
#wab-bridge :focus-visible { outline: 2px solid currentColor; outline-offset: 2px; }
#wab-bridge .bootstrap-select, #wab-bridge .form-control { max-width: 100%; }
#wab-bridge .bridge-code { font: bold 24px monospace; letter-spacing: 2px; }
#wab-bridge .bridge-token { font-family: monospace; }
#wab-bridge .bridge-group { display: flex; gap: 6px; align-items: center; }
#wab-bridge .bridge-group .form-control { flex: 1; min-width: 0; }
#wab-bridge .bridge-group .btn { flex: none; }
@container (max-width: 670px) {
    #wab-bridge .bridge-grid, #wab-bridge .bridge-qr { grid-template-columns: minmax(0, 1fr); gap: 16px; }
    #wab-bridge .bridge-side { border: 0; padding: 16px 0 0; border-top: 1px solid var(--line); }
    #wab-bridge .tab-pane, #wab-bridge .bridge-head { padding: 14px; }
    #wab-bridge .nav-tabs { padding-left: 4px; }
    #wab-bridge .nav-tabs > li > a { padding: 10px 7px; font-size: 13px; }
    #wab-bridge #frm_general_settings tr, #wab-bridge #frm_general_settings td { display: block; white-space: normal; }
    #wab-bridge #frm_general_settings td + td { border: 0; }
    #wab-bridge #frm_general_settings colgroup { display: none; }
    #wab-bridge #frm_general_settings .form-control { width: 100%; }
}
</style>

<script>
$(function () {
    const api = '/api/whatsappbridge/service/';
    const $root = $('#wab-bridge');
    const $tabs = $root.find('[role="tab"]');
    const $token = $('#wab-token');
    let settings = null;
    let status = null;
    let statusRequest = 0, checking = false;
    let tokenRequest = 0;
    let logRequest = 0, loadingLogs = false;
    let online = false;

    function decode(value) {
        return htmlDecode(String(value ?? ''));
    }

    function feedback(text, level = 'info') {
        const $msg = $('#wab-action-msg');
        $msg.attr('class', 'bridge-feedback alert alert-' + level).text(text);
        clearTimeout(feedback.timer);
        if ($msg[0].getBoundingClientRect().bottom < 0) $msg[0].scrollIntoView({block: 'center'});
        if (level === 'success' || level === 'info') {
            feedback.timer = setTimeout(() => $msg.empty(), 6500);
        }
    }

    function post(button, action, payload, done) {
        const $button = $(button);
        if ($button.prop('disabled')) return;
        $('#wab-action-msg').empty();
        $button.prop('disabled', true).attr('aria-busy', 'true');
        ajaxCall(api + action, payload, function (data, result) {
            $button.prop('disabled', false).removeAttr('aria-busy');
            if (result !== 'success' || !data || data.ok !== true) {
                feedback(decode(data?.error) || 'Request failed. Check the service and try again.', 'danger');
                return;
            }
            done(data);
        });
    }

    function age(seconds) {
        if (seconds == null) return '—';
        const n = Math.max(0, Math.floor(seconds));
        if (n < 60) return n + 's';
        if (n < 3600) return Math.floor(n / 60) + 'm';
        if (n < 86400) return Math.floor(n / 3600) + 'h ' + Math.floor(n % 3600 / 60) + 'm';
        return Math.floor(n / 86400) + 'd ' + Math.floor(n % 86400 / 3600) + 'h';
    }

    function badge(text, tone) {
        const $badge = $('#wab-status');
        if ($badge.text() !== text) $badge.attr('data-tone', tone || '').text(text);
    }

    function showTab(name, field) {
        $('#tab-' + name + '-link').tab('show').focus();
        if (field) document.getElementById('general.' + field)?.focus();
    }

    $tabs.on('shown.bs.tab', function () {
        $tabs.attr({'aria-selected': 'false', tabindex: '-1'});
        $(this).attr({'aria-selected': 'true', tabindex: '0'});
        $('#wab-action-msg').empty();
        hideToken();
        if (this.id === 'tab-logs-link') loadLogs();
        if (this.id === 'tab-overview-link') loadStatus();
    }).on('keydown', function (e) {
        const index = $tabs.index(this);
        const positions = {ArrowRight: (index + 1) % $tabs.length, ArrowLeft: (index + $tabs.length - 1) % $tabs.length,
                           Home: 0, End: $tabs.length - 1};
        if (positions[e.key] !== undefined) {
            e.preventDefault();
            $tabs.eq(positions[e.key]).tab('show').focus();
        }
    });
    $root.on('click', '[data-setting]', function () {
        showTab('settings', this.dataset.setting);
    });
    $('#btn-wab-view-logs').click(() => showTab('logs'));

    function loadStatus() {
        checking = true;
        const request = ++statusRequest;
        ajaxGet(api + 'status', {}, function (data, result) {
            if (request !== statusRequest) return;
            checking = false;
            status = result === 'success' && data?.ok === true ? data : {};
            renderStatus();
        });
    }

    function renderStatus() {
        if (!status) return;
        const data = status;
        const disabled = settings?.enabled === '0';
        const missing = data.installed === false;
        const stopped = data.service_running === false && !data.session;
        online = !!data.session && !missing;
        const session = data.session || {};
        const pairing = data.pairing || {};
        const linked = !!session.logged_in;
        const blocked = !!(data.ban || data.client_outdated);
        const issue = data.ban ? decode(data.ban.message) || 'WhatsApp has temporarily restricted this account.'
            : data.client_outdated ? 'Update the WhatsApp bridge package before reconnecting.'
            : !linked ? decode(pairing.last_error) : '';
        if (online) {
            if (blocked) badge(data.ban ? 'Account restricted' : 'Update required', 'error');
            else if (linked) badge(session.socket_connected ? 'Connected' : 'Reconnecting', session.socket_connected ? 'ok' : 'warn');
            else badge(pairing.code_active ? 'Code ready' : pairing.qr_active ? 'Waiting for scan' : 'Ready to link', 'warn');
        }
        $('#wab-phone').text(decode(session.phone) || '—');
        $('#wab-device').text(decode(data.device_name) || '—');
        $('#wab-pid').text(data.pid || '—');
        $('#wab-stored').text(data.stored_messages ?? '—');
        $('#wab-webhook').text(data.webhook_enabled ? 'On' : 'Off');
        $('#wab-hook-error').text(decode(data.webhook_last_error)).toggle(!!data.webhook_last_error);
        $('#wab-compose').prop('disabled', !session.socket_connected);
        $('#wab-reconnecting').toggle(!session.socket_connected);
        renderPairing(online && !linked && !blocked ? pairing : {});
        $('#wab-offline').toggle(!online);
        $('#wab-service-details').toggle(online);
        $('#wab-pair-section').toggle(online && !linked && !blocked);
        $('#wab-send-section').toggle(online && linked);
        $('#wab-message-section').toggle(!blocked);
        const running = online || data.service_running === true;
        $('#btn-wab-start').toggle(!running && !disabled && !missing);
        $('#btn-wab-stop, #btn-wab-restart').toggle(running && !missing);
        $('#btn-wab-logout').toggle(online && linked);
        $('#wab-version').text(data.version ? 'v' + decode(data.version) : '—');
        $('#wab-port').text(data.listen_port || settings?.listen_port || '9510');
        $('#wab-uptime').text(age(data.uptime_secs));
        const $issue = $('#wab-issue');
        if ($issue.text() !== issue) $issue.text(issue);
        $issue.toggle(!!issue);
        if (!online) {
            badge(missing ? 'Not installed' : disabled ? 'Disabled' : stopped ? 'Stopped' : 'Unavailable',
                missing ? 'error' : disabled ? '' : 'warn');
            $('#wab-offline-title').text(missing ? 'Install the bridge daemon' : disabled ? 'Enable WhatsApp Bridge'
                : stopped ? 'Start the service' : 'Cannot reach the service');
            $('#wab-offline-help').text(missing ? 'Install the release package on this firewall, then refresh the status.'
                : disabled ? 'Open Settings, enable the bridge and choose Save & Apply. Return here to link your phone.'
                : running ? 'The service is running but its API did not respond. Check the listen address, port and logs.'
                : 'Check the service settings and logs. Refresh the status after starting the service.');
            $('#btn-wab-configure').toggle(!missing);
        }
        const webhook = online ? !!data.webhook_enabled : !!settings?.webhook_url;
        $('#wab-hook-state').text(webhook ? 'Configured' : 'No webhook configured');
        $('#btn-wab-webhook-test').toggle(webhook && online);
        $('#wab-hook-help').text(!webhook ? 'Add a webhook URL in Settings to receive bridge events.'
            : online ? 'Send a sample event, then check your receiver.' : 'Start the service to send a test event.');
    }

    $('#btn-wab-refresh').click(loadStatus);
    $root.find('[data-service]').click(function () {
        const action = this.dataset.service;
        if (action === 'stop' && !confirm('Stop WhatsApp Bridge? Messaging and API access will pause until you start it again.')) return;
        post(this, action, {}, function () {
            feedback('Service ' + action + ' requested. Checking status…');
            setTimeout(loadStatus, 850);
        });
    });
    $('#btn-wab-logout').click(function () {
        if (!confirm('Unlink WhatsApp from this firewall? This clears the saved session. You will need to link again.')) return;
        post(this, 'logout', {}, function () {
            $('#wab-message-form')[0].reset();
            $('#wab-media-type').trigger('change');
            $('#wab-phone-input').val('');
            $('#wab-send-mode').trigger('change');
            feedback('Account unlinked.', 'success');
            loadStatus();
        });
    });

    let qrDeadline = 0, codeDeadline = 0;
    let qrRequest = 0, qrPending = false;
    const $qr = $('#wab-qr-img');
    const $code = $('#wab-pair-code');

    function clearQr() {
        qrRequest++;
        qrPending = false;
        qrDeadline = 0;
        $qr.hide().removeAttr('src');
        $('#wab-qr-idle').show();
        $('#wab-qr-exp').empty();
    }

    function updateCountdown() {
        const now = Date.now();
        if (qrDeadline && now >= qrDeadline) {
            clearQr();
            $('#wab-qr-exp').text('Code expired. Waiting for the next QR…');
        } else if (qrDeadline) {
            $('#wab-qr-exp').text('Expires in ' + Math.ceil((qrDeadline - now) / 1000) + 's');
        }
        if (codeDeadline && now >= codeDeadline) {
            codeDeadline = 0;
            $code.empty();
            $('#wab-code-panel').hide();
            $('#wab-code-exp').text('Code expired. Request another code.');
        } else if (codeDeadline) {
            $('#wab-code-exp').text('Expires in ' + Math.ceil((codeDeadline - now) / 1000) + 's');
        }
    }
    setInterval(updateCountdown, 1000);

    function renderPairing(pairing) {
        const code = pairing.code_active && pairing.pair_code;
        $('#btn-wab-qr').text(pairing.qr_active ? 'New QR code' : 'Generate QR code')
            .toggleClass('btn-primary', !pairing.qr_active && !code)
            .toggleClass('btn-default', !!(pairing.qr_active || code));
        $('#wab-code-panel').toggle(!!code);
        $('#btn-wab-pair-code').text(code ? 'New code' : 'Get code');
        const formatted = code ? code.replace(/^(.{4})(.+)$/, '$1-$2') : '';
        if ($code.text() !== formatted) $code.text(formatted);
        codeDeadline = code ? Date.now() + pairing.pair_code_expires_secs * 1000 : 0;
        if (!code) $('#wab-code-exp').empty();
        updateCountdown();
        if (!pairing.qr_active) return clearQr();
        if (qrPending || !$('#wab-overview').hasClass('active')) return;
        const request = ++qrRequest;
        qrPending = true;
        ajaxGet(api + 'qr', {}, function (data, result) {
            if (request !== qrRequest) return;
            qrPending = false;
            if (result !== 'success' || !data?.ok || !data.active || !data.qr_svg_b64 || !data.expires_secs) {
                clearQr();
                $('#wab-qr-exp').text('QR unavailable. Retrying…');
                return;
            }
            const src = 'data:image/svg+xml;base64,' + data.qr_svg_b64;
            if ($qr.attr('src') !== src) $qr.attr('src', src);
            $qr.show();
            $('#wab-qr-idle').hide();
            qrDeadline = Date.now() + data.expires_secs * 1000;
            updateCountdown();
        });
    }

    $('#btn-wab-qr').click(function () {
        clearQr();
        post(this, 'pairRestart', {}, function () {
            $('#wab-action-msg').empty();
            loadStatus();
        });
    });
    $('#wab-code-form').submit(function (e) {
        e.preventDefault();
        const phone = $('#wab-phone-input').val().trim();
        if (!/^\+?[0-9 ()-]+$/.test(phone) || phone.replace(/\D/g, '').length < 6) {
            feedback('Enter your phone number with the country code.', 'warning');
            $('#wab-phone-input').focus();
            return;
        }
        post('#btn-wab-pair-code', 'pairCode', {phone}, function (data) {
            if (!data.code) return feedback('No code received. Request another code.', 'warning');
            renderPairing({...status.pairing, code_active: true, pair_code: data.code, pair_code_expires_secs: data.expires_secs || 180});
            $('#wab-pair-code').focus();
            loadStatus();
        });
    });
    $('#btn-wab-copy-code').click(() => copyText($code.text().replace(/-/g, ''), 'Pairing code'));
    $('#btn-wab-pair-cancel').click(function () {
        post(this, 'pairCancel', {}, function () {
            renderPairing({});
            feedback('Pairing cancelled. You can request a new code.');
            loadStatus();
        });
    });

    // Keep saved values separate from edits that have not been applied yet.
    function readSettings() {
        const {enabled, listen_address, listen_port, webhook_url} = getFormData('frm_general_settings').general;
        settings = {enabled, listen_address, listen_port, webhook_url};
        const address = settings.listen_address || '';
        const host = ['0.0.0.0', '::', ''].includes(address) ? window.location.hostname : address;
        const displayHost = host.includes(':') && !host.startsWith('[') ? '[' + host + ']' : host;
        $('#wab-api-url').text('http://' + (displayHost || 'router') + ':' + settings.listen_port + '/api/v1');

        renderStatus();
    }

    mapDataToFormUI({frm_general_settings: '/api/whatsappbridge/general/get'}).done(function (data) {
        if (!data?.frm_general_settings?.general) {
            $('#wab-settings-error').show();
            return;
        }
        formatTokenizersUI();
        $('#frm_general_settings .selectpicker').selectpicker('refresh');
        readSettings();
        $('#btn-wab-save').prop('disabled', false);
        $('#frm_general_settings').on('input change', () => $('#wab-save-result').text('Unsaved changes'));
    });

    $('#btn-wab-save').click(function () {
        const $save = $(this).prop('disabled', true);
        const $form = $('#frm_general_settings');
        const $result = $('#wab-save-result');
        $result.text('Saving…');
        $form.prop('inert', true);
        function finish(text) {
            $form.prop('inert', false);
            $save.prop('disabled', false);
            $result.text(text);
        }
        function failed(data) {
            finish(decode(data?.error) || 'Could not save. Check the highlighted fields and try again.');
            const first = Object.keys(data?.validations || {})[0];
            const field = document.getElementById(first);
            if (field) {
                field.scrollIntoView({block: 'center'});
                field.focus();
            }
        }
        saveFormToEndpoint('/api/whatsappbridge/general/set', 'frm_general_settings', function (data) {
            if (data?.result !== 'saved') return failed(data);
            readSettings();
            ajaxCall(api + 'reconfigure', {}, function (reply, result) {
                if (result !== 'success' || reply?.ok !== true) {
                    finish('Settings saved, but could not apply them. Check Logs and try again.');
                } else {
                    finish('Settings saved. Check service status on Overview.');
                    if (settings.enabled === '1' && !online && $('#wab-settings').hasClass('active')) {
                        showTab('overview');
                        feedback('Settings saved. The service may take a few seconds to start.', 'success');
                        return;
                    }
                }
                loadStatus();
            });
        }, true, failed);
    });

    async function copyText(value, label) {
        if (!value) return;
        try {
            await navigator.clipboard.writeText(value);
            feedback(label + ' copied.', 'success');
        } catch (_) {
            feedback(label === 'API token' ? 'Clipboard unavailable. Choose Show, then select and copy the token.'
                : 'Clipboard unavailable. Select the text and copy it manually.', 'warning');
        }
    }

    function hideToken() {
        tokenRequest++;
        $token.val('').attr('type', 'password');
        $('#btn-wab-token').text('Show');
    }
    $('#btn-wab-token, #btn-wab-copy-token').click(function () {
        const reveal = this.id === 'btn-wab-token';
        if ($token.val()) return reveal ? hideToken() : copyText($token.val(), 'API token');
        const request = ++tokenRequest;
        ajaxGet(api + 'token', {}, function (data, result) {
            if (request !== tokenRequest) return;
            if (result !== 'success' || !data?.ok || !data.token) {
                feedback('Token unavailable. Start the bridge once, then try again.', 'warning');
                return;
            }
            const token = decode(data.token);
            if (!reveal) return copyText(token, 'API token');
            $token.attr('type', 'text').val(token);
            $('#btn-wab-token').text('Hide');
        });
    });
    $(document).on('visibilitychange', function () {
        if (document.hidden) hideToken();
        else loadStatus();
    });
    $('#btn-wab-webhook-test').click(function () {
        post(this, 'webhookTest', {}, function (data) {
            if (data.webhook_configured === false) feedback('No webhook configured. Check Settings.', 'warning');
            else feedback('Test event queued. Check your webhook receiver for delivery.', 'success');
        });
    });

    $('#wab-send-mode').change(function () {
        $('#wab-action-msg').empty();
        const media = this.value === 'media';
        $('#wab-media-fields').toggle(media);
        $('#wab-text-fields').toggle(!media);
        $('#wab-media-url').prop('required', media);
        $('#wab-send-text').prop('required', !media);
        $('#btn-wab-send').text(media ? 'Send media' : 'Send message');
    });
    $('#wab-media-type').change(function () {
        $('#wab-media-cap').parent().toggle(!['audio', 'sticker'].includes(this.value));
    });
    $('#wab-message-form').submit(function (e) {
        e.preventDefault();
        const to = $('#wab-send-to').val().trim();
        const media = $('#wab-send-mode').val() === 'media';
        const $body = $(media ? '#wab-media-url' : '#wab-send-text');
        const value = $body.val();
        if (!to || !value.trim()) {
            feedback('Enter a recipient and a message or media URL.', 'warning');
            return;
        }
        const caption = $('#wab-media-cap').is(':visible') ? $('#wab-media-cap').val() : '';
        const payload = media ? {to, type: $('#wab-media-type').val(), url: value.trim(), caption} : {to, text: value};
        post('#btn-wab-send', media ? 'sendMedia' : 'sendText', payload, function () {
            if ($body.val() === value) $body.val('');
            if (media && $('#wab-media-cap').val() === caption) $('#wab-media-cap').val('');
            feedback((media ? 'Media' : 'Message') + ' sent to ' + to + '.', 'success');
        });
    });

    function loadLogs() {
        loadingLogs = true;
        const request = ++logRequest;
        const $output = $('#wab-log-output');
        const lines = $('#wab-log-lines').val();
        ajaxGet(api + 'logs?lines=' + encodeURIComponent(lines), {}, function (data, result) {
            if (request !== logRequest) return;
            loadingLogs = false;
            const ok = result === 'success' && data?.ok;
            const text = ok ? decode(data.lines) : '';
            $output.text(ok ? text || 'No log entries yet.' : 'Could not load logs. Try Refresh.');
            $('#btn-wab-logs-copy').prop('disabled', !text);
        });
    }
    $('#btn-wab-logs-refresh').click(loadLogs);
    $('#wab-log-lines').change(loadLogs);
    $('#btn-wab-logs-copy').click(() => copyText($('#wab-log-output').text(), 'Logs'));
    setInterval(function () {
        if (!document.hidden && !loadingLogs && $('#wab-logs').hasClass('active') && $('#wab-logs-auto').is(':checked')) loadLogs();
    }, 5000);
    loadStatus();
    setInterval(function () { if (!document.hidden && !checking) loadStatus(); }, 3000);
});
</script>

<div class="content-box" id="wab-bridge">
    <div class="bridge-row bridge-head">
        <div class="bridge-row">
            <i class="fab fa-whatsapp bridge-brand" aria-hidden="true"></i>
            <h3>{{ lang._('WhatsApp Bridge') }}</h3>
            <span id="wab-status" class="bridge-status" role="status">{{ lang._('Checking…') }}</span>
        </div>
        <div class="bridge-row">
            <button id="btn-wab-start" class="btn btn-primary btn-sm" data-service="start" style="display:none"><i class="fa fa-play" aria-hidden="true"></i> {{ lang._('Start') }}</button>
            <button id="btn-wab-restart" class="btn btn-default btn-sm" data-service="restart" style="display:none"><i class="fa fa-undo" aria-hidden="true"></i> {{ lang._('Restart') }}</button>
            <button id="btn-wab-stop" class="btn btn-default btn-sm" data-service="stop" style="display:none"><i class="fa fa-stop" aria-hidden="true"></i> {{ lang._('Stop') }}</button>
            <button id="btn-wab-refresh" class="btn btn-default btn-sm"><i class="fa fa-sync" aria-hidden="true"></i> {{ lang._('Refresh') }}</button>
        </div>
    </div>
    <ul class="nav nav-tabs" role="tablist" aria-label="{{ lang._('WhatsApp Bridge') }}">
        <li role="presentation" class="active"><a id="tab-overview-link" href="#wab-overview" data-toggle="tab" role="tab" aria-controls="wab-overview" aria-selected="true">{{ lang._('Overview') }}</a></li>
        <li role="presentation"><a id="tab-settings-link" href="#wab-settings" data-toggle="tab" role="tab" aria-controls="wab-settings" aria-selected="false" tabindex="-1">{{ lang._('Settings') }}</a></li>
        <li role="presentation"><a id="tab-api-link" href="#wab-api" data-toggle="tab" role="tab" aria-controls="wab-api" aria-selected="false" tabindex="-1">{{ lang._('API & webhooks') }}</a></li>
        <li role="presentation"><a id="tab-logs-link" href="#wab-logs" data-toggle="tab" role="tab" aria-controls="wab-logs" aria-selected="false" tabindex="-1">{{ lang._('Logs') }}</a></li>
    </ul>
    <div id="wab-action-msg" class="bridge-feedback" role="status" aria-live="polite"></div>
    <div class="tab-content">
        <div id="wab-overview" class="tab-pane active" role="tabpanel" aria-labelledby="tab-overview-link">
            <div id="wab-issue" class="alert alert-warning" role="alert" style="display:none"></div>
            <div id="wab-offline" style="display:none">
                <h4 id="wab-offline-title"></h4>
                <p id="wab-offline-help"></p>
                <div class="bridge-row">
                    <button id="btn-wab-configure" class="btn btn-primary" data-setting="enabled">{{ lang._('Open settings') }}</button>
                    <button id="btn-wab-view-logs" class="btn btn-default">{{ lang._('View logs') }}</button>
                </div>
            </div>
            <div id="wab-pair-section" style="display:none">
                <div class="bridge-qr">
                    <div>
                        <div class="bridge-frame">
                            <div id="wab-qr-idle"><i class="fa fa-qrcode" aria-hidden="true"></i>{{ lang._('No active QR code') }}</div>
                            <img id="wab-qr-img" alt="{{ lang._('WhatsApp linking QR code') }}" style="display:none">
                        </div>
                        <div id="wab-qr-exp" class="bridge-hint text-center"></div>
                    </div>
                    <div>
                        <h4>{{ lang._('Link WhatsApp') }}</h4>
                        <ol class="bridge-steps">
                            <li>{{ lang._('In WhatsApp, open Settings or the menu and select Linked devices.') }}</li>
                            <li>{{ lang._('Tap Link a device and scan the QR code. Generate a code here if needed.') }}</li>
                        </ol>
                        <button id="btn-wab-qr" class="btn btn-primary">{{ lang._('Generate QR code') }}</button>
                        <form id="wab-code-form" class="bridge-rule">
                            <label for="wab-phone-input">{{ lang._('Or link with your phone number') }}</label>
                            <div class="bridge-group">
                                <input id="wab-phone-input" type="tel" autocomplete="tel" class="form-control" placeholder="+1 202 555 0134" required>
                                <button id="btn-wab-pair-code" class="btn btn-default" type="submit">{{ lang._('Get code') }}</button>
                            </div>
                            <div id="wab-code-panel" style="display:none">
                                <p class="bridge-hint">{{ lang._('On your phone, select Link with phone number and enter this code.') }}</p>
                                <div class="bridge-row">
                                    <strong id="wab-pair-code" class="bridge-code" tabindex="-1"></strong>
                                    <button id="btn-wab-copy-code" type="button" class="btn btn-default btn-sm">{{ lang._('Copy code') }}</button>
                                    <button id="btn-wab-pair-cancel" type="button" class="btn btn-default btn-sm">{{ lang._('Cancel') }}</button>
                                </div>
                            </div>
                            <div id="wab-code-exp" class="bridge-hint"></div>
                        </form>
                    </div>
                </div>
            </div>
            <div id="wab-send-section" style="display:none">
                <div class="bridge-grid">
                    <div id="wab-message-section">
                        <h4>{{ lang._('Send a message') }}</h4>
                        <form id="wab-message-form">
                            <fieldset id="wab-compose" class="bridge-fields">
                                <div>
                                    <label for="wab-send-mode">{{ lang._('Message type') }}</label>
                                    <select id="wab-send-mode" class="form-control">
                                        <option value="text">{{ lang._('Text message') }}</option>
                                        <option value="media">{{ lang._('Media') }}</option>
                                    </select>
                                </div>
                                <div id="wab-recipient">
                                    <label for="wab-send-to">{{ lang._('Recipient') }}</label>
                                    <input id="wab-send-to" type="text" class="form-control" aria-describedby="wab-to-help" required>
                                    <p id="wab-to-help" class="bridge-hint">{{ lang._('Use a phone number with country code or a group ID such as 123456789@g.us.') }}</p>
                                </div>
                                <div id="wab-media-fields" class="bridge-fields" style="display:none">
                                    <div>
                                        <label for="wab-media-type">{{ lang._('Media type') }}</label>
                                        <select id="wab-media-type" class="form-control">
                                            <option value="image">{{ lang._('Image') }}</option>
                                            <option value="video">{{ lang._('Video') }}</option>
                                            <option value="audio">{{ lang._('Audio') }}</option>
                                            <option value="document">{{ lang._('Document') }}</option>
                                            <option value="sticker">{{ lang._('Sticker') }}</option>
                                        </select>
                                    </div>
                                    <div>
                                        <label for="wab-media-url">{{ lang._('Media URL') }}</label>
                                        <input id="wab-media-url" class="form-control" type="url" placeholder="https://example.com/photo.jpg">
                                    </div>
                                    <div>
                                        <label for="wab-media-cap">{{ lang._('Caption (optional)') }}</label>
                                        <input id="wab-media-cap" type="text" class="form-control">
                                    </div>
                                </div>
                                <div id="wab-text-fields">
                                    <label for="wab-send-text">{{ lang._('Message') }}</label>
                                    <textarea id="wab-send-text" rows="3" class="form-control" required></textarea>
                                </div>
                                <div><button id="btn-wab-send" class="btn btn-primary" type="submit">{{ lang._('Send message') }}</button></div>
                            </fieldset>
                        </form>
                        <p id="wab-reconnecting" role="status">{{ lang._('Sending will be available when WhatsApp reconnects.') }}</p>
                    </div>
                    <div class="bridge-side">
                        <h4>{{ lang._('Linked account') }}</h4>
                        <dl class="bridge-list">
                            <dt>{{ lang._('Phone') }}</dt><dd id="wab-phone">—</dd>
                            <dt>{{ lang._('Device name') }}</dt><dd id="wab-device">—</dd>
                        </dl>
                        <button id="btn-wab-logout" class="btn btn-default btn-sm"><i class="fa fa-unlink" aria-hidden="true"></i> {{ lang._('Unlink account') }}</button>
                    </div>
                </div>
            </div>
            <dl id="wab-service-details" class="bridge-meta" style="display:none">
                <div><dt>{{ lang._('Stored messages') }}</dt><dd id="wab-stored">—</dd></div>
                <div><dt>{{ lang._('Webhook') }}</dt><dd id="wab-webhook">—</dd></div>
                <div><dt>{{ lang._('Process ID') }}</dt><dd id="wab-pid">—</dd></div>
                <div><dt>{{ lang._('Uptime') }}</dt><dd id="wab-uptime">—</dd></div>
                <div><dt>{{ lang._('API port') }}</dt><dd id="wab-port">—</dd></div>
                <div><dt>{{ lang._('Version') }}</dt><dd id="wab-version">—</dd></div>
            </dl>
        </div>

        <div id="wab-settings" class="tab-pane" role="tabpanel" aria-labelledby="tab-settings-link">
            <div id="wab-settings-error" class="alert alert-danger" role="alert" style="display:none">{{ lang._('Could not load settings. Reload the page to try again.') }}</div>
            {{ partial("layout_partials/base_form",['fields':generalForm,'id':'frm_general_settings']) }}
            <div class="bridge-row bridge-rule">
                <button id="btn-wab-save" class="btn btn-primary" disabled><i class="fa fa-save" aria-hidden="true"></i> {{ lang._('Save & Apply') }}</button>
                <span id="wab-save-result" role="status">{{ lang._('Applying changes restarts the bridge if enabled.') }}</span>
            </div>
        </div>

        <div id="wab-api" class="tab-pane" role="tabpanel" aria-labelledby="tab-api-link">
            <div class="bridge-grid">
                <div>
                    <h4>{{ lang._('API access') }}</h4>
                    <p>{{ lang._('Base URL') }} <strong id="wab-api-url" class="bridge-token">—</strong></p>
                    <label for="wab-token">{{ lang._('API token') }}</label>
                    <div class="bridge-group">
                        <input id="wab-token" type="password" class="form-control bridge-token" readonly autocomplete="off" placeholder="••••••••">
                        <button id="btn-wab-token" class="btn btn-default">{{ lang._('Show') }}</button>
                        <button id="btn-wab-copy-token" class="btn btn-default">{{ lang._('Copy token') }}</button>
                    </div>
                    <p class="bridge-hint">{{ lang._('Use this bearer token for REST and event streams. Keep it private.') }}</p>
                    <dl class="bridge-list bridge-rule bridge-token">
                        <dt>GET</dt><dd>/api/v1/status</dd>
                        <dt>POST</dt><dd>/api/v1/send/text</dd>
                        <dt>GET</dt><dd>/api/v1/events</dd>
                    </dl>
                </div>
                <div class="bridge-side">
                    <h4>{{ lang._('Webhook') }}</h4>
                    <strong id="wab-hook-state"></strong>
                    <p id="wab-hook-help"></p>
                    <p id="wab-hook-error" class="alert alert-warning" style="display:none"></p>
                    <div class="bridge-row">
                        <button id="btn-wab-webhook-test" class="btn btn-default" style="display:none">{{ lang._('Test webhook') }}</button>
                        <button class="btn btn-default" data-setting="webhook_url">{{ lang._('Webhook settings') }}</button>
                    </div>
                </div>
            </div>
        </div>

        <div id="wab-logs" class="tab-pane" role="tabpanel" aria-labelledby="tab-logs-link">
            <div class="bridge-row">
                <label for="wab-log-lines">{{ lang._('Recent lines') }}</label>
                <select id="wab-log-lines" class="form-control" style="width:auto">
                    <option>100</option><option>250</option><option>500</option>
                </select>
                <button id="btn-wab-logs-refresh" class="btn btn-default">{{ lang._('Refresh') }}</button>
                <button id="btn-wab-logs-copy" class="btn btn-default" disabled>{{ lang._('Copy logs') }}</button>
                <label><input id="wab-logs-auto" type="checkbox"> {{ lang._('Refresh every 5 seconds') }}</label>
            </div>
            <pre id="wab-log-output" class="bridge-log" tabindex="0" aria-label="{{ lang._('Service logs') }}">{{ lang._('Loading…') }}</pre>
        </div>
    </div>
</div>
