# frozen_string_literal: true

require 'json'
require_relative 'sample_core_rb'

def raises(kind, message)
  yield
rescue kind => e
  abort "#{e.class}: #{e.message}" unless e.message.include?(message)
else
  abort "no #{kind} raised for #{message}"
end

raises(ArgumentError, "missing required parameter 'name'") { SampleCore.join(nil, nil) }
raises(ArgumentError, "missing required parameter 'size'") { SampleCore.join_later(nil, 'a') }
raises(ArgumentError, "missing required parameter 'names'") { SampleCore.join_lists(nil, nil) }
abort 'join' unless SampleCore.join({}, nil, 'a', nil, 1) == 'a'
abort 'join_later' unless SampleCore.join_later('p', 'a', 1) == 'a'
abort 'join_lists' unless SampleCore.join_lists({}, nil, %w[a b]) == 2

counter = SampleCore.open_counter
raises(ArgumentError, "missing required parameter 'label'") { counter.bump(1, nil) }
abort 'add' unless counter.add_async.zero?
abort 'current' unless counter.current.zero?
abort 'bump' unless counter.bump(nil, 'x').zero?
puts 'ok'
