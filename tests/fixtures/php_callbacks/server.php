<?php

declare(strict_types=1);

require __DIR__ . '/common.php';

use Fixture\FixtureApi as Api;

echo 'before=', json_encode(Api::listBackends()), "\n";
$backend = new SampleBackend('request');
Api::registerBackend($backend);
echo 'call=', Api::runLabelThreaded('request', $_SERVER['REQUEST_URI'] === '/first' ? 'first' : 'second'), "\n";
