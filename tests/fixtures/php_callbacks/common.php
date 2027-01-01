<?php

declare(strict_types=1);

use Fixture\FixtureApi as Api;

function check(bool $ok, string $case): void
{
    if (!$ok) {
        throw new LogicException("failed: $case");
    }
}

function thrown(callable $call): Throwable
{
    try {
        $call();
    } catch (Throwable $error) {
        return $error;
    }
    throw new LogicException('expected an exception');
}

final class CallbackFailure extends RuntimeException {}

class SampleBackend
{
    /** @var list<string> */
    public array $log = [];
    public ?Closure $onLabel = null;
    public ?Throwable $failure = null;

    public function __construct(
        private string $name = 'sample',
    ) {}

    public function name(): string
    {
        return $this->name;
    }

    public function version(): string
    {
        return '1.0.0';
    }

    public function initialize(): void
    {
        $this->log[] = 'initialize';
    }

    public function shutdown(): void
    {
        $this->log[] = 'shutdown';
    }

    public function label(string $input): string
    {
        $this->log[] = "label:$input";
        if ($this->failure !== null) {
            throw $this->failure;
        }
        return $this->onLabel !== null ? ($this->onLabel)($input) : "{$this->name}:$input";
    }

    public function process(string $data): string
    {
        return strlen($data) . ':' . bin2hex($data);
    }

    public function count(array $values): int
    {
        if ($this->failure !== null) {
            throw $this->failure;
        }
        return count($values);
    }

    public function describe(mixed $document): mixed
    {
        return ['title' => 'described ' . $document->title];
    }
}
