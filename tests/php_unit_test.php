<?php
declare(strict_types=1);

// Unit tests for os-whatsapp-bridge: XML integrity, form/model consistency,
// configd wiring, widget metadata and version metadata.

function assertTrue(bool $cond, string $msg): void
{
    if (!$cond) {
        fwrite(STDERR, "FAIL: {$msg}\n");
        exit(1);
    }
}

$root = dirname(__DIR__);

// 1. Every XML file in src must be well-formed.
$xmlFiles = [];
$it = new RecursiveIteratorIterator(new RecursiveDirectoryIterator("$root/src"));
foreach ($it as $file) {
    if ($file->isFile() && strtolower($file->getExtension()) === 'xml') {
        $xmlFiles[] = $file->getPathname();
    }
}
assertTrue(count($xmlFiles) >= 4, 'found XML files in src');
foreach ($xmlFiles as $path) {
    $xml = @simplexml_load_string((string)file_get_contents($path));
    assertTrue($xml !== false, "well-formed XML: {$path}");
}

// 2. Model fields cover every form field id.
$modelXml = simplexml_load_string((string)file_get_contents(
    "$root/src/opnsense/mvc/app/models/OPNsense/WhatsappBridge/General.xml"
));
assertTrue($modelXml !== false, 'General.xml parses');
$modelFields = [];
foreach ($modelXml->items->children() as $name => $node) {
    $modelFields[] = (string)$name;
}
$expectedFields = ['enabled', 'listen_address', 'listen_port', 'data_dir', 'device_name',
                   'webhook_url', 'webhook_secret', 'allowed_cidr', 'skip_history_sync',
                   'message_retention', 'log_level', 'mcp_enabled', 'mcp_base_url'];
foreach ($expectedFields as $field) {
    assertTrue(in_array($field, $modelFields, true), "model field exists: {$field}");
}

$formXml = simplexml_load_string((string)file_get_contents(
    "$root/src/opnsense/mvc/app/controllers/OPNsense/WhatsappBridge/forms/general.xml"
));
assertTrue($formXml !== false, 'forms/general.xml parses');
$formFields = [];
foreach ($formXml->field as $field) {
    if ((string)$field->type === 'header') {
        assertTrue(!isset($field->id) && (string)$field->label !== '', 'section headings have a label and no field ID');
        continue;
    }
    $id = (string)$field->id;
    assertTrue(str_starts_with($id, 'general.'), "form id prefixed: {$id}");
    $formFields[] = substr($id, strlen('general.'));
}
foreach ($formFields as $field) {
    assertTrue(in_array($field, $modelFields, true), "form field exists in model: {$field}");
}
// Reverse check: every model field must be exposed in the form, so new
// settings cannot land in the model without UI wiring.
foreach ($modelFields as $field) {
    assertTrue(in_array($field, $formFields, true), "model field exposed in form: {$field}");
}

// 3. Menu and ACL wiring.
$menuXml = simplexml_load_file("$root/src/opnsense/mvc/app/models/OPNsense/WhatsappBridge/Menu/Menu.xml");
$bridges = $menuXml->Services->MessagingBridges;
assertTrue((string)$bridges['VisibleName'] === 'Messaging Bridges', 'shared menu name');
assertTrue(count($bridges->children()) === 1, 'register only the installed WhatsApp plugin');
assertTrue((string)$bridges->WhatsappBridge['VisibleName'] === 'WhatsApp', 'distinct WhatsApp entry');
assertTrue((string)$bridges->WhatsappBridge['url'] === '/ui/whatsappbridge/index', 'menu points at the UI route');
$aclXml = file_get_contents("$root/src/opnsense/mvc/app/models/OPNsense/WhatsappBridge/ACL/ACL.xml");
assertTrue(strpos($aclXml, 'ui/whatsappbridge/*') !== false, 'ACL covers ui route');
assertTrue(strpos($aclXml, 'api/whatsappbridge/*') !== false, 'ACL covers api route');

// 4. Configd actions reference the deployed scripts and cover the API surface.
$actions = file_get_contents("$root/src/opnsense/service/conf/actions.d/actions_whatsappbridge.conf");
foreach (['reconfigure', 'start', 'stop', 'restart', 'status', 'token', 'logs',
          'paircode', 'paircancel', 'pairrestart', 'qr', 'logout', 'sendtext', 'sendtextjson',
          'sendmedia', 'webhooktest', 'tools', 'mcpagents', 'mcpagentadd', 'mcppending',
          'mcpapprove'] as $action) {
    assertTrue(preg_match('/\[' . preg_quote($action, '/') . '\]/', $actions) === 1, "configd action: {$action}");
}
assertTrue(
    strpos($actions, 'whatsappbridge_ctl.sh') !== false && strpos($actions, 'read_logs.sh') !== false,
    'configd actions reference the deployed scripts'
);

// 5. Widget metadata sanity (mirrors the sibling plugins' checks).
$widgetMetaPath = "$root/src/opnsense/www/js/widgets/Metadata/WhatsappBridge.xml";
$widgetMetaRaw = (string)file_get_contents($widgetMetaPath);
$widgetMeta = @simplexml_load_string($widgetMetaRaw);
assertTrue($widgetMeta !== false, 'valid widget metadata XML');
foreach ($widgetMeta->children() as $wid => $entry) {
    $jsFile = "$root/src/opnsense/www/js/widgets/" . (string)$entry->filename;
    assertTrue(is_file($jsFile), "widget JS exists: {$wid}");
    assertTrue(str_starts_with((string)$entry->link, '/ui/'), "widget link starts with /ui/: {$wid}");
    assertTrue(count($entry->endpoints->endpoint) > 0, "widget declares endpoints: {$wid}");
    foreach ($entry->endpoints->endpoint as $ep) {
        assertTrue(str_starts_with((string)$ep, '/api/'), "widget endpoint starts with /api/: {$ep}");
    }
}

// 6. Version metadata is valid JSON with matching plugin version from the Makefile.
$version = json_decode((string)file_get_contents("$root/src/opnsense/version/whatsapp-bridge"), true);
assertTrue(is_array($version), 'version file is valid JSON');
assertTrue(($version['product_id'] ?? '') === 'os-whatsapp-bridge', 'product id matches');
$makefile = (string)file_get_contents("$root/Makefile");
preg_match('/^PLUGIN_VERSION\s*=\s*(\S+)/m', $makefile, $m);
assertTrue(($m[1] ?? '') === ($version['product_version'] ?? ''), 'version matches Makefile');

// 7. Controller API surface.
$serviceCtrl = (string)file_get_contents(
    "$root/src/opnsense/mvc/app/controllers/OPNsense/WhatsappBridge/Api/ServiceController.php"
);
foreach (['reconfigureAction', 'startAction', 'stopAction', 'restartAction', 'statusAction',
          'tokenAction', 'pairCodeAction', 'pairCancelAction', 'pairRestartAction', 'qrAction',
          'logoutAction', 'sendTextAction', 'sendMediaAction', 'toolsAction',
          'webhookTestAction', 'logsAction'] as $method) {
    assertTrue(strpos($serviceCtrl, "function {$method}") !== false, "ServiceController has {$method}");
}

// 8. The plugin template must render a parseable host:port for IPv6 too.
$template = (string)file_get_contents(
    "$root/src/opnsense/service/templates/OPNsense/WhatsappBridge/whatsappbridge"
);
assertTrue(strpos($template, "listen_host") !== false, 'template brackets IPv6 listen addresses');

echo "OK: all os-whatsapp-bridge unit tests passed.\n";
