<?php

function check(bool $condition, string $what): void
{
    if (!$condition) {
        fwrite(STDERR, $what . "\n");
        exit(1);
    }
}

$api = 'Sample\\Core\\SampleCoreApi';
check($api::joinLater(null, 'a', 1) === 'a', 'joinLater');
try {
    $api::joinLater(null, 'a', -1);
    check(false, 'a negative size was accepted');
} catch (Exception $error) {
    check(str_contains($error->getMessage(), 'outside the valid u64 range'), $error->getMessage());
}
$counter = $api::openCounter();
check($counter->add() === 0, 'add');
check($counter->current() === 0, 'current');
echo "ok\n";
