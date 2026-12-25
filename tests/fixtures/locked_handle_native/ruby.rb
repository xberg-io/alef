# frozen_string_literal: true

require_relative 'sample_core_rb'

counter = SampleCore.open
pending = Thread.new { counter.add_async }
sleep(0.001) until SampleCore.held
begin
  counter.current
  abort('a synchronous method waited for the async call')
rescue RuntimeError => e
  abort(e.message) unless e.message.include?('busy')
end

other = SampleCore.open
[-> { other.plus(counter) }, -> { other.absorb(counter) }, -> { SampleCore.peek(counter) }].each do |call|
  call.call
  abort('a synchronous call waited for the async call')
rescue RuntimeError => e
  abort(e.message) unless e.message.include?('busy')
end

SampleCore.release
abort('add') unless pending.value == 1
abort('current') unless counter.current == 1
abort('plus') unless counter.plus(counter) == 101 && counter.plus(other) == 100
abort('peek') unless SampleCore.peek(counter) == 1
begin
  counter.absorb(counter)
  abort('a handle absorbed itself')
rescue RuntimeError => e
  abort(e.message) unless e.message.include?('called on')
end

puts('ok')
