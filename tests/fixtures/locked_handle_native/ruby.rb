require_relative "sample_core_rb"

counter = SampleCore.open
pending = Thread.new { counter.add_async }
sleep(0.3)
begin
  counter.current
  abort("a synchronous method waited for the async call")
rescue RuntimeError => e
  abort(e.message) unless e.message.include?("busy")
end

abort("add") unless pending.value == 1
abort("current") unless counter.current == 1
puts("ok")
