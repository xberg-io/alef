# frozen_string_literal: true

require 'json'
require_relative 'sample_core_rb'

def raises(pattern)
  yield
rescue ArgumentError, TypeError, RuntimeError => e
  abort("unexpected message: #{e.message}") unless e.message.match?(pattern)
else
  abort("expected an error matching #{pattern.inspect}")
end

# The `turbo` feature is off, so neither enum has its gated variant.
abort('fast') unless SampleCore.run(:Fast) == :Fast
raises(/Turbo/) { SampleCore.run(:Turbo) }
raises(/sphere|Shape/) { SampleCore.reshape({ kind: 'sphere', radius: 1 }.to_json) }
puts 'ok'
