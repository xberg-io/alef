<?php

declare(strict_types=1);

require __DIR__ . '/common.php';

use Fixture\FixtureApi as Api;

register_shutdown_function(function () {
    echo "shutdown function ran\n";
});
$backend = new SampleBackend();
$backend->onLabel = function (): string {
    trigger_error('fatal in a callback', E_USER_ERROR);
};
Api::registerBackend($backend);
Api::runLabelThreaded('sample', 'x');
echo "not reached\n";
