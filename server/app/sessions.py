"""Session reports (opt-in): the shape of POST /v1/sessions, the scrub check, storage in SQLite
(the log as a gzip blob), retention, deletion on request, and the aggregates the dashboard and
/v1/insights show.

Privacy: the install_id is stored as SHA-256 with a secret salt kept in a file under /data (stable,
so one install's sessions group together; never the daily-rotating limiter salt). No IP is stored
here. Rows older than RETENTION_DAYS are deleted.

Experiments: a report may carry an A/B experiment tag (the launcher's `--experiment <tag>`), as the
optional top-level `experiment` field or, from launchers that talk to an older server, as the
override VICTORY_AB_TAG=<tag>. Tagged sessions are kept out of the community numbers (the
dashboard's stats unless asked, /v1/insights and the recommend prompt): runs with effects left out
on purpose say nothing about what is stable for players. They have their own admin page."""

from __future__ import annotations

import gzip
import hashlib
import json
import math
import os
import re
import secrets
import sqlite3
import statistics
import threading
import time
from collections import Counter, defaultdict
from datetime import datetime, timezone
from pathlib import Path
from typing import Annotated, Any, Iterable, Literal
from uuid import UUID

from pydantic import AfterValidator, AwareDatetime, Field

from . import schemas
from .schemas import Strict

CONTROLLERS = ("xbox", "playstation", "generic", "keyboard", "none")
# An A/B experiment tag (launcher `--experiment`): lower-case letters, digits, '.', '_' and '-'.
EXPERIMENT = re.compile(r"^[a-z0-9._\-]{1,48}$")
# The override older launchers' reports carry the tag in (a VICTORY_* switch the runtime ignores).
EXPERIMENT_SWITCH = "VICTORY_AB_TAG"
# The experiments page's default reference tag.
EXPERIMENT_BASELINE = "fx-base"
# Ended in a problem (the "crash rate"); closed / menu_restart / suspended / unknown are not.
CRASH_KINDS = frozenset({"crash", "gpu_hung", "out_of_ram", "gpu_command"})

VRAM_CLASSES = ("≤6", "8", "10–12", "16", "20+")
RAM_CLASSES = ("8", "16", "32+")


def vram_class(gb: float) -> str:
    g = round(gb)
    if g <= 6:
        return "≤6"
    if g <= 9:
        return "8"
    if g <= 13:
        return "10–12"
    if g <= 18:
        return "16"
    return "20+"


def ram_class(gb: float) -> str:
    g = round(gb)
    if g <= 11:
        return "8"
    if g <= 23:
        return "16"
    return "32+"


# ---------------------------------------------------------------------------------------------
# Scrub check: the launcher scrubs user paths and personal data before sending; anything left is
# a scrubber bug, so it is rejected (422) to make it show up.
# ---------------------------------------------------------------------------------------------

_SOURCE_EXT = r"(?:c|h|cc|cpp|cxx|hpp|hh|rs|py|cs|js|ts|hlsl|hlsli|glsl|dll|exe|pdb|sys|log|txt|json|toml|ini|cfg|xml|bin|dat|pak|png|dds)"
_UNSCRUBBED = [
    (re.compile(r"\b[A-Za-z]:[\\/]"), "drive path"),
    (re.compile(r"\\Users\\", re.I), "user path"),
    (re.compile(r"/Users/", re.I), "user path"),
    (re.compile(r"/home/[^/\s]+", re.I), "user path"),
    (re.compile(r"\\\\[A-Za-z0-9._\-]+\\"), "network path"),
    (re.compile(r"[A-Za-z0-9._%+\-]+@[A-Za-z0-9\-]+(?:\.[A-Za-z0-9\-]+)*\.(?!" + _SOURCE_EXT + r"\b)[A-Za-z]{2,24}\b"), "email"),
]
_CONTROL = re.compile(r"[\x00-\x08\x0b-\x1f\x7f]")


def unscrubbed(text: str) -> str | None:
    """What personal data is left in a text (None: clean)."""
    for rx, what in _UNSCRUBBED:
        if rx.search(text):
            return what
    return None


def _scrubbed(text: str) -> str:
    if _CONTROL.search(text):
        raise ValueError("control characters are not allowed (tabs are)")
    what = unscrubbed(text)
    if what:
        raise ValueError(f"unscrubbed {what}")
    return text


def SText(max_len: int):
    return Annotated[str, Field(max_length=max_len), AfterValidator(_scrubbed)]


def _overrides(v: dict[str, str]) -> dict[str, str]:
    for k, val in v.items():
        if not schemas.SWITCH_NAME.match(k):
            raise ValueError(f"invalid switch name: {k[:80]!r}")
        if len(val) > 200:
            raise ValueError(f"value of {k} is longer than 200 characters")
        _scrubbed(val)
    return v


class SessionSettings(Strict):
    console: Literal[schemas.CONSOLES]
    dlss: Literal[schemas.DLSS]
    framegen: Literal[schemas.FRAMEGEN]
    ray_tracing: bool
    mip_drop: Literal[schemas.MIP_DROP]
    residency: Literal[schemas.RESIDENCY]
    keyboard_mouse: bool
    controller: Literal[CONTROLLERS]
    overrides: Annotated[dict[str, str], Field(max_length=200), AfterValidator(_overrides)] = {}
    # The Gráficos page (anisotropy, fps cap, VSync, effects left out): launchers from 0.2.5.
    graphics: schemas.CurrentGraphics | None = None


Fps = Annotated[float, Field(ge=0, le=10_000)]
Mb = Annotated[int, Field(ge=0, le=10_000_000)]


class SessionInfo(Strict):
    started_at: AwareDatetime
    duration_s: int = Field(ge=0, le=10_000_000)
    exit_reason: Literal[schemas.EXIT_KINDS]
    exit_code: int | None = Field(default=None, ge=-(2**31), le=2**32 - 1)
    avg_fps: Fps | None = None
    min_fps: Fps | None = None
    max_fps: Fps | None = None
    p1_low_fps: Fps | None = None
    frames: int = Field(default=0, ge=0, le=2**40)
    vram_budget_mb: Mb | None = None
    vram_peak_mb: Mb | None = None
    ram_free_min_mb: Mb | None = None
    budget_lines: Annotated[list[SText(300)], Field(max_length=50)] = []
    device_removed_code: Annotated[str, Field(pattern=r"^0x[0-9A-Fa-f]{1,16}$")] | None = None


class SessionLog(Strict):
    lines: Annotated[list[SText(500)], Field(max_length=4000)] = []
    truncated: bool = False


class SessionReport(Strict):
    install_id: UUID
    launcher_version: Annotated[str, Field(min_length=1, max_length=32, pattern=r"^[0-9A-Za-z.+_\-]+$")]
    runtime_commit: Annotated[str, Field(min_length=1, max_length=64, pattern=r"^[0-9A-Za-z.+_\-]+$")]
    lang: Literal[schemas.LANGS] = "pt-BR"
    hardware: schemas.Hardware
    settings: SessionSettings
    session: SessionInfo
    log: SessionLog = SessionLog()
    experiment: Annotated[str, Field(pattern=EXPERIMENT.pattern)] | None = None


def experiment_of(experiment: str | None, overrides: dict[str, str] | None) -> str | None:
    """The report's experiment tag: the field, else a valid VICTORY_AB_TAG override, else None."""
    if experiment and EXPERIMENT.match(experiment):
        return experiment
    tag = (overrides or {}).get(EXPERIMENT_SWITCH, "")
    return tag if isinstance(tag, str) and EXPERIMENT.match(tag) else None


def experiment_prefix(tag: str) -> str:
    """The family a tag belongs to: up to and including its first '-' (`fx-bloom-off` -> `fx-`)."""
    i = tag.find("-")
    return tag[: i + 1] if 0 < i < len(tag) - 1 else tag


class DeleteMine(Strict):
    install_id: UUID


# ---------------------------------------------------------------------------------------------
# Storage
# ---------------------------------------------------------------------------------------------

COLUMNS = (
    "id", "created_at", "day", "install_hash", "launcher_version", "runtime_commit", "lang",
    "gpu_name", "gpu_vendor", "vram_gb", "vram_class", "rtx_generation", "driver", "ram_gb", "ram_class", "pagefile_gb",
    "cpu_name", "cpu_cores", "cpu_logical", "avx2", "windows_build", "hags", "rebar",
    "console", "dlss", "framegen", "ray_tracing", "mip_drop", "residency", "keyboard_mouse", "controller", "combo", "experiment", "overrides",
    "started_at", "duration_s", "exit_reason", "exit_code", "avg_fps", "min_fps", "max_fps", "p1_low_fps", "frames",
    "vram_budget_mb", "vram_peak_mb", "ram_free_min_mb", "budget_lines", "device_removed_code", "log_lines", "log_truncated",
    "graphics", "fps_from_log",
)  # fmt: skip

# The runtime's once-a-second lines: "24.0 fps, 41.7 ms/frame (...)" and
# "frame times: 11 frames, median 71.4 ms, p95 132.9, p99 132.9, ...".
_FPS_LINE = re.compile(r"(\d+(?:\.\d+)?) fps,")
_FRAME_TIMES = re.compile(r"frame times: (\d+) frames,.*? p99 (\d+(?:\.\d+)?)")


def fps_from_log(lines: list[str]) -> dict[str, float | None]:
    """The fps a session's log shows when its report carried none (launchers up to 0.2.4 sent
    the report before reading the fps): average, lowest and highest of the `N fps` lines, and the
    1% low from the median p99 of the `frame times:` lines of 10 frames or more. Only what the log
    the launcher sent holds (its end and its warnings), so a part of the session."""
    fps: list[float] = []
    p99: list[float] = []
    for line in lines:
        m = _FPS_LINE.search(line)
        if m and float(m.group(1)) > 0:
            fps.append(float(m.group(1)))
        t = _FRAME_TIMES.search(line)
        if t and int(t.group(1)) >= 10 and float(t.group(2)) > 0:
            p99.append(float(t.group(2)))
    p99.sort()
    return {
        "avg_fps": round(sum(fps) / len(fps), 1) if fps else None,
        "min_fps": min(fps) if fps else None,
        "max_fps": max(fps) if fps else None,
        "p1_low_fps": round(1000 / p99[len(p99) // 2], 1) if p99 else None,
    }
# The CSV and the list leave out the install hash's full value and the JSON blobs stay as text.
CSV_COLUMNS = tuple(c for c in COLUMNS if c != "install_hash") + ("install",)


def combo_of(console: str, dlss: str, framegen: str, mip_drop: str) -> str:
    return f"{console}|{dlss}|{framegen}|{mip_drop}"


def load_salt(path: Path) -> bytes:
    """The secret salt for install hashes: made once (0600), then kept."""
    try:
        return bytes.fromhex(path.read_text().strip())
    except FileNotFoundError:
        pass
    path.parent.mkdir(parents=True, exist_ok=True)
    salt = secrets.token_hex(32)
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    with os.fdopen(fd, "w") as f:
        f.write(salt)
    return bytes.fromhex(salt)


class SessionStore:
    def __init__(self, path: str, salt_path: str | None = None, retention_days: float = 90):
        self.retention_s = retention_days * 86400
        self.salt = load_salt(Path(salt_path) if salt_path else Path(path).with_name("sessions.salt"))
        if path != ":memory:":
            Path(path).parent.mkdir(parents=True, exist_ok=True)
        self.db = sqlite3.connect(path, check_same_thread=False, isolation_level=None, timeout=10)
        self.db.row_factory = sqlite3.Row
        self.lock = threading.Lock()
        self.last_purge = 0.0
        cols = ",\n".join(f"{c} {'TEXT PRIMARY KEY' if c == 'id' else ''}" for c in COLUMNS)
        with self.lock:
            if path != ":memory:":
                self.db.execute("PRAGMA journal_mode=WAL")
            self.db.execute("PRAGMA foreign_keys=ON")
            self.db.execute(f"CREATE TABLE IF NOT EXISTS sessions ({cols})")
            self.db.execute("CREATE TABLE IF NOT EXISTS session_logs (id TEXT PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE, gz BLOB NOT NULL)")
            self._migrate()
            for c in ("gpu_name", "vram_class", "ram_class", "combo", "exit_reason", "avg_fps", "runtime_commit", "launcher_version", "created_at", "install_hash", "experiment"):
                self.db.execute(f"CREATE INDEX IF NOT EXISTS ix_sessions_{c} ON sessions ({c})")

    def _migrate(self) -> None:
        """Databases made before a column existed: the column added (ALTER TABLE), then filled.
        `experiment` is filled from the stored overrides' VICTORY_AB_TAG (reports sent before the
        server knew the field)."""
        have = {r[1] for r in self.db.execute("PRAGMA table_info(sessions)").fetchall()}
        for c in COLUMNS:
            if c not in have:
                self.db.execute(f"ALTER TABLE sessions ADD COLUMN {c}")
        todo = self.db.execute("SELECT id, overrides FROM sessions WHERE experiment IS NULL AND overrides LIKE ?", (f"%{EXPERIMENT_SWITCH}%",)).fetchall()
        for sid, raw in todo:
            try:
                tag = experiment_of(None, json.loads(raw or "{}"))
            except (ValueError, TypeError):
                tag = None
            if tag:
                self.db.execute("UPDATE sessions SET experiment = ? WHERE id = ?", (tag, sid))
        # Sessions stored with no fps (launchers up to 0.2.4): read from their stored log.
        for sid, gz in self.db.execute(
            "SELECT s.id, l.gz FROM sessions s JOIN session_logs l ON l.id = s.id WHERE s.avg_fps IS NULL AND s.fps_from_log IS NULL"
        ).fetchall():
            try:
                got = fps_from_log(gzip.decompress(gz).decode("utf-8", "replace").splitlines())
            except (OSError, EOFError):
                got = {"avg_fps": None}
            if got["avg_fps"] is not None:
                self.db.execute(
                    "UPDATE sessions SET avg_fps = ?, min_fps = ?, max_fps = ?, p1_low_fps = COALESCE(p1_low_fps, ?), fps_from_log = 1 WHERE id = ?",
                    (got["avg_fps"], got["min_fps"], got["max_fps"], got["p1_low_fps"], sid),
                )
            else:
                self.db.execute("UPDATE sessions SET fps_from_log = 0 WHERE id = ?", (sid,))

    def install_hash(self, install_id: str) -> str:
        return hashlib.sha256(self.salt + b"session-install\0" + str(install_id).lower().encode()).hexdigest()

    def add(self, r: SessionReport, now: float | None = None) -> str:
        t = time.time() if now is None else now
        self.maybe_purge(t)
        hw, st, se = r.hardware, r.settings, r.session
        sid = secrets.token_hex(8)
        row = {
            "id": sid,
            "created_at": t,
            "day": datetime.fromtimestamp(t, timezone.utc).strftime("%Y-%m-%d"),
            "install_hash": self.install_hash(str(r.install_id)),
            "launcher_version": r.launcher_version,
            "runtime_commit": r.runtime_commit,
            "lang": r.lang,
            "gpu_name": " ".join(hw.gpu.name.split()),
            "gpu_vendor": hw.gpu.vendor.strip(),
            "vram_gb": hw.gpu.vram_gb,
            "vram_class": vram_class(hw.gpu.vram_gb),
            "rtx_generation": hw.gpu.rtx_generation,
            "driver": hw.gpu.driver,
            "ram_gb": hw.ram_gb,
            "ram_class": ram_class(hw.ram_gb),
            "pagefile_gb": hw.pagefile_gb,
            "cpu_name": " ".join(hw.cpu.name.split()),
            "cpu_cores": hw.cpu.cores,
            "cpu_logical": hw.cpu.logical,
            "avx2": hw.cpu.avx2,
            "windows_build": hw.windows_build,
            "hags": hw.hags,
            "rebar": hw.rebar,
            "console": st.console,
            "dlss": st.dlss,
            "framegen": st.framegen,
            "ray_tracing": st.ray_tracing,
            "mip_drop": st.mip_drop,
            "residency": st.residency,
            "keyboard_mouse": st.keyboard_mouse,
            "controller": st.controller,
            "combo": combo_of(st.console, st.dlss, st.framegen, st.mip_drop),
            "experiment": experiment_of(r.experiment, st.overrides),
            "overrides": json.dumps(st.overrides, sort_keys=True),
            "started_at": se.started_at.astimezone(timezone.utc).isoformat().replace("+00:00", "Z"),
            "duration_s": se.duration_s,
            "exit_reason": se.exit_reason,
            "exit_code": se.exit_code,
            "avg_fps": se.avg_fps,
            "min_fps": se.min_fps,
            "max_fps": se.max_fps,
            "p1_low_fps": se.p1_low_fps,
            "frames": se.frames,
            "vram_budget_mb": se.vram_budget_mb,
            "vram_peak_mb": se.vram_peak_mb,
            "ram_free_min_mb": se.ram_free_min_mb,
            "budget_lines": json.dumps(se.budget_lines, ensure_ascii=False),
            "device_removed_code": se.device_removed_code.upper().replace("0X", "0x") if se.device_removed_code else None,
            "log_lines": len(r.log.lines),
            "log_truncated": r.log.truncated,
            "graphics": json.dumps(st.graphics.model_dump(), sort_keys=True) if st.graphics else None,
            "fps_from_log": 0,
        }
        if row["avg_fps"] is None or row["p1_low_fps"] is None:
            got = fps_from_log(r.log.lines)
            if row["avg_fps"] is None and got["avg_fps"] is not None:
                row.update(avg_fps=got["avg_fps"], min_fps=got["min_fps"], max_fps=got["max_fps"], fps_from_log=1)
            if row["p1_low_fps"] is None:
                row["p1_low_fps"] = got["p1_low_fps"]
        gz = gzip.compress("\n".join(r.log.lines).encode("utf-8"), compresslevel=6)
        with self.lock:
            self.db.execute("BEGIN IMMEDIATE")
            try:
                self.db.execute(f"INSERT INTO sessions ({','.join(COLUMNS)}) VALUES ({','.join('?' * len(COLUMNS))})", [row[c] for c in COLUMNS])
                self.db.execute("INSERT INTO session_logs (id, gz) VALUES (?, ?)", (sid, gz))
                self.db.execute("COMMIT")
            except BaseException:
                self.db.execute("ROLLBACK")
                raise
        return sid

    def delete_install(self, install_id: str) -> int:
        h = self.install_hash(install_id)
        with self.lock:
            cur = self.db.execute("DELETE FROM sessions WHERE install_hash = ?", (h,))
            return cur.rowcount

    def purge(self, now: float | None = None) -> int:
        t = time.time() if now is None else now
        with self.lock:
            cur = self.db.execute("DELETE FROM sessions WHERE created_at < ?", (t - self.retention_s,))
            self.last_purge = t
            return cur.rowcount

    def maybe_purge(self, now: float | None = None) -> None:
        t = time.time() if now is None else now
        if t - self.last_purge >= 3600:
            self.purge(t)

    def get(self, sid: str) -> dict | None:
        with self.lock:
            row = self.db.execute("SELECT * FROM sessions WHERE id = ?", (sid,)).fetchone()
        return dict(row) if row else None

    def log_text(self, sid: str) -> str | None:
        with self.lock:
            row = self.db.execute("SELECT gz FROM session_logs WHERE id = ?", (sid,)).fetchone()
        return gzip.decompress(row[0]).decode("utf-8") if row else None

    def rows(self, f: "Filters | None" = None, limit: int | None = None) -> list[dict]:
        where, args = (f or Filters()).sql()
        q = f"SELECT {','.join(COLUMNS)} FROM sessions {where} ORDER BY created_at DESC"
        if limit:
            q += f" LIMIT {int(limit)}"
        with self.lock:
            return [dict(r) for r in self.db.execute(q, args).fetchall()]

    def count(self, f: "Filters | None" = None) -> int:
        where, args = (f or Filters()).sql()
        with self.lock:
            return int(self.db.execute(f"SELECT COUNT(*) FROM sessions {where}", args).fetchone()[0])

    def distinct(self, col: str) -> list[str]:
        assert col in COLUMNS
        with self.lock:
            return [r[0] for r in self.db.execute(f"SELECT DISTINCT {col} FROM sessions WHERE {col} IS NOT NULL ORDER BY {col}").fetchall()]


class Filters:
    """The dashboard's filters (all optional, validated against fixed lists or patterns)."""

    _DATE = re.compile(r"^\d{4}-\d{2}-\d{2}$")
    _SAFE = re.compile(r"^[0-9A-Za-z.+_\- ]{1,64}$")

    # Experiment sessions: left out (the default: community numbers), included, or the only ones.
    EXPERIMENTS = ("exclude", "include", "only")

    def __init__(self, date_from: str = "", date_to: str = "", vendor: str = "", vram: str = "", ram: str = "", version: str = "", commit: str = "", experiments: str = "exclude"):
        self.date_from = date_from if self._DATE.match(date_from or "") else ""
        self.date_to = date_to if self._DATE.match(date_to or "") else ""
        self.vendor = vendor if self._SAFE.match(vendor or "") else ""
        self.vram = vram if vram in VRAM_CLASSES else ""
        self.ram = ram if ram in RAM_CLASSES else ""
        self.version = version if self._SAFE.match(version or "") else ""
        self.commit = commit if self._SAFE.match(commit or "") else ""
        self.experiments = experiments if experiments in self.EXPERIMENTS else "exclude"

    @classmethod
    def from_query(cls, q: Any) -> "Filters":
        g = lambda k: (q.get(k) or "").strip()  # noqa: E731
        return cls(g("from"), g("to"), g("vendor"), g("vram"), g("ram"), g("version"), g("commit"), "include" if g("exp") == "1" else "exclude")

    def sql(self) -> tuple[str, list]:
        conds, args = [], []
        for col, op, val in (
            ("day", ">=", self.date_from), ("day", "<=", self.date_to), ("gpu_vendor", "=", self.vendor),
            ("vram_class", "=", self.vram), ("ram_class", "=", self.ram), ("launcher_version", "=", self.version), ("runtime_commit", "=", self.commit),
        ):  # fmt: skip
            if val:
                conds.append(f"{col} {op} ?")
                args.append(val)
        if self.experiments == "exclude":
            conds.append("experiment IS NULL")
        elif self.experiments == "only":
            conds.append("experiment IS NOT NULL")
        return ("WHERE " + " AND ".join(conds) if conds else ""), args

    def query(self) -> dict[str, str]:
        q = {k: v for k, v in (("from", self.date_from), ("to", self.date_to), ("vendor", self.vendor), ("vram", self.vram), ("ram", self.ram), ("version", self.version), ("commit", self.commit)) if v}
        if self.experiments == "include":
            q["exp"] = "1"
        return q

    def but(self, experiments: str) -> "Filters":
        """The same filters with another experiments mode."""
        return Filters(self.date_from, self.date_to, self.vendor, self.vram, self.ram, self.version, self.commit, experiments)


# ---------------------------------------------------------------------------------------------
# Aggregates
# ---------------------------------------------------------------------------------------------


def median(values: Iterable[float | None]) -> float | None:
    v = [x for x in values if x is not None]
    return statistics.median(v) if v else None


def wilson_upper(k: int, n: int, z: float = 1.96) -> float:
    """Upper bound of the 95% Wilson interval of a rate k/n (small samples count as riskier)."""
    if n == 0:
        return 1.0
    p = k / n
    den = 1 + z * z / n
    centre = p + z * z / (2 * n)
    margin = z * math.sqrt(p * (1 - p) / n + z * z / (4 * n * n))
    return min(1.0, (centre + margin) / den)


def summarize(rows: list[dict]) -> dict:
    n = len(rows)
    crashes = sum(1 for r in rows if r["exit_reason"] in CRASH_KINDS)
    return {
        "sessions": n,
        "crashes": crashes,
        "crash_rate": crashes / n if n else None,
        "median_fps": median(r["avg_fps"] for r in rows),
        "median_duration_s": median(r["duration_s"] for r in rows),
    }


PC_FIELDS = (
    "gpu_name", "vram_gb", "driver", "ram_gb", "pagefile_gb", "cpu_name", "cpu_cores", "cpu_logical",
    "windows_build", "hags", "rebar", "launcher_version", "runtime_commit", "combo", "graphics",
)  # fmt: skip


def pcs_data(rows: list[dict]) -> list[dict]:
    """One entry per installation (a PC): its newest hardware, versions and settings, and what its
    sessions measured (fps and 1% low medians, the VRAM peak against the budget, how many ran
    over it, crashes, hours). Best median fps first."""
    out = []
    for install, rs in group(rows, lambda r: r["install_hash"]).items():
        newest = max(rs, key=lambda r: r["created_at"])
        s = summarize(rs)
        peaks = [r["vram_peak_mb"] for r in rs if r["vram_peak_mb"]]
        over = sum(1 for r in rs if r["vram_peak_mb"] and r["vram_budget_mb"] and r["vram_peak_mb"] >= 0.98 * r["vram_budget_mb"])
        out.append({
            "install": install[:12],
            **{k: newest.get(k) for k in PC_FIELDS},
            "sessions": s["sessions"],
            "crash_rate": s["crash_rate"],
            "hours": sum(r["duration_s"] or 0 for r in rs) / 3600,
            "median_fps": s["median_fps"],
            "median_p1_low_fps": median(r["p1_low_fps"] for r in rs),
            "vram_peak_mb": max(peaks) if peaks else None,
            "vram_budget_mb": newest.get("vram_budget_mb"),
            "over_budget": over,
            "fps_from_log": any(r.get("fps_from_log") for r in rs),
            "last": newest["created_at"],
        })  # fmt: skip
    out.sort(key=lambda p: (p["median_fps"] is None, -(p["median_fps"] or 0)))
    return out


def group(rows: list[dict], key) -> dict[Any, list[dict]]:
    out: dict[Any, list[dict]] = defaultdict(list)
    for r in rows:
        out[key(r)].append(r)
    return out


def stability_key(s: dict) -> tuple:
    """Most stable first: lowest Wilson upper crash bound, then longer, then faster."""
    return (wilson_upper(s["crashes"], s["sessions"]), -(s["median_duration_s"] or 0), -(s["median_fps"] or 0))


def combos_by_class(rows: list[dict], min_sessions: int) -> list[dict]:
    """Per (VRAM class, RAM class): every settings combo's numbers and the most stable one
    among those with at least `min_sessions` sessions."""
    out = []
    order = {c: i for i, c in enumerate(VRAM_CLASSES)}, {c: i for i, c in enumerate(RAM_CLASSES)}
    for (vc, rc), cls_rows in sorted(group(rows, lambda r: (r["vram_class"], r["ram_class"])).items(), key=lambda kv: (order[0].get(kv[0][0], 99), order[1].get(kv[0][1], 99))):
        combos = []
        for combo, crow in group(cls_rows, lambda r: r["combo"]).items():
            console, dlss, framegen, mip = combo.split("|")
            combos.append({"combo": combo, "console": console, "dlss": dlss, "framegen": framegen, "mip_drop": mip, **summarize(crow)})
        eligible = [c for c in combos if c["sessions"] >= min_sessions]
        best = min(eligible, key=stability_key)["combo"] if eligible else None
        combos.sort(key=lambda c: (-c["sessions"], c["combo"]))
        out.append({"vram_class": vc, "ram_class": rc, **summarize(cls_rows), "combos": combos, "best": best})
    return out


def dashboard_data(rows: list[dict], min_combo: int = 5) -> dict:
    def table(key, limit=None, order=None):
        items = [{"key": k, **summarize(v)} for k, v in group(rows, key).items()]
        if order:
            items.sort(key=lambda i: order.index(i["key"]) if i["key"] in order else 99)
        else:
            items.sort(key=lambda i: (-i["sessions"], str(i["key"])))
        return items[:limit] if limit else items

    per_day = [{"day": d, **summarize(v)} for d, v in sorted(group(rows, lambda r: r["day"]).items())]
    versions = []
    for (ver, commit), v in group(rows, lambda r: (r["launcher_version"], r["runtime_commit"])).items():
        versions.append({"launcher_version": ver, "runtime_commit": commit, "first": min(r["created_at"] for r in v), "last": max(r["created_at"] for r in v), **summarize(v)})
    versions.sort(key=lambda x: -x["last"])
    return {
        "totals": {**summarize(rows), "installs": len({r["install_hash"] for r in rows}), "hours": sum(r["duration_s"] for r in rows) / 3600},
        "per_day": per_day,
        "by_gpu": table(lambda r: r["gpu_name"], limit=25),
        "by_vram": table(lambda r: r["vram_class"], order=list(VRAM_CLASSES)),
        "by_ram": table(lambda r: r["ram_class"], order=list(RAM_CLASSES)),
        "exit_reasons": Counter(r["exit_reason"] for r in rows).most_common(),
        "device_removed": Counter(r["device_removed_code"] for r in rows if r["device_removed_code"]).most_common(15),
        "versions": versions,
        "classes": combos_by_class(rows, min_combo),
    }


def insights(rows: list[dict], min_sessions: int = 20) -> list[dict]:
    """Public, aggregated only: per class with at least `min_sessions` sessions, the combos with at
    least `min_sessions` sessions each (top 5 by stability) and the most stable one."""
    out = []
    for c in combos_by_class(rows, min_sessions):
        if c["sessions"] < min_sessions:
            continue
        eligible = sorted((x for x in c["combos"] if x["sessions"] >= min_sessions), key=stability_key)[:5]
        if not eligible:
            continue
        clean = [{k: (round(v, 4) if isinstance(v, float) else v) for k, v in x.items() if k not in ("combo", "crashes")} for x in eligible]
        out.append({"vram_class": c["vram_class"], "ram_class": c["ram_class"], "sessions": c["sessions"], "best": clean[0], "combos": clean})
    return out


def quantile(values: Iterable[float | None], q: float) -> float | None:
    """The nearest-rank q-quantile (p5: q=0.05) of the values that are there."""
    v = sorted(x for x in values if x is not None)
    if not v:
        return None
    return v[min(len(v) - 1, max(0, math.ceil(q * len(v)) - 1))]


def experiments_data(rows: list[dict], baseline: str = EXPERIMENT_BASELINE) -> dict:
    """Per experiment tag (rows without one are ignored): sessions, median and p5 of the sessions'
    average fps, the change of the median against `baseline`'s, crash rate and its Wilson upper
    bound, median duration, median VRAM peak, the runtimes and the session ids; grouped by the
    tags' prefix (`fx-`)."""
    tagged = [r for r in rows if r.get("experiment")]
    tags = []
    for tag, v in group(tagged, lambda r: r["experiment"]).items():
        s = summarize(v)
        tags.append({
            "tag": tag,
            "prefix": experiment_prefix(tag),
            **s,
            "crash_upper": wilson_upper(s["crashes"], s["sessions"]),
            "p5_fps": quantile((r["avg_fps"] for r in v), 0.05),
            "median_p1_low_fps": median(r.get("p1_low_fps") for r in v),
            "median_vram_peak_mb": median(r["vram_peak_mb"] for r in v),
            "runtimes": sorted({r["runtime_commit"] for r in v}),
            "last": max(r["created_at"] for r in v),
            "ids": [r["id"] for r in sorted(v, key=lambda r: -r["created_at"])],
        })  # fmt: skip
    base = next((t for t in tags if t["tag"] == baseline), None)
    ref = base["median_fps"] if base else None
    for t in tags:
        t["delta"] = (t["median_fps"] / ref - 1) if ref and t["median_fps"] is not None else None
    groups = []
    for prefix, items in sorted(group(tags, lambda t: t["prefix"]).items()):
        # the baseline first, then by name
        items.sort(key=lambda t: (t["tag"] != baseline, t["tag"]))
        groups.append({"prefix": prefix, "sessions": sum(t["sessions"] for t in items), "tags": items})
    return {"baseline": baseline, "baseline_found": base is not None, "tags": sorted(t["tag"] for t in tags), "groups": groups, "sessions": len(tagged)}
