<?php

function whatsappbridge_enabled()
{
    $model = new \OPNsense\WhatsappBridge\General();
    return (string)$model->enabled === '1';
}

function whatsappbridge_syslog()
{
    return [
        'whatsappbridge' => [
            'facility' => ['whatsappbridge'],
        ],
    ];
}

function whatsappbridge_services()
{
    $services = [];
    $model = new \OPNsense\WhatsappBridge\General();
    if ((string)$model->enabled !== '1') {
        return $services;
    }
    $services[] = [
        'description' => gettext('WhatsApp Bridge API daemon'),
        'configd' => [
            'restart' => ['whatsappbridge restart'],
            'start' => ['whatsappbridge start'],
            'stop' => ['whatsappbridge stop'],
        ],
        'name' => 'whatsappbridge',
        'pidfile' => '/var/run/whatsappbridge.pid',
    ];
    return $services;
}
