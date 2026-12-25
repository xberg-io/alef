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

SampleCore.release
abort('add') unless pending.value == 1
abort('current') unless counter.current == 1
puts('ok')
