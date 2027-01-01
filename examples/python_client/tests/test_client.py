import json
import unittest

from twine_external_client import (
    AdapterRequest,
    ApiVersion,
    ClientError,
    RetryPolicy,
    TwineClient,
)


class FixtureTransport:
    def __init__(self, status=200, payload=None, error=None):
        self.status = status
        self.payload = payload
        self.error = error
        self.calls = []

    def post(self, path, body, headers, timeout_seconds):
        self.calls.append((path, json.loads(body), headers, timeout_seconds))
        if self.error is not None:
            raise self.error
        return self.status, json.dumps(self.payload).encode()


def request():
    return AdapterRequest(
        api_version=ApiVersion(1, 0),
        idempotency_key="order-1",
        retry_policy=RetryPolicy(max_attempts=2, backoff_millis=25),
        command={"schema_version": 1, "command_id": "cmd-1"},
    )


class TwineClientTests(unittest.TestCase):
    def test_invalid_request_identity_is_rejected_before_transport(self):
        transport = FixtureTransport(
            payload={"api_version": {"major": 1, "minor": 0}, "event": {}}
        )
        client = TwineClient(transport)

        with self.assertRaisesRegex(ClientError, "invalid_request"):
            client.submit(
                AdapterRequest(
                    api_version=ApiVersion(1, 0),
                    idempotency_key="",
                    command={},
                )
            )

        self.assertEqual(transport.calls, [])
        self.assertEqual(client.audit_log[0]["outcome"], "invalid_request")

    def test_retry_backoff_is_bounded_before_transport(self):
        transport = FixtureTransport()
        client = TwineClient(transport)

        with self.assertRaisesRegex(ClientError, "invalid_retry_policy"):
            client.submit(
                AdapterRequest(
                    api_version=ApiVersion(1, 0),
                    idempotency_key="order-1",
                    command={},
                    retry_policy=RetryPolicy(max_attempts=1, backoff_millis=60_001),
                )
            )

        self.assertEqual(transport.calls, [])

    def test_invalid_retry_policy_is_rejected_before_transport(self):
        transport = FixtureTransport()
        client = TwineClient(transport)

        with self.assertRaisesRegex(ClientError, "invalid_retry_policy"):
            client.submit(
                AdapterRequest(
                    api_version=ApiVersion(1, 0),
                    idempotency_key="order-1",
                    command={},
                    retry_policy=RetryPolicy(max_attempts=0),
                )
            )

        self.assertEqual(transport.calls, [])

    def test_submit_uses_versioned_json_contract_and_records_audit(self):
        transport = FixtureTransport(
            payload={"api_version": {"major": 1, "minor": 0}, "event": {"type": "accepted"}}
        )
        client = TwineClient(transport, timeout_seconds=2, bearer_token="secret")

        response = client.submit(request())

        self.assertEqual(response["event"]["type"], "accepted")
        path, body, headers, timeout = transport.calls[0]
        self.assertEqual(path, "/v1/adapters/submit")
        self.assertEqual(body["idempotency_key"], "order-1")
        self.assertEqual(headers["X-Twine-Api-Version"], "1.0")
        self.assertEqual(headers["Authorization"], "Bearer secret")
        self.assertEqual(timeout, 2)
        self.assertEqual(client.audit_log[0]["outcome"], "success")
        self.assertEqual(client.audit_log[0]["attempts"], 1)
        self.assertNotIn("secret", json.dumps(client.audit_log))

    def test_malformed_success_response_is_explicit_and_audited(self):
        transport = FixtureTransport(payload={"event": {}})
        client = TwineClient(transport)

        with self.assertRaisesRegex(ClientError, "malformed_response"):
            client.submit(request())

        self.assertEqual(client.audit_log[0]["outcome"], "malformed_response")

    def test_wire_failures_preserve_retryability_and_audit_identity(self):
        transport = FixtureTransport(
            status=503,
            payload={"error": "service unavailable", "code": "unavailable"},
        )
        client = TwineClient(transport)

        with self.assertRaises(ClientError) as raised:
            client.submit(request())

        self.assertTrue(raised.exception.retryable)
        self.assertEqual(raised.exception.code, "unavailable")
        self.assertEqual(client.audit_log[0]["idempotency_key"], "order-1")

    def test_transport_timeout_is_not_hidden(self):
        transport = FixtureTransport(
            error=ClientError("timeout", "HTTP request timed out", retryable=True)
        )
        client = TwineClient(transport, timeout_seconds=0.5)

        with self.assertRaises(ClientError) as raised:
            client.submit(request())

        self.assertTrue(raised.exception.retryable)
        self.assertEqual(client.audit_log[0]["outcome"], "timeout")


if __name__ == "__main__":
    unittest.main()
