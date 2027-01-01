# frozen_string_literal: true

require_relative 'sample_core_rb'

counter = SampleCore.open
pending = Thread.new { counter.add_async }
sleep(0.001) until SampleCore.held

other = SampleCore.open
target = SampleCore.open
waiters = [
  -> { counter.current },
  -> { other.plus(counter) },
  -> { target.absorb(counter) },
  -> { SampleCore.peek(counter) }
].map do |call|
  Thread.new do
    call.call
  rescue RuntimeError => e
    e.message
  end
end
sleep(0.2)
abort('a synchronous call did not wait for the async call') unless waiters.all?(&:alive?)

SampleCore.release
abort('add') unless pending.value == 1
current, plus, _, peek = waiters.map(&:value)
abort("waiters: #{[current, plus, peek, target.current]}") unless [current, plus, peek, target.current] == [1, 1, 1, 1]
abort('plus') unless counter.plus(counter) == 101 && counter.plus(other) == 100
begin
  counter.absorb(counter)
  abort('a handle absorbed itself')
rescue RuntimeError => e
  abort(e.message) unless e.message.include?('called on')
end

puts('ok')
