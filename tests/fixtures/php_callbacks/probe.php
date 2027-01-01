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

$counter = Api::counter();
$other = Api::counter();
check($counter->add('sample') === 1, 'locked handle');
foreach ([
    'sync receiver' => fn() => $counter->add('sample'),
    'infallible receiver' => fn() => $counter->total(),
    'async receiver' => fn() => $counter->addLater('sample'),
    'parameter' => fn() => Api::readCounter($counter),
    'other receiver' => fn() => $other->absorb($counter),
] as $case => $reentry) {
    $backend->onLabel = fn(string $input) => (string) $reentry();
    $error = thrown(fn() => $counter->add('sample'));
    check(str_contains($error->getMessage(), 'in use by the call'), "$case: " . $error->getMessage());
}
$backend->onLabel = fn(string $input) => (string) $other->total();
check($counter->add('sample') === 2, 'another handle stays usable');
$backend->onLabel = null;
passed('re-entering a locked handle throws');

$held = Api::counter();
runner_run([], [['limit', [$held]]], $held);
foreach ([
    'entrypoint' => fn() => runner_run([], [], $held),
    'configurator' => fn() => runner_run([], [['limit', [$held]]], $other),
] as $case => $reentry) {
    $backend->onLabel = fn(string $input) => (string) $reentry();
    $error = thrown(fn() => $held->add('sample'));
    check(str_contains($error->getMessage(), 'in use by the call'), "service $case: " . $error->getMessage());
}
$backend->onLabel = fn(string $input) => (string) runner_run([], [['limit', [$other]]], $other);
check($held->add('sample') > 0, 'a service takes another handle inside a callback');
$backend->onLabel = null;
passed('a service refuses a locked handle');

$backend->failure = new CallbackFailure('before a panic');
thrown(fn() => Api::runLabelThenPanic('sample'));
$backend->failure = null;
check(Api::runCount('sample') === 2, 'a panic leaves nothing behind');
passed('panic finishes the call');

// A nested call that cannot serve leaves the callbacks of the outer call waiting, not refused.
$sibling = new SampleBackend('sibling');
// Slow enough for the other core threads to post while the request thread is inside the call.
$sibling->onLabel = function (string $input): string {
    usleep(200_000);
    return "sibling:$input";
};
Api::registerBackend($sibling);
$backend->onLabel = fn(string $input) => $input === '0' ? $local->label('sibling') : $input;
check(Api::runLabelParallel('sample', 4) === 'sibling:local,1,2,3', 'callbacks queued behind a pinned call');
$backend->onLabel = fn(string $input) => thrown(fn() => $local->labelThreaded('sibling'))->getMessage();
check(
    str_contains(Api::runLabelThreaded('sample', 'x'), 'no library call is serving'),
    'a pinned call fails, not hangs',
);
$backend->onLabel = null;
Api::unregisterBackend('sibling');
passed('nested pinned call');

$source = Api::source();
check($source->peek() === 2, 'sync adapter');
check($source->describe('sample') === 'sample:describe', 'sync adapter with a result');
check($source->fetch('sample') === 'sample:fetch', 'async adapter');
check($source->fetchPath('sample') === 'sample:path', 'async adapter with a qualified path');
check(iterator_count($source->tail()) === 2, 'stream with a qualified path');
$source->store('sample');
$source->touch();
$chunks = [];
foreach ($source->events() as $chunk) {
    $chunks[] = json_decode($chunk, true);
}
check($chunks === ['sample:0', 'sample:1'], 'adapters: ' . json_encode($chunks));
passed('adapter bodies');

$failure = new CallbackFailure('boom in an adapter', 7);
$backend->failure = $failure;
$calls = ['sync adapter' => fn() => $source->describe('sample'), 'stream open' => fn() => $source->events()];
foreach ($calls as $path => $call) {
    $error = thrown($call);
    check($error === $failure, "$path keeps the exception object, got " . $error::class . ' ' . $error->getMessage());
}
$backend->failure = null;
$open = $source->events();
$backend->failure = $failure;
$error = thrown(fn() => iterator_to_array($open));
check($error === $failure, 'stream next keeps the exception object, got ' . $error::class);
$backend->failure = null;
passed('exception identity on the request thread');

$refused = '';
$backend->onLabel = function (string $input) use ($source, &$refused) {
    if ($input === 'open') {
        $refused = thrown(fn() => $source->events())->getMessage();
    }
    return $input;
};
iterator_to_array($source->events());
check(str_contains($refused, 'in use by the call'), "stream re-entry: $refused");
passed('re-entering a stream receiver throws');

// A callback run while this thread polls a stream can still make an async call.
$nested = [];
$entered = false;
$backend->onLabel = function (string $input) use (&$nested, &$entered) {
    if ($input === '0' && !$entered) {
        $entered = true;
        $nested = iterator_to_array(Api::source()->events());
    }
    return $input;
};
iterator_to_array($source->events());
check(count($nested) === 2, 'async call inside a stream callback: ' . json_encode($nested));
$backend->onLabel = null;
passed('async call inside a stream callback');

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
    check(str_contains($error->getMessage(), 'in use by the call that is running this callback'), $error->getMessage());
    $visitor->on = null;
}
passed('visitor');
