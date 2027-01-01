<?php

declare(strict_types=1);

require __DIR__ . '/common.php';

use Fixture\FixtureApi as Api;

Api::registerBackend(new class() extends SampleBackend {
    public function initialize(): void
    {
        Api::listBackends();
    }
});
echo "not reached\n";
