import json

import sample

defaults = {"algorithm": "HS256", "framing": "text/plain", "mode": "content-only", "shape": "KeyValue"}
options = sample.Options()
spelled = {name: getattr(options, name) for name in defaults}
assert spelled == defaults, spelled
assert json.loads(sample.describe(options)) == defaults

chosen = sample.Options(framing="application/octet-stream", mode="full-page", shape="Array")
assert json.loads(sample.describe(chosen)) == {
    "algorithm": "HS256",
    "framing": "application/octet-stream",
    "mode": "full-page",
    "shape": "Array",
}

message = ""
try:
    sample.describe(sample.Options(framing="nope"))
except ValueError as error:
    message = str(error)
assert "Framing" in message, message
