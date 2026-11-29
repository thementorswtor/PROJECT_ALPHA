"""Rate limits, the daily spend and the answer cache, in one SQLite file (a Docker volume).

Privacy: the client IP and the install_id are only stored as salted SHA-256 hashes, with a salt
that is replaced every UTC day (the old salt is deleted, so yesterday's hashes cannot be linked to
anything). The cache stores the hash of the normalized input and the answer, never the hardware.
"""

from __future__ import annotations

import hashlib
import ipaddress
import json
import secrets
import sqlite3
import threading
import time
from dataclasses import dataclass
from datetime import datetime, timedelta, timezone
from pathlib import Path

from . import schemas


def utc_day(now: float | None = None) -> str:
    return datetime.fromtimestamp(now if now is not None else time.time(), timezone.utc).strftime("%Y-%m-%d")


def seconds_to_midnight(now: float | None = None) -> int:
    t = datetime.fromtimestamp(now if now is not None else time.time(), timezone.utc)
    nxt = (t + timedelta(days=1)).replace(hour=0, minute=0, second=0, microsecond=0)
    return max(1, int((nxt - t).total_seconds()))


def ip_key(ip: str) -> str:
    """IPv4 as is; IPv6 by its /64 (one connection usually owns the whole /64)."""
    try:
        addr = ipaddress.ip_address(ip)
    except ValueError:
        return ip
    if isinstance(addr, ipaddress.IPv6Address):
        if addr.ipv4_mapped:
            return str(addr.ipv4_mapped)
        return str(ipaddress.IPv6Network((addr, 64), strict=False))
    return str(addr)


def _r(x: float, step: float) -> float:
    return round(round(x / step) * step, 2)


def cache_key(req: schemas.RecommendRequest, model: str, extra: str) -> str:
    """SHA-256 of the normalized hardware + current settings + the history's exit reasons (and the
    model / prompt version / catalog, so a change there does not serve old answers)."""
    hw = req.hardware
    norm = {
        "hw": {
            "gpu": [" ".join(hw.gpu.name.lower().split()), hw.gpu.vendor.lower().strip(), _r(hw.gpu.vram_gb, 0.5), hw.gpu.rtx_generation, hw.gpu.driver.strip()],
            "ram": _r(hw.ram_gb, 1),
            "pagefile": _r(hw.pagefile_gb, 1),
            "cpu": [" ".join(hw.cpu.name.lower().split()), hw.cpu.cores, hw.cpu.logical, hw.cpu.avx2],
            "win": hw.windows_build.split(".")[0],
            "hags": hw.hags,
            "rebar": hw.rebar,
        },
        "cur": req.current.model_dump(mode="json"),
        "exits": [r.exit_reason for r in req.history],
        "lang": req.lang,
        "model": model,
        "extra": extra,
    }
    return hashlib.sha256(json.dumps(norm, sort_keys=True, separators=(",", ":")).encode()).hexdigest()


@dataclass
class Limits:
    per_install: int = 20
    per_ip: int = 20
    daily_budget_usd: float = 5.0
    cache_ttl_s: int = 7 * 24 * 3600


class Store:
    def __init__(self, path: str, limits: Limits):
        self.limits = limits
        if path != ":memory:":
            Path(path).parent.mkdir(parents=True, exist_ok=True)
        self.db = sqlite3.connect(path, check_same_thread=False, isolation_level=None, timeout=10)
        self.lock = threading.Lock()
        with self.lock:
            if path != ":memory:":
                self.db.execute("PRAGMA journal_mode=WAL")
            self.db.executescript(
                """
                CREATE TABLE IF NOT EXISTS salt (day TEXT PRIMARY KEY, salt BLOB NOT NULL);
                CREATE TABLE IF NOT EXISTS hits (
                    day TEXT NOT NULL, kind TEXT NOT NULL, key TEXT NOT NULL, count INTEGER NOT NULL,
                    PRIMARY KEY (day, kind, key));
                CREATE TABLE IF NOT EXISTS spend (day TEXT PRIMARY KEY, usd REAL NOT NULL, calls INTEGER NOT NULL);
                CREATE TABLE IF NOT EXISTS cache (key TEXT PRIMARY KEY, created REAL NOT NULL, response TEXT NOT NULL);
                """
            )

    # -- hashing -------------------------------------------------------------------------------

    def _salt(self, day: str) -> bytes:
        row = self.db.execute("SELECT salt FROM salt WHERE day = ?", (day,)).fetchone()
        if row:
            return row[0]
        s = secrets.token_bytes(32)
        self.db.execute("INSERT OR IGNORE INTO salt (day, salt) VALUES (?, ?)", (day, s))
        # Yesterday's salt goes away with yesterday's counters.
        self.db.execute("DELETE FROM salt WHERE day < ?", (day,))
        self.db.execute("DELETE FROM hits WHERE day < ?", (day,))
        return self.db.execute("SELECT salt FROM salt WHERE day = ?", (day,)).fetchone()[0]

    def _hash(self, day: str, kind: str, value: str) -> str:
        return hashlib.sha256(self._salt(day) + kind.encode() + b"\0" + value.encode()).hexdigest()

    # -- rate limits ---------------------------------------------------------------------------

    def take(self, install_id: str, ip: str, now: float | None = None, scope: str = "", per_install: int | None = None, per_ip: int | None = None) -> str | None:
        """Counts one request for the install and the IP, unless either is at its daily limit.
        Returns None when allowed, or "install" / "ip" (which limit was hit). `scope` keeps
        separate counters per endpoint ("" = /v1/recommend, "sessions" = /v1/sessions)."""
        day = utc_day(now)
        p_install = self.limits.per_install if per_install is None else per_install
        p_ip = self.limits.per_ip if per_ip is None else per_ip
        with self.lock:
            self.db.execute("BEGIN IMMEDIATE")
            try:
                keys = (
                    (scope + "install", "install", self._hash(day, "install", install_id), p_install),
                    (scope + "ip", "ip", self._hash(day, "ip", ip_key(ip)), p_ip),
                )
                for kind, label, key, limit in keys:
                    row = self.db.execute("SELECT count FROM hits WHERE day = ? AND kind = ? AND key = ?", (day, kind, key)).fetchone()
                    if row and row[0] >= limit:
                        self.db.execute("COMMIT")
                        return label
                for kind, _, key, _ in keys:
                    self.db.execute(
                        "INSERT INTO hits (day, kind, key, count) VALUES (?, ?, ?, 1) ON CONFLICT (day, kind, key) DO UPDATE SET count = count + 1",
                        (day, kind, key),
                    )
                self.db.execute("COMMIT")
                return None
            except BaseException:
                self.db.execute("ROLLBACK")
                raise

    def give_back(self, install_id: str, ip: str, now: float | None = None, scope: str = "") -> None:
        """Returns a counted request (the upstream call failed through no fault of the user)."""
        day = utc_day(now)
        with self.lock:
            for label, value in (("install", install_id), ("ip", ip_key(ip))):
                self.db.execute("UPDATE hits SET count = MAX(count - 1, 0) WHERE day = ? AND kind = ? AND key = ?", (day, scope + label, self._hash(day, label, value)))

    # -- spend ---------------------------------------------------------------------------------

    def spent_today(self, now: float | None = None) -> float:
        with self.lock:
            row = self.db.execute("SELECT usd FROM spend WHERE day = ?", (utc_day(now),)).fetchone()
        return float(row[0]) if row else 0.0

    def add_spend(self, usd: float, now: float | None = None) -> None:
        day = utc_day(now)
        with self.lock:
            self.db.execute(
                "INSERT INTO spend (day, usd, calls) VALUES (?, ?, 1) ON CONFLICT (day) DO UPDATE SET usd = usd + excluded.usd, calls = calls + 1",
                (day, max(0.0, usd)),
            )
            # Daily totals carry no personal data; keep three months for the owner's records.
            cutoff = utc_day((now if now is not None else time.time()) - 90 * 86400)
            self.db.execute("DELETE FROM spend WHERE day < ?", (cutoff,))

    def budget_left(self, now: float | None = None) -> float:
        return max(0.0, self.limits.daily_budget_usd - self.spent_today(now))

    # -- cache ---------------------------------------------------------------------------------

    def cache_get(self, key: str, now: float | None = None) -> dict | None:
        t = now if now is not None else time.time()
        with self.lock:
            row = self.db.execute("SELECT created, response FROM cache WHERE key = ?", (key,)).fetchone()
            if not row:
                return None
            if t - row[0] > self.limits.cache_ttl_s:
                self.db.execute("DELETE FROM cache WHERE key = ?", (key,))
                return None
        return json.loads(row[1])

    def cache_put(self, key: str, response: dict, now: float | None = None) -> None:
        t = now if now is not None else time.time()
        with self.lock:
            self.db.execute("INSERT OR REPLACE INTO cache (key, created, response) VALUES (?, ?, ?)", (key, t, json.dumps(response, ensure_ascii=False)))
            self.db.execute("DELETE FROM cache WHERE created < ?", (t - self.limits.cache_ttl_s,))

    def close(self) -> None:
        with self.lock:
            self.db.close()
