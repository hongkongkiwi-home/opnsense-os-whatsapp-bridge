<?php

namespace OPNsense\WhatsappBridge\Api;

use OPNsense\Base\ApiControllerBase;
use OPNsense\Core\Config;

class GeneralController extends ApiControllerBase
{
    public function getAction()
    {
        $result = [];
        $model = new \OPNsense\WhatsappBridge\General();
        $result['general'] = $model->getNodes();
        return $result;
    }

    public function setAction()
    {
        if (!$this->request->isPost()) {
            return ['result' => 'error', 'error' => 'POST required'];
        }
        $model = new \OPNsense\WhatsappBridge\General();
        $data = $this->request->getPost('whatsappbridge', null, null);
        if ($data === null || !is_array($data)) {
            return ['result' => 'error', 'error' => 'missing whatsappbridge payload'];
        }
        $model->setNodes($data);
        $validation = $model->validate();
        if (!empty($validation)) {
            return ['result' => 'error', 'validations' => $validation];
        }
        $model->serializeToConfig();
        Config::getInstance()->save();
        return ['result' => 'saved'];
    }
}
