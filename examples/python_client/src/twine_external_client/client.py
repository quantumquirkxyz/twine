"""Small, dependency-free client for Twine's HTTP/JSON adapter boundary."""

from __future__ import annotations

from dataclasses import asdict, dataclass
import json
from time import monotonic
from typing import Any, Protocol
from urllib.error import HTTPError, URLError
from urllib.request import Request, urlopen


SUBMIT_PATH = "/v1/adapters/submit"


@dataclass(frozen=True)
class ApiVersion:
    major: int = 1
    minor: int = 0


@dataclass(frozen=True)
class RetryPolicy:
    max_attempts: int = 1
    backoff_millis: int = 0


@dataclass(frozen=True)
class AdapterRequest:
    api_version: ApiVersion
    idempotency_key: str
    command: dict[str, Any]
    retry_policy: RetryPolicy = RetryPolicy()

    def to_wire(self) -> dict[str, Any]:
        return {
            "api_version": asdict(self.api_version),
            "idempotency_key": self.idempotency_key,
            "retry_policy": asdict(self.retry_policy),
            "command": self.command,
        }


class HttpTransport(Protocol):
    def post(
        self, path: str, body: bytes, headers: dict[str, str], timeout_seconds: float
    ) -> tuple[int, bytes]:
        """Return an HTTP status and body, or raise a transport exception."""


class UrllibTransport:
    def __init__(self, base_url: str) -> None:
        self._base_url = base_url.rstrip("/")

    def post(
        self, path: str, body: bytes, headers: dict[str, str], timeout_seconds: float
    ) -> tuple[int, bytes]:
        request = Request(
            self._base_url + path,
            data=body,
            headers=headers,
            method="POST",
        )
        try:
            with urlopen(request, timeout=timeout_seconds) as response:
                return response.status, response.read()
        except HTTPError as error:
            return error.code, error.read()
        except URLError as error:
            raise ClientError("transport_unavailable", str(error.reason), retryable=True) from error
        except TimeoutError as error:
            raise ClientError("timeout", "HTTP request timed out", retryable=True) from error


class ClientError(Exception):
    """A safe, auditable client failure; secrets are never included."""

    def __init__(self, code: str, message: str, *, retryable: bool = False) -> None:
        super().__init__(f"{code}: {message}")
        self.code = code
        self.message = message
        self.retryable = retryable


class TwineClient:
    def __init__(
        self,
        transport: HttpTransport,
        *,
        timeout_seconds: float = 5.0,
        bearer_token: str | None = None,
    ) -> None:
        if timeout_seconds <= 0:
            raise ValueError("timeout_seconds must be positive")
        self._transport = transport
        self._timeout_seconds = timeout_seconds
        self._bearer_token = bearer_token
        self.audit_log: list[dict[str, Any]] = []

    @classmethod
    def from_url(
        cls,
        base_url: str,
        *,
        timeout_seconds: float = 5.0,
        bearer_token: str | None = None,
    ) -> "TwineClient":
        return cls(
            UrllibTransport(base_url),
            timeout_seconds=timeout_seconds,
            bearer_token=bearer_token,
        )

    def submit(self, request: AdapterRequest) -> dict[str, Any]:
        started = monotonic()
        body = json.dumps(request.to_wire(), separators=(",", ":")).encode("utf-8")
        headers = {
            "Accept": "application/json",
            "Content-Type": "application/json",
            "X-Twine-Api-Version": f"{request.api_version.major}.{request.api_version.minor}",
        }
        if self._bearer_token is not None:
            headers["Authorization"] = f"Bearer {self._bearer_token}"

        try:
            status, raw_response = self._transport.post(
                SUBMIT_PATH, body, headers, self._timeout_seconds
            )
            payload = self._decode_json(raw_response)
            if status >= 400:
                self._raise_wire_error(status, payload)
            if not isinstance(payload, dict) or "api_version" not in payload or "event" not in payload:
                raise ClientError("malformed_response", "success response is missing api_version or event")
            self._record_audit(request, "success", status, started)
            return payload
        except ClientError as error:
            self._record_audit(request, error.code, None, started)
            raise

    @staticmethod
    def _decode_json(raw_response: bytes) -> Any:
        try:
            return json.loads(raw_response)
        except (UnicodeDecodeError, json.JSONDecodeError) as error:
            raise ClientError("malformed_response", "server returned invalid JSON") from error

    def _raise_wire_error(self, status: int, payload: Any) -> None:
        if not isinstance(payload, dict):
            raise ClientError("malformed_response", f"HTTP {status} error is not a JSON object")
        code = payload.get("code")
        message = payload.get("error")
        if not isinstance(code, str) or not isinstance(message, str):
            raise ClientError("malformed_response", f"HTTP {status} error is missing code or error")
        raise ClientError(
            code,
            message,
            retryable=code in {"rate_limited", "unavailable"} or status == 429,
        )

    def _record_audit(
        self, request: AdapterRequest, outcome: str, status: int | None, started: float
    ) -> None:
        self.audit_log.append(
            {
                "api_version": asdict(request.api_version),
                "idempotency_key": request.idempotency_key,
                "outcome": outcome,
                "http_status": status,
                "duration_millis": round((monotonic() - started) * 1000, 3),
            }
        )
