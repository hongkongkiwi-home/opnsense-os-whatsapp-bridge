<?php

namespace OPNsense\WhatsappBridge;

use OPNsense\Base\IndexController as BaseIndexController;

class IndexController extends BaseIndexController
{
    public function indexAction()
    {
        // Explicitly pick the volt view: the framework does not resolve
        // third-party plugin views reliably without it (blank page, same
        // root cause as the WeChat bridge plugin).
        $this->view->pick('OPNsense/WhatsappBridge/index');
        $this->view->generalForm = $this->getForm('general');
    }
}
