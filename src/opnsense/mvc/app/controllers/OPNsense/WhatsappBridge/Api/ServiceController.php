<?php

namespace OPNsense\WhatsappBridge\Api;

use OPNsense\Base\ApiControllerBase;
use OPNsense\Core\Backend;

class ServiceController extends ApiControllerBase
{
    /**
     * configd reads at most 4096 bytes per request and then shlex-splits it,
     * so large payloads (tool JSON, long messages) must travel as a file
     * path, never as a command parameter — otherwise they are truncated (or
     * fail with an unbalanced quote) without a useful error.
     */
    private const MAX_PAYLOAD_BYTES = 65536;

    private function runJsonAction(string $action, array $params = []): array
    {
        $backend = new Backend();
        $raw = trim((string)$backend->configdpRun('whatsappbridge ' . $action, $params));
        $decoded = json_decode($raw, true);
        return is_array($decoded) ? $decoded : ['ok' => false, 'raw' => $raw];
    }

    /**
     * Writes $payload to a private temp file and runs $action with its path
     * appended to $params. The ctl script reads (and removes) the file.
     */
    private function runJsonFileAction(string $action, array $params, string $payload): array
    {
        if (strlen($payload) > self::MAX_PAYLOAD_BYTES) {
            return ['ok' => false, 'error' => 'Request too large'];
        }
        $path = tempnam(sys_get_temp_dir(), 'wab-');
        if ($path === false) {
            return ['ok' => false, 'error' => 'Cannot create a temporary file'];
        }
        try {
            @chmod($path, 0600);
            if (file_put_contents($path, $payload) === false) {
                return ['ok' => false, 'error' => 'Cannot write the temporary file'];
            }
            $params[] = $path;
            return $this->runJsonAction($action, $params);
        } finally {
            @unlink($path);
        }
    }

    /** Raw POST value without Phalcon's HTML-oriented `string` filter. */
    private function rawPost(string $key, string $default = ''): string
    {
        $value = $this->request->getPost($key, null, $default);
        return is_string($value) ? $value : $default;
    }

    public function toolsAction(): array
    {
        if (!$this->request->isPost()) {
            return ['ok' => false, 'error' => 'POST required'];
        }
        $operation = $this->rawPost('operation');
        $payload = $this->rawPost('payload', '{}');
        if (!preg_match('/^[a-z-]{1,32}$/D', $operation) ||
            strlen($payload) > self::MAX_PAYLOAD_BYTES ||
            !is_object(json_decode($payload))) {
            return ['ok' => false, 'error' => 'Invalid tool request'];
        }
        return $this->runJsonFileAction('tools', [$operation], $payload);
    }

    public function reconfigureAction(): array
    {
        if (!$this->request->isPost()) {
            return ['ok' => false, 'error' => 'POST required'];
        }
        return $this->runJsonAction('reconfigure');
    }

    public function startAction(): array
    {
        if (!$this->request->isPost()) {
            return ['ok' => false, 'error' => 'POST required'];
        }
        return $this->runJsonAction('start');
    }

    public function stopAction(): array
    {
        if (!$this->request->isPost()) {
            return ['ok' => false, 'error' => 'POST required'];
        }
        return $this->runJsonAction('stop');
    }

    public function restartAction(): array
    {
        if (!$this->request->isPost()) {
            return ['ok' => false, 'error' => 'POST required'];
        }
        return $this->runJsonAction('restart');
    }

    public function statusAction(): array
    {
        $res = $this->runJsonAction('status');
        if (!isset($res['status'])) {
            $running = !empty($res['daemon_running']);
            $res['status'] = $running ? 'running' : 'stopped';
        }
        return $res;
    }

    public function tokenAction(): array
    {
        // The API token is a bearer credential: never hand it out on a GET
        // (same-origin pages, prefetchers and logs should not be able to
        // trigger a read).
        if (!$this->request->isPost()) {
            return ['ok' => false, 'error' => 'POST required'];
        }
        return $this->runJsonAction('token');
    }

    public function pairCodeAction(): array
    {
        if (!$this->request->isPost()) {
            return ['ok' => false, 'error' => 'POST required'];
        }
        $phone = $this->rawPost('phone');
        $digits = preg_replace('/[^0-9]/', '', $phone);
        if (!is_string($digits) || strlen($digits) < 6 || strlen($digits) > 20) {
            return ['ok' => false, 'error' => 'phone must be an international number'];
        }
        return $this->runJsonAction('paircode', [$digits]);
    }

    public function pairCancelAction(): array
    {
        if (!$this->request->isPost()) {
            return ['ok' => false, 'error' => 'POST required'];
        }
        return $this->runJsonAction('paircancel');
    }

    public function pairRestartAction(): array
    {
        if (!$this->request->isPost()) {
            return ['ok' => false, 'error' => 'POST required'];
        }
        return $this->runJsonAction('pairrestart');
    }

    public function qrAction(): array
    {
        $res = $this->runJsonAction('qr');
        // OPNsense HTML-escapes JSON responses (htmlspecialchars, ENT_NOQUOTES),
        // which mangles inline SVG markup. Surface a base64 copy so the browser
        // can render a clean data URI (same fix as the WeChat bridge plugin).
        if (!empty($res['qr_svg'])) {
            $res['qr_svg_b64'] = base64_encode((string)$res['qr_svg']);
        }
        return $res;
    }

    public function logoutAction(): array
    {
        if (!$this->request->isPost()) {
            return ['ok' => false, 'error' => 'POST required'];
        }
        return $this->runJsonAction('logout');
    }

    public function sendTextAction(): array
    {
        if (!$this->request->isPost()) {
            return ['ok' => false, 'error' => 'POST required'];
        }
        $to = $this->rawPost('to');
        $text = $this->rawPost('text');
        if ($to === '' || $text === '') {
            return ['ok' => false, 'error' => 'to and text are required'];
        }
        if (strlen($text) > self::MAX_PAYLOAD_BYTES) {
            return ['ok' => false, 'error' => 'message is too long'];
        }
        $payload = json_encode(['to' => $to, 'text' => $text], JSON_UNESCAPED_UNICODE);
        if ($payload === false) {
            return ['ok' => false, 'error' => 'message text is not valid UTF-8'];
        }
        return $this->runJsonFileAction('sendtextjson', [], $payload);
    }

    public function sendMediaAction(): array
    {
        if (!$this->request->isPost()) {
            return ['ok' => false, 'error' => 'POST required'];
        }
        $to = $this->rawPost('to');
        $type = $this->rawPost('type', 'image');
        $url = $this->rawPost('url');
        $caption = $this->rawPost('caption');
        if ($to === '' || $url === '') {
            return ['ok' => false, 'error' => 'to and url are required'];
        }
        if (!in_array($type, ['image', 'video', 'audio', 'voice', 'document', 'sticker'], true)) {
            return ['ok' => false, 'error' => 'unsupported media type'];
        }
        // configd truncates command lines at 4096 bytes; keep the four
        // quoted parameters comfortably below that.
        if (strlen($to) > 128 || strlen($url) > 2000 || strlen($caption) > 1024) {
            return ['ok' => false, 'error' => 'recipient, URL or caption is too long'];
        }
        return $this->runJsonAction('sendmedia', [$to, $type, $url, $caption]);
    }

    public function webhookTestAction(): array
    {
        if (!$this->request->isPost()) {
            return ['ok' => false, 'error' => 'POST required'];
        }
        return $this->runJsonAction('webhooktest');
    }

    public function logsAction(): array
    {
        $lines = (int)$this->request->get('lines', 'int', 150);
        if ($lines < 10) {
            $lines = 10;
        } elseif ($lines > 500) {
            $lines = 500;
        }
        $backend = new Backend();
        $raw = (string)$backend->configdpRun('whatsappbridge logs', [(string)$lines]);
        return ['ok' => true, 'lines' => $raw];
    }
}
