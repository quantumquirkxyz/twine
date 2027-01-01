"""Small, dependency-free client for Twine's HTTP/JSON adapter boundary."""

from __future__ import annotations

from dataclasses import asdict, dataclass
import json
from time import monotonic
from time import sleep
from typing import Any, Protocol
from urllib.error import HTTPError, URLError
from urllib.request import Request, urlopen


SUBMIT_PATH = "/v1/adapters/submit"
MAX_RESPONSE_BYTES = 1_048_576
MAX_RETRY_ATTEMPTS = 100
MAX_BACKOFF_MILLIS = 60_000


@dataclass(frozen=True)
class ApiVersion:
    major: int = 1
    minor: int = 0

    def __post_init__(self) -> None:
        if self.major < 0 or self.minor < 0:
            raise ValueError("API version components must be non-negative")


@dataclass(frozen=True)
class VersionRange:
    minimum: ApiVersion
    maximum: ApiVersion

    def __post_init__(self) -> None:
        if self.minimum.major != self.maximum.major:
            raise ValueError("version range must use one major version")
        if self.minimum.minor > self.maximum.minor:
            raise ValueError("version range minimum must not exceed maximum")

    def supports(self, version: ApiVersion) -> bool:
        return (
            version.major == self.minimum.major
            and self.minimum.minor <= version.minor <= self.maximum.minor
        )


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
                body = response.read(MAX_RESPONSE_BYTES + 1)
                if len(body) > MAX_RESPONSE_BYTES:
                    error = ClientError("response_too_large", "HTTP response exceeds size limit")
                    error.http_status = response.status
                    raise error
                return response.status, body
        except HTTPError as error:
            body = error.read(MAX_RESPONSE_BYTES + 1)
            if len(body) > MAX_RESPONSE_BYTES:
                client_error = ClientError(
                    "response_too_large", "HTTP error response exceeds size limit"
                )
                client_error.http_status = error.code
                raise client_error
            return error.code, body
        except TimeoutError as error:
            raise ClientError("timeout", "HTTP request timed out", retryable=True) from error
        except URLError as error:
            reason = str(error.reason)
            if "timed out" in reason.lower():
                raise ClientError("timeout", "HTTP request timed out", retryable=True) from error
            raise ClientError("transport_unavailable", reason, retryable=True) from error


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
        supported_versions: VersionRange = VersionRange(ApiVersion(), ApiVersion()),
    ) -> None:
        if timeout_seconds <= 0:
            raise ValueError("timeout_seconds must be positive")
        self._transport = transport
        self._timeout_seconds = timeout_seconds
        self._bearer_token = bearer_token
        self._supported_versions = supported_versions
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
        attempts_made = 0
        try:
            if not request.idempotency_key.strip():
                raise ClientError("invalid_request", "idempotency_key must not be empty")
            if (
                request.retry_policy.max_attempts < 1
                or request.retry_policy.max_attempts > MAX_RETRY_ATTEMPTS
                or request.retry_policy.backoff_millis < 0
                or request.retry_policy.backoff_millis > MAX_BACKOFF_MILLIS
            ):
                raise ClientError(
                    "invalid_retry_policy",
                    "retry policy is outside the supported bounds",
                )
            if not self._supported_versions.supports(request.api_version):
                raise ClientError("unsupported_version", "request API version is not supported")
            body = json.dumps(request.to_wire(), separators=(",", ":")).encode("utf-8")
            headers = {
                "Accept": "application/json",
                "Content-Type": "application/json",
                "X-Twine-Api-Version": f"{request.api_version.major}.{request.api_version.minor}",
            }
            if self._bearer_token is not None:
                headers["Authorization"] = f"Bearer {self._bearer_token}"

            attempts = max(1, request.retry_policy.max_attempts)
            for attempt in range(attempts):
                attempts_made = attempt + 1
                try:
                    status, raw_response = self._transport.post(
                        SUBMIT_PATH, body, headers, self._timeout_seconds
                    )
                    if len(raw_response) > MAX_RESPONSE_BYTES:
                        error = ClientError("response_too_large", "HTTP response exceeds size limit")
                        error.http_status = status
                        raise error
                    if status in {429, 503} and attempt + 1 < attempts:
                        self._raise_wire_error(status, self._decode_json(raw_response, status))
                    break
                except ClientError as error:
                    if not error.retryable or attempt + 1 == attempts:
                        raise
                    sleep(request.retry_policy.backoff_millis / 1000)
            payload = self._decode_json(raw_response, status)
            if status >= 400:
                self._raise_wire_error(status, payload)
            if not isinstance(payload, dict) or "api_version" not in payload or "event" not in payload:
                raise ClientError("malformed_response", "success response is missing api_version or event")
            try:
                response_version = ApiVersion(**payload["api_version"])
            except (TypeError, KeyError) as error:
                raise ClientError("malformed_response", "response api_version is invalid") from error
            if not self._supported_versions.supports(response_version):
                raise ClientError("unsupported_version", "server returned an incompatible API version")
            self._record_audit(request, "success", status, started, attempts_made)
            return payload
        except ClientError as error:
            self._record_audit(
                request,
                error.code,
                getattr(error, "http_status", None),
                started,
                attempts_made,
            )
            raise
        except Exception as error:
            self._record_audit(request, "transport_error", None, started, attempts_made)
            raise ClientError("transport_error", "HTTP transport failed", retryable=True) from error

    @staticmethod
    def _decode_json(raw_response: bytes, status: int | None = None) -> Any:
        try:
            return json.loads(raw_response)
        except (UnicodeDecodeError, json.JSONDecodeError) as error:
            client_error = ClientError("malformed_response", "server returned invalid JSON")
            client_error.http_status = status
            raise client_error from error

    def _raise_wire_error(self, status: int, payload: Any) -> None:
        if not isinstance(payload, dict):
            raise ClientError("malformed_response", f"HTTP {status} error is not a JSON object")
        code = payload.get("code")
        message = payload.get("error")
        if not isinstance(code, str) or not isinstance(message, str):
            raise ClientError("malformed_response", f"HTTP {status} error is missing code or error")
        error = ClientError(
            code,
            message,
            retryable=code in {"rate_limited", "unavailable"} or status == 429,
        )
        error.http_status = status
        raise error

    def _record_audit(
        self,
        request: AdapterRequest,
        outcome: str,
        status: int | None,
        started: float,
        attempts: int,
    ) -> None:
        self.audit_log.append(
            {
                "api_version": asdict(request.api_version),
                "idempotency_key": request.idempotency_key,
                "outcome": outcome,
                "http_status": status,
                "attempts": attempts,
                "duration_millis": round((monotonic() - started) * 1000, 3),
            }
        )
