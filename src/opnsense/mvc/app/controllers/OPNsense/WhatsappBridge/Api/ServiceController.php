<?php

namespace OPNsense\WhatsappBridge\Api;

use OPNsense\Base\ApiControllerBase;
use OPNsense\Core\Backend;

class ServiceController extends ApiControllerBase
{
    private function runJsonAction(string $action, array $params = []): array
    {
        $backend = new Backend();
        $raw = trim((string)$backend->configdpRun('whatsappbridge ' . $action, $params));
        $decoded = json_decode($raw, true);
        return is_array($decoded) ? $decoded : ['ok' => false, 'raw' => $raw];
    }

    public function toolsAction(): array
    {
        if (!$this->request->isPost()) {
            return ['ok' => false, 'error' => 'POST required'];
        }
        $operation = (string)$this->request->getPost('operation', 'string', '');
        $payload = (string)$this->request->getPost('payload', null, '{}');
        if (!preg_match('/^[a-z-]{1,32}$/D', $operation) || strlen($payload) > 16384 ||
            !is_object(json_decode($payload))) {
            return ['ok' => false, 'error' => 'Invalid tool request'];
        }
        return $this->runJsonAction('tools', [$operation, base64_encode($payload)]);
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
        return $this->runJsonAction('token');
    }

    public function pairCodeAction(): array
    {
        if (!$this->request->isPost()) {
            return ['ok' => false, 'error' => 'POST required'];
        }
        $phone = (string)$this->request->getPost('phone', 'string', '');
        $digits = preg_replace('/[^0-9]/', '', $phone);
        if (strlen((string)$digits) < 6) {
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
        $to = (string)$this->request->getPost('to', 'string', '');
        $text = (string)$this->request->getPost('text', 'string', '');
        if ($to === '' || $text === '') {
            return ['ok' => false, 'error' => 'to and text are required'];
        }
        return $this->runJsonAction('sendtext', [$to, $text]);
    }

    public function sendMediaAction(): array
    {
        if (!$this->request->isPost()) {
            return ['ok' => false, 'error' => 'POST required'];
        }
        $to = (string)$this->request->getPost('to', 'string', '');
        $type = (string)$this->request->getPost('type', 'string', 'image');
        $url = (string)$this->request->getPost('url', 'string', '');
        $caption = (string)$this->request->getPost('caption', 'string', '');
        if ($to === '' || $url === '') {
            return ['ok' => false, 'error' => 'to and url are required'];
        }
        if (!in_array($type, ['image', 'video', 'audio', 'document', 'sticker'], true)) {
            return ['ok' => false, 'error' => 'unsupported media type'];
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
