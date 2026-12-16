defprotocol Jason.Encoder do
  def encode(value, opts)
end

defimpl Jason.Encoder, for: Map do
  def encode(value, _opts), do: value
end

defimpl Jason.Encoder, for: BitString do
  def encode(value, _opts), do: value
end

defimpl Jason.Encoder, for: Integer do
  def encode(value, _opts), do: value
end

defimpl Jason.Encoder, for: List do
  def encode(value, _opts), do: value
end

defimpl Jason.Encoder, for: Atom do
  def encode(value, _opts), do: value
end

Code.compile_file(hd(System.argv()))

explicit_nil = Jason.Encoder.encode(struct(AlefOracle.Config, timeout_secs: nil), [])
unless Map.has_key?(explicit_nil, :timeout_secs) and Map.fetch!(explicit_nil, :timeout_secs) == nil do
  raise "explicit nil on a marker field must stay as a key with nil, got: #{inspect(explicit_nil)}"
end

required_nil = Jason.Encoder.encode(struct(AlefOracle.Config, required_count: nil), [])
unless Map.has_key?(required_nil, :required_count) and Map.fetch!(required_nil, :required_count) == nil do
  raise "explicit nil on a non-marker required field must not be dropped, got: #{inspect(required_nil)}"
end

defaults = Jason.Encoder.encode(struct(AlefOracle.Config), [])
unless defaults == %{required_count: 7} do
  raise "unset marker fields must be dropped while concrete defaults remain, got: #{inspect(defaults)}"
end

kept = Jason.Encoder.encode(struct(AlefOracle.Config, timeout_secs: 5, maybe_name: "x"), [])
unless Map.fetch!(kept, :timeout_secs) == 5 and Map.fetch!(kept, :maybe_name) == "x" do
  raise "present values must be preserved, got: #{inspect(kept)}"
end

IO.puts("JASON_ENCODER_OK")
