<?php

declare(strict_types=1);

require __DIR__ . '/common.php';

use Fixture\FixtureApi as Api;
use Fixture\Options;
use Fixture\VisitorHandle;

function passed(string $case): void
{
    echo "ok $case\n";
}

$backend = new SampleBackend();
Api::registerBackend($backend);
check(Api::listBackends() === ['sample'], 'registered');
check($backend->log === ['initialize'], 'initialize ran');
passed('registration');

check(Api::runLabel('sample', 'a') === 'sample:a', 'same thread');
passed('same-thread callback');

check(Api::runLabelThreaded('sample', 'b') === 'sample:b', 'other thread');
passed('callback from a core thread');

check(Api::runProcess('sample', "x\0y") === '3:780079', 'async binary argument');
passed('async callback with binary data');

check(Api::runLabelParallel('sample', 8) === implode(',', array_map(fn($i) => "sample:$i", range(0, 7))), 'parallel');
passed('parallel callbacks');

check(Api::runCount('sample') === 2, 'list argument');
check(Api::runDescribe('sample', 'doc') === 'described doc', 'struct argument and result');
check(Api::runPriority('sample') === 5, 'rust default');
passed('arguments and results');

foreach (['runLabel', 'runLabelThreaded'] as $run) {
    $backend->failure = new CallbackFailure("boom in $run", 7);
    $error = thrown(fn() => Api::$run('sample', 'c'));
    check(
        $error === $backend->failure,
        "$run keeps the exception object, got " . $error::class . ' ' . $error->getMessage(),
    );
}
passed('exception identity');

$backend->failure = new CallbackFailure('swallowed');
check(Api::runLabelOrFallback('sample') === 'fallback', 'core handled the error');
passed('error handled by the core');

$backend->failure = new CallbackFailure('from count');
$error = thrown(fn() => Api::runCount('sample'));
check($error === $backend->failure, 'infallible method rethrows');
$backend->failure = null;
check(Api::runCount('sample') === 2, 'usable after an exception');
passed('exception from an infallible method');

$backend->onLabel = fn(string $input) => 'x';
$backend->onLabel = null;
$inner = new SampleBackend('inner');
Api::registerBackend($inner);
$backend->onLabel = fn(string $input) => (
    'outer(' . Api::runLabelThreaded('inner', $input) . ',' . Api::runLabel('inner', $input) . ')'
);
check(Api::runLabelThreaded('sample', 'n') === 'outer(inner:n,inner:n)', 're-entrant calls');
check(Api::runLabel('sample', 'n') === 'outer(inner:n,inner:n)', 're-entrant calls from a direct callback');
passed('re-entrant calls');

$backend->onLabel = function (string $input) {
    Api::registerBackend(new SampleBackend('nested'));
    return 'unreachable';
};
$error = thrown(fn() => Api::runLabelThreaded('sample', 'r'));
check(str_contains($error->getMessage(), 'cannot be called from inside a PHP callback'), $error->getMessage());
$backend->onLabel = null;
passed('registration refused inside a callback');

$fiber = new Fiber(fn() => Api::runLabelThreaded('sample', 'fiber'));
$fiber->start();
check($fiber->getReturn() === 'sample:fiber', 'call inside a fiber');
$backend->onLabel = function (string $input) {
    Fiber::suspend();
    return 'unreachable';
};
$fiber = new Fiber(fn() => Api::runLabelThreaded('sample', 'suspend'));
$error = thrown(fn() => $fiber->start());
check($error instanceof FiberError, 'suspending inside a callback is refused: ' . $error::class);
$backend->onLabel = null;
passed('fibers');

$error = thrown(fn() => Api::runLabelThenPanic('sample'));
check(str_contains($error->getMessage(), 'core panic after a callback'), $error->getMessage());
check(Api::runLabelThreaded('sample', 'after') === 'sample:after', 'usable after a panic');
passed('core panic');

Api::callInBackground('sample');
usleep(400_000);
check(str_contains(Api::backgroundResult(), 'no library call is serving'), 'background: ' . Api::backgroundResult());
check(!in_array('label:late', $backend->log, true), 'PHP did not run from the background thread');
passed('background thread refused');

$local = Api::local();
check($local->label('sample') === 'sample:local', 'direct callback from a pinned call');
foreach (['labelThreaded', 'countThreaded'] as $method) {
    $before = count($backend->log);
    $error = thrown(fn() => $local->$method('sample'));
    check(str_contains($error->getMessage(), 'no library call is serving'), "$method: " . $error->getMessage());
    check(count($backend->log) === $before, "$method ran PHP off its thread");
}
check(Api::runLabelThreaded('sample', 'again') === 'sample:again', 'served again');
passed('pinned call refuses other threads');

$error = thrown(fn() => Api::registerBackend(new class() {
    public function name(): string
    {
        return 'partial';
    }
}));
check(str_contains($error->getMessage(), 'missing required method'), $error->getMessage());
passed('missing method');

$weak = WeakReference::create($inner);
Api::unregisterBackend('inner');
check(in_array('shutdown', $inner->log, true), 'unregister ran shutdown');
$inner = null;
Api::listBackends();
$backend->onLabel = null;
Api::runLabel('sample', 'gc');
check($weak->get() === null, 'the object of a removed backend is released');
Api::clearBackends();
check(Api::listBackends() === [], 'cleared');
check(end($backend->log) === 'shutdown', 'clear ran shutdown');
passed('teardown');

$visitor = new class() {
    public ?Closure $on = null;
    public array $contexts = [];

    public function visit_text(array $context, string $text): string|array
    {
        $this->contexts[] = $context;
        return (
            $this->on !== null
                ? ($this->on)($text)
                : match ($text) {
                    'drop' => 'Skip',
                    'swap' => ['Custom' => '<{text}>'],
                    default => 'Continue',
                }
        );
    }
};
$handle = VisitorHandle::from_php_object($visitor);
foreach ([false, true] as $threaded) {
    $options = Options::from_json(json_encode(['threaded' => $threaded]))->withVisitor($handle);
    $label = $threaded ? 'threaded' : 'same thread';
    check(Api::render('keep drop swap', $options) === 'keep <swap>', "visitor $label");
    check($visitor->contexts[0] === ['depth' => 1], 'context is an array');

    $failure = new CallbackFailure("visitor $label");
    $visitor->on = fn() => throw $failure;
    check(thrown(fn() => Api::render('a b', $options)) === $failure, "visitor exception $label");

    $visitor->on = function (string $text) use ($visitor): string {
        $other = VisitorHandle::from_php_object(new class() {
            public function visit_text(array $context, string $text): string
            {
                return 'Skip';
            }
        });
        check(
            Api::render('gone', Options::from_json('{"threaded":true}')->withVisitor($other)) === '',
            'nested visitor',
        );
        return 'Continue';
    };
    check(Api::render('a', $options) === 'a', "nested render with another visitor $label");

    $visitor->on = function (string $text) use ($options): string {
        Api::render('again', $options);
        return 'Continue';
    };
    $error = thrown(fn() => Api::render('a', $options));
    check(str_contains($error->getMessage(), 'already running a callback'), $error->getMessage());
    $visitor->on = null;
}
passed('visitor');
