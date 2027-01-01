<?php

declare(strict_types=1);

require __DIR__ . '/common.php';

use Fixture\FixtureApi as Api;

register_shutdown_function(function () {
    echo "shutdown function ran\n";
});
$backend = new SampleBackend();
$backend->onLabel = function (): string {
    echo "exiting\n";
    exit(3);
};
Api::registerBackend($backend);
try {
    Api::runLabelThreaded($argv[1] ?? 'sample', 'x');
} finally {
    echo "not reached: finally\n";
}
echo "not reached\n";
