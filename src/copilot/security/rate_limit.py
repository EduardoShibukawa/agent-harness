"""Thread-safe in-memory Token-Bucket rate limiter (SPEC-005, ATR-L03)."""

from __future__ import annotations

import math
import threading
import time
from dataclasses import dataclass


@dataclass
class _Bucket:
    tokens: float
    last_refill: float


class TokenBucketRateLimiter:
    """Per-(client_ip, customer_id) token-bucket limiter."""

    def __init__(self, requests_per_minute: int = 120, burst_capacity: int | None = None) -> None:
        self.requests_per_minute = max(1, requests_per_minute)
        self.capacity = float(burst_capacity if burst_capacity is not None else self.requests_per_minute)
        self.refill_per_sec = self.requests_per_minute / 60.0
        self._buckets: dict[tuple[str, str], _Bucket] = {}
        self._lock = threading.Lock()

    def configure(self, requests_per_minute: int, burst_capacity: int | None = None) -> None:
        with self._lock:
            self.requests_per_minute = max(1, requests_per_minute)
            self.capacity = float(burst_capacity if burst_capacity is not None else self.requests_per_minute)
            self.refill_per_sec = self.requests_per_minute / 60.0
            self._buckets.clear()

    def reset(self) -> None:
        with self._lock:
            self._buckets.clear()

    def consume(self, key: tuple[str, str], tokens: float = 1.0) -> tuple[bool, int]:
        """Attempt to consume tokens. Returns (allowed, retry_after_seconds)."""
        now = time.monotonic()
        with self._lock:
            bucket = self._buckets.get(key)
            if bucket is None:
                bucket = _Bucket(tokens=self.capacity, last_refill=now)
                self._buckets[key] = bucket
            else:
                elapsed = max(0.0, now - bucket.last_refill)
                bucket.tokens = min(self.capacity, bucket.tokens + elapsed * self.refill_per_sec)
                bucket.last_refill = now

            if bucket.tokens >= tokens:
                bucket.tokens -= tokens
                return True, 0

            deficit = tokens - bucket.tokens
            retry_after = max(1, math.ceil(deficit / self.refill_per_sec))
            return False, retry_after
