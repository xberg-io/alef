# frozen_string_literal: true

require 'json'
require 'rbconfig'
require 'tmpdir'
require 'fileutils'
require 'sorbet-runtime'

build, classes = ARGV
library = Dir[File.join(build, '*.{dylib,so}')].fetch(0)
name = File.basename(library, '.*').delete_prefix('lib')
extension = File.join(Dir.mktmpdir, "#{name}.#{RbConfig::CONFIG.fetch('DLEXT')}")
FileUtils.cp(library, extension)
require extension
# The generated file also locates the extension of an installed gem; only its classes are needed. ~keep
source = File.read(classes)
variants = File.join(File.dirname(extension), 'variants.rb')
File.write(variants, source[source.index(/^module /)..])
load variants

def check(label, expected)
  actual = JSON.parse(yield)
  abort("FAIL #{label}: expected #{expected.inspect}, got #{actual.inspect}") unless actual == expected
rescue StandardError => e
  abort("FAIL #{label}: #{e.class}: #{e.message}")
end

check('unit', { 'type' => 'missing' }) { Sample.describe_key(Sample::KeyMissing.new) }
check('struct', { 'type' => 'secret', 'secret' => 'x' }) do
  Sample.describe_key(Sample::KeySecret.new(secret: 'x'))
end
check('renamed field', { 'type' => 'public_key_pem', 'PEM' => 'p', 'keyId' => nil }) do
  Sample.describe_key(Sample::KeyPublicKeyPem.new(pem_text: 'p', key_id: nil))
end
bundle = Sample::KeyBundle.new(
  key_labels: { 'a' => 'b' }, der_bytes: "\x01\xFF".b, power_level: :"high-power", extra_tags: ['t']
)
expected_bundle = {
  'type' => 'bundle', 'keyLabels' => { 'a' => 'b' }, 'derBytes' => [1, 255],
  'powerLevel' => 'high-power', 'extraTags' => ['t']
}
check('map, bytes and unit enum', expected_bundle) { Sample.describe_key(bundle) }
check('adjacent newtype', { 'kind' => 'Text', 'data' => 'hi' }) do
  Sample.describe_body(Sample::BodyText.new(value: 'hi'))
end
check('adjacent struct', { 'kind' => 'Sized', 'data' => { 'size' => 3 } }) do
  Sample.describe_body(Sample::BodySized.new(size: 3))
end
check('nested in a hash', { 'keys' => [{ 'type' => 'secret', 'secret' => 'n' }] }) do
  Sample.describe_ring({ keys: [Sample::KeySecret.new(secret: 'n')] })
end
limits = Sample::Limits.new(max_uses: 3)
limited = { 'type' => 'limited', 'max_uses' => 3 }
check('newtype holding a native struct', limited) do
  Sample.describe_key(Sample::KeyLimited.new(value: limits))
end
check('newtype holding a native struct, nested in a hash', { 'keys' => [limited] }) do
  Sample.describe_ring({ keys: [Sample::KeyLimited.new(value: limits)] })
end
check('adjacent newtype holding a native struct', { 'kind' => 'Bounded', 'data' => { 'max_uses' => 3 } }) do
  Sample.describe_body(Sample::BodyBounded.new(value: limits))
end
window = { 'type' => 'window', 'outer' => { 'max_uses' => 3 }, 'inner' => [{ 'max_uses' => 3 }] }
check('struct variant holding native structs', window) do
  Sample.describe_key(Sample::KeyWindow.new(outer: limits, inner: [limits]))
end
session = Sample::Session.new(id: 7, token: 'secret', nonce: 'once')
abort("FAIL to_json leaks a skipped field: #{session.to_json}") unless JSON.parse(session.to_json) == { 'id' => 7 }
abort('FAIL the getter lost the skipped field') unless session.token == 'secret'
resumed = { 'type' => 'resumed', 'id' => 7 }
check('skipped field, direct', resumed) { Sample.describe_key(Sample::KeyResumed.new(value: session)) }
check('skipped field, nested in a hash', { 'keys' => [resumed] }) do
  Sample.describe_ring({ keys: [Sample::KeyResumed.new(value: session)] })
end
token = Sample.token_of(Sample::KeyResumed.new(value: session))
abort("FAIL a direct variant dropped the skipped field: #{token.inspect}") unless token == 'secret'
abort('FAIL the getter lost a write-only field') unless session.nonce == 'once'
kept = Sample.secrets_of(Sample::KeyResumed.new(value: session))
abort("FAIL a direct variant dropped a write-only field: #{kept.inspect}") unless kept == 'once'

login = Sample::Login.new(id: 9, secret: 'hunter2')
abort("FAIL to_json leaks a write-only field: #{login.to_json}") unless JSON.parse(login.to_json) == { 'id' => 9 }
check('write-only field, direct', { 'type' => 'fresh', 'id' => 9 }) do
  Sample.describe_key(Sample::KeyFresh.new(value: login))
end
kept = Sample.secrets_of(Sample::KeyFresh.new(value: login))
abort("FAIL a direct variant dropped a required write-only field: #{kept.inspect}") unless kept == 'hunter2'
poll = Sample::Poll.new(id: 3, timeout: 5)
abort("FAIL a skipped timeout serialized: #{poll.to_json}") unless JSON.parse(poll.to_json) == { 'id' => 3 }
abort('FAIL a skipped timeout is unreadable') unless Sample.describe_poll({ id: 3 }) == 3

signed = Sample::KeySigned.new(id: 4, cache: 'warm', proof: 'sig', pin: '1234')
shown = JSON.parse(signed.to_json)
abort("FAIL a variant leaks unwritten fields: #{shown}") unless shown == { 'type' => 'signed', 'id' => 4 }
check('variant with unwritten fields', { 'type' => 'signed', 'id' => 4 }) { Sample.describe_key(signed) }
kept = Sample.signature_of(signed)
abort("FAIL a direct variant lost its write-only fields: #{kept.inspect}") unless kept == '/sig/1234'
kept = Sample.signature_of({ type: 'signed', id: 4, proof: 'sig', pin: '1234' })
abort("FAIL input lost its write-only fields: #{kept.inspect}") unless kept == '/sig/1234'
{ KeyResumed: session, KeyFresh: login }.each do |name, payload|
  key = Sample.const_get(name).new(value: payload)
  expected = name == :KeyResumed ? 'once' : 'hunter2'
  kept = Sample.chain_secrets({ ring: { keys: [key] } })
  abort("FAIL #{name} nested in hashes lost its value: #{kept.inspect}") unless kept == expected
end
ring = Sample::Ring.new(keys: [signed, Sample::KeyFresh.new(value: login)])
[{ ring: { keys: [signed, Sample::KeyFresh.new(value: login)] } }, { ring: ring }].each do |input|
  kept = Sample.chain_secrets(input)
  abort("FAIL nested input lost write-only values: #{kept.inspect}") unless kept == 'sig/1234,hunter2'
end
[signed.to_json, ring.to_json, JSON.generate({ keys: [signed] }), login.to_json].each do |shown|
  abort("FAIL public JSON leaks after input conversion: #{shown}") if shown.match?(/1234|hunter2|"sig"/)
end
written = [Sample.sealed_vault, Sample.private_parcel, Sample.hidden_loose]
abort("FAIL a write-only newtype variant was written: #{written}") if written.to_s.match?(/hunter|4321/)
safe = Sample::Safe.new(vault: { Sealed: 'hunter3' }, parcel: { kind: 'Private', data: 'hunter4' }, loose: 4321)
shown = JSON.parse(safe.to_json)
expected = { 'vault' => 'Sealed', 'parcel' => { 'kind' => 'Private' }, 'loose' => nil }
abort("FAIL a DTO writes write-only newtype variants: #{shown}") unless shown == expected
kept = Sample.open_chest({ safe: safe })
abort("FAIL input lost write-only newtype variants: #{kept}") unless kept == 'hunter3/hunter4/4321'
puts 'PASS'
