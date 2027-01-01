# Twine Python external client

This dependency-free example calls the versioned Twine adapter contract over
HTTP/JSON. It sends an idempotency key, API version, retry policy, and typed
command envelope, then records a redacted audit entry for success or failure.

```python
from twine_external_client import AdapterRequest, ApiVersion, TwineClient

client = TwineClient.from_url("http://127.0.0.1:3000")
response = client.submit(
    AdapterRequest(
        api_version=ApiVersion(major=1, minor=0),
        idempotency_key="example-1",
        command={"schema_version": 1, "command_id": "command-1"},
    )
)
```

The reference package has no signing, transaction, wallet, or live-funds
operation. A bearer token, when configured, is held only in memory and is not
included in audit records.

Run its tests from the repository root:

```bash
PYTHONPATH=examples/python_client/src \
  python3 -m unittest discover -s examples/python_client/tests -v
```
