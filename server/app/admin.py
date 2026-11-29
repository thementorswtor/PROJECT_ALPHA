"""The admin dashboard (/admin), protected by ADMIN_TOKEN.

- ADMIN_TOKEN unset: no admin route exists (404).
- `Authorization: Bearer <token>` (constant-time compare), or the login form, which sets an
  HttpOnly + Secure + SameSite=Strict cookie holding an expiring HMAC (never the token itself, and
  the token never goes in a URL).
- Wrong credentials are throttled per IP and globally.
- Server-rendered pages in the Project Alpha design system (the site's tokens): inline CSS, inline
  vanilla JS, inline SVG charts and a hand-written WebGL background. No CDN, no external file, so
  the strict CSP (`default-src 'none'`) stays as it is.
"""

from __future__ import annotations

import csv
import hashlib
import hmac
import html
import io
import json
import math
import re
import time
from collections import Counter, defaultdict, deque
from datetime import datetime, timezone
from typing import Any, Callable
from urllib.parse import parse_qs, urlencode

from fastapi import FastAPI, Request
from fastapi.responses import HTMLResponse, PlainTextResponse, RedirectResponse, Response

from . import sessions as S

COOKIE = "pa_admin"
COOKIE_TTL_S = 12 * 3600
SECURITY_HEADERS = {
    "Content-Security-Policy": "default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; img-src data:; form-action 'self'; frame-ancestors 'none'; base-uri 'none'",
    "X-Frame-Options": "DENY",
    "X-Content-Type-Options": "nosniff",
    "Referrer-Policy": "no-referrer",
    "Cache-Control": "no-store",
}
_SID = re.compile(r"^[0-9a-f]{16}$")


class Throttle:
    """Failed logins: at most `per_ip` per window per IP and `overall` per window in total."""

    def __init__(self, per_ip: int = 5, overall: int = 50, window_s: float = 900):
        self.per_ip, self.overall, self.window = per_ip, overall, window_s
        self.fails: dict[str, deque] = {}
        self.all: deque = deque()

    def _trim(self, q: deque, now: float) -> None:
        while q and now - q[0] > self.window:
            q.popleft()

    def blocked(self, ip: str, now: float | None = None) -> bool:
        t = time.time() if now is None else now
        self._trim(self.all, t)
        q = self.fails.get(ip)
        if q is not None:
            self._trim(q, t)
            if not q:
                del self.fails[ip]
        return len(self.all) >= self.overall or (q is not None and len(q) >= self.per_ip)

    def fail(self, ip: str, now: float | None = None) -> None:
        t = time.time() if now is None else now
        self.fails.setdefault(ip, deque()).append(t)
        self.all.append(t)
        if len(self.fails) > 10_000:  # bounded memory
            self.fails.clear()


# ---------------------------------------------------------------------------------------------
# Formatting
# ---------------------------------------------------------------------------------------------

esc = html.escape

EXIT_LABELS = {
    "closed": "Fechou normalmente",
    "crash": "Crash",
    "gpu_hung": "GPU travou",
    "out_of_ram": "Faltou RAM",
    "gpu_command": "Erro de comando na GPU",
    "menu_restart": "Reiniciou pelo menu",
    "suspended": "Suspenso",
    "unknown": "Desconhecido",
}
# DXGI / HRESULT codes the runtime reports as device_removed_code.
DEVICE_REMOVED_NAMES = {
    "0x887A0005": "DEVICE_REMOVED: a placa saiu (o driver caiu ou reiniciou)",
    "0x887A0006": "DEVICE_HUNG: a GPU parou de responder",
    "0x887A0007": "DEVICE_RESET: a GPU foi reiniciada",
    "0x887A0020": "DRIVER_INTERNAL_ERROR: erro interno do driver",
    "0x8007000E": "E_OUTOFMEMORY: faltou memória",
}


def pct(x: float | None) -> str:
    return "—" if x is None else f"{x * 100:.1f}%"


def num(x: float | None, d: int = 1) -> str:
    return "—" if x is None else f"{x:.{d}f}"


def dur(s: float | None) -> str:
    if s is None:
        return "—"
    s = int(s)
    return f"{s // 3600} h {s % 3600 // 60:02d} min" if s >= 3600 else f"{s // 60} min" if s >= 60 else f"{s} s"


def when(t: float) -> str:
    return datetime.fromtimestamp(t, timezone.utc).strftime("%d/%m/%Y %H:%M")


def when_short(t: float) -> str:
    return datetime.fromtimestamp(t, timezone.utc).strftime("%d/%m %H:%M")


def ago(t: float, now: float | None = None) -> str:
    s = max(0, int((time.time() if now is None else now) - t))
    if s < 90:
        return "agora há pouco"
    if s < 3600:
        return f"há {s // 60} min"
    if s < 86400:
        return f"há {s // 3600} h"
    return f"há {s // 86400} {'dia' if s < 2 * 86400 else 'dias'}"


def plural(n: int, one: str, many: str) -> str:
    return f"{n} {one if n == 1 else many}"


def short_gpu(name: str | None) -> str:
    n = re.sub(r"^(NVIDIA|AMD|Intel\(R\)|Intel)\s+", "", name or "—")
    return re.sub(r"^(GeForce|Radeon)\s+", "", n).strip() or "—"


def short_cpu(name: str | None) -> str:
    n = re.sub(r"\((R|TM)\)", "", name or "—", flags=re.I)
    n = re.sub(r"\s+CPU\s+@.*$|\s+\d+-Core Processor$|\s+Processor$", "", n)
    return " ".join(n.replace("Core ", "").split()) or "—"


def exit_label(k: str | None) -> str:
    return EXIT_LABELS.get(k or "", k or "—")


def table(headers: list[str], rows: list[list[str]], cls: str = "", row_cls: list[str] | None = None) -> str:
    """Cells are already-escaped HTML."""
    head = "".join(f"<th>{esc(h)}</th>" for h in headers)
    body = "".join(f"<tr class=\"{(row_cls or [''] * len(rows))[i]}\">" + "".join(f"<td>{c}</td>" for c in r) + "</tr>" for i, r in enumerate(rows))
    return f'<div class="scroll"><table class="sortable {cls}"><thead><tr>{head}</tr></thead><tbody>{body or "<tr><td colspan=99 class=muted>Sem dados.</td></tr>"}</tbody></table></div>'


def tone_of(rate: float | None) -> str:
    return "" if rate is None else "bad" if rate >= 0.3 else "warn" if rate >= 0.1 else "good"


def crash_cell(rate: float | None) -> str:
    if rate is None:
        return "—"
    return f'<span class="meter {tone_of(rate)}" aria-hidden="true"><i style="width:{max(4.0, min(100.0, rate * 100)):.0f}%"></i></span>{pct(rate)}'


def pill(reason: str | None) -> str:
    bad = reason in S.CRASH_KINDS
    return f'<span class="pill{" bad" if bad else ""}" title="{esc(reason or "")}">{ICON_X if bad else ""}{esc(exit_label(reason))}</span>'


def vram_cell(peak: int | None, budget: int | None) -> str:
    if not peak:
        return "—"
    if not budget:
        return f"{peak} / —"
    ratio = peak / budget
    tone = "bad" if ratio > 1 else "warn" if ratio >= 0.98 else ""
    return f'<span class="vm {tone}" aria-hidden="true"><i style="width:{min(ratio, 1) * 100:.0f}%"></i></span>{peak} / {budget}'


def nice_step(x: float) -> float:
    if x <= 0:
        return 1
    e = 10 ** math.floor(math.log10(x))
    f = x / e
    return (1 if f <= 1 else 2 if f <= 2 else 5 if f <= 5 else 10) * e


def nice_max(v: float, n: int = 4) -> tuple[float, float]:
    step = nice_step(max(v, 1) / n)
    return step * math.ceil(max(v, 1) / step), step


# Icons: inline SVG, stroke = currentColor.
def _icon(d: str) -> str:
    return f'<svg class="ic" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">{d}</svg>'


ICON_X = '<svg class="ic" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round" aria-hidden="true"><path d="M7 7l10 10M17 7L7 17"/></svg>'
ICON_MEM = _icon('<rect x="4" y="6" width="16" height="12" rx="2"/><path d="M8 10v4M12 10v4M16 10v4M8 3v3M16 3v3M8 18v3M16 18v3"/>')
ICON_CRASH = _icon('<path d="M13 2L4 14h7l-1 8 9-12h-7z"/>')
ICON_GPU = _icon('<path d="M12 3l9 16H3z"/><path d="M12 10v4M12 17h.01"/>')
ICON_BUILD = _icon('<circle cx="6" cy="6" r="2.5"/><circle cx="6" cy="18" r="2.5"/><circle cx="18" cy="8" r="2.5"/><path d="M6 8.5v7M18 10.5c0 4-6 3-10 6"/>')
ICON_INFO = _icon('<circle cx="12" cy="12" r="9"/><path d="M12 11v5M12 8h.01"/>')
ICON_CHECK = _icon('<path d="M5 12l5 5 9-10"/>')
ICON_SEARCH = _icon('<circle cx="11" cy="11" r="6.5"/><path d="M16 16l4 4"/>')
ICON_DOWN = _icon('<path d="M12 4v11M7 10l5 5 5-5M5 20h14"/>')
MARK = ('<svg class="mark" viewBox="0 0 32 32" aria-hidden="true"><defs><linearGradient id="pa-mark" x1="0" y1="0" x2="1" y2="1">'
        '<stop offset="0" stop-color="#ff7ec0"/><stop offset="1" stop-color="#e8479f"/></linearGradient></defs>'
        '<rect width="32" height="32" rx="8" fill="url(#pa-mark)"/>'
        '<path d="M9.5 23L16 8.5L22.5 23M12 17.6h8" stroke="#fff" stroke-width="2.6" fill="none" stroke-linecap="round" stroke-linejoin="round"/></svg>')


def tip_attr(lines: list[str]) -> str:
    """A tooltip's text (first line bold); the JS builds it with textContent."""
    return esc("\n".join(x for x in lines if x))


# ---------------------------------------------------------------------------------------------
# Charts (inline SVG, readable without JS; the JS adds tooltips and the draw-in)
# ---------------------------------------------------------------------------------------------

TIME_STEPS = (600, 1800, 3600, 7200, 10800, 21600, 43200, 86400, 172800, 604800, 1209600, 2592000)


def _mark(r: float, crash: bool) -> str:
    a = r * 0.5
    x = f'<path d="M{-a:.1f} {-a:.1f}L{a:.1f} {a:.1f}M{a:.1f} {-a:.1f}L{-a:.1f} {a:.1f}"/>' if crash else ""
    return f'<g class="pt-in"><circle r="{r:.1f}"/>{x}</g>'


def session_tip(r: dict) -> str:
    return tip_attr([
        f"{short_gpu(r['gpu_name'])} · {r['vram_class']} GB / {r['ram_class']} GB",
        f"{when(r['created_at'])} UTC",
        f"fps médio {num(r['avg_fps'])}" + (f" · 1% low {num(r.get('p1_low_fps'))}" if r.get("p1_low_fps") is not None else ""),
        f"{dur(r['duration_s'])} · {exit_label(r['exit_reason'])}",
        f"launcher {r['launcher_version']}" + (f" · {r['experiment']}" if r.get("experiment") else ""),
    ])  # fmt: skip


def svg_timeline(rows: list[dict]) -> str:
    """Every session as a dot (time × average fps, size = duration, × = ended in a problem), and
    under it how many sessions per hour / day / week. Two panels that share the time axis."""
    pts = sorted(rows[:600], key=lambda r: r["created_at"])
    if not pts:
        return '<p class="empty">Nenhuma sessão no período. Ajuste as datas ou limpe os filtros.</p>'
    t0, t1 = pts[0]["created_at"], pts[-1]["created_at"]
    if t1 - t0 < 3600:
        c = (t0 + t1) / 2
        t0, t1 = c - 1800, c + 1800
    pad = (t1 - t0) * 0.04
    t0, t1 = t0 - pad, t1 + pad
    W, L, R = 1000, 46, 14
    T, B, BT, BB, H = 22, 210, 246, 300, 324
    X = lambda t: L + (t - t0) / (t1 - t0) * (W - L - R)  # noqa: E731
    fps = [r["avg_fps"] for r in pts if r["avg_fps"] is not None]
    ymax, ystep = nice_max(max(fps) if fps else 30)
    Y = lambda v: B - v / ymax * (B - T)  # noqa: E731
    o = [f'<svg viewBox="0 0 {W} {H}" class="chart timeline" role="img" aria-label="fps médio de cada sessão ao longo do tempo e sessões por período">']
    v = 0.0
    while v <= ymax + 1e-9:
        y = Y(v)
        o.append(f'<line class="grid" x1="{L}" x2="{W - R}" y1="{y:.1f}" y2="{y:.1f}"/><text class="ax" x="{L - 8}" y="{y + 4:.1f}" text-anchor="end">{v:g}</text>')
        v += ystep
    o.append(f'<text class="ax" x="{L}" y="{T - 10}">fps médio</text>')
    span = t1 - t0
    step = next((s for s in TIME_STEPS if span / s <= 8), TIME_STEPS[-1])
    k = math.ceil(t0 / step) * step
    while k <= t1:
        x = X(k)
        dt = datetime.fromtimestamp(k, timezone.utc)
        lab = dt.strftime("%d/%m") if step >= 86400 or (dt.hour == 0 and dt.minute == 0) else dt.strftime("%H:%M")
        o.append(f'<line class="tick" x1="{x:.1f}" x2="{x:.1f}" y1="{T}" y2="{BB}"/><text class="ax" x="{x:.1f}" y="{H - 4}" text-anchor="middle">{lab}</text>')
        k += step
    med = S.median(fps)
    if med is not None:
        y = Y(med)
        o.append(f'<line class="med" x1="{L}" x2="{W - R}" y1="{y:.1f}" y2="{y:.1f}"/><text class="ax med-l" x="{W - R}" y="{y - 7:.1f}" text-anchor="end">mediana {num(med)}</text>')
    order = {r["id"]: i for i, r in enumerate(pts)}
    for r in sorted(pts, key=lambda r: -(r["duration_s"] or 0)):  # small dots drawn last, on top
        f = r["avg_fps"]
        crash = r["exit_reason"] in S.CRASH_KINDS
        rad = 3.5 + min(9.0, math.sqrt((r["duration_s"] or 0) / 60) * 1.15)
        cls = "pt" + (" crash" if crash else "") + (" nofps" if f is None else "")
        o.append(f'<g class="{cls}" transform="translate({X(r["created_at"]):.1f} {Y(f) if f is not None else B:.1f})" style="--i:{order[r["id"]]}" tabindex="0" data-sid="{esc(r["id"])}" data-tip="{session_tip(r)}">{_mark(rad, crash)}</g>')
    # activity: sessions per bucket, the problem ones at the bottom of each bar
    size = 3600 if span <= 3 * 86400 else 86400 if span <= 60 * 86400 else 604800
    unit = {3600: "por hora", 86400: "por dia", 604800: "por semana"}[size]
    buckets: dict[int, list[int]] = defaultdict(lambda: [0, 0])
    for r in pts:
        buckets[int(r["created_at"] // size * size)][1 if r["exit_reason"] in S.CRASH_KINDS else 0] += 1
    peak = max(sum(b) for b in buckets.values())
    bw = max(3.0, size / (t1 - t0) * (W - L - R) - 2)
    hh = BB - BT
    for b, (ok, bad) in sorted(buckets.items()):
        x = X(b + size / 2) - bw / 2
        lab = datetime.fromtimestamp(b, timezone.utc).strftime("%d/%m %H:00" if size == 3600 else "%d/%m/%Y")
        hb, ho = hh * bad / peak, hh * ok / peak
        parts = f'<rect class="hit" x="{x - 2:.1f}" y="{BT}" width="{bw + 4:.1f}" height="{hh}"/>'
        if bad:
            parts += f'<rect class="b-bad" x="{x:.1f}" y="{BB - hb:.1f}" width="{bw:.1f}" height="{hb:.1f}" rx="2"/>'
        if ok:
            parts += f'<rect class="b-ok" x="{x:.1f}" y="{BB - hb - ho:.1f}" width="{bw:.1f}" height="{max(ho - (2 if bad else 0), 1):.1f}" rx="2"/>'
        o.append(f'<g class="bk" data-tip="{tip_attr([lab + (" UTC" if size == 3600 else ""), plural(ok + bad, "sessão", "sessões") + (f", {bad} com problema" if bad else "")])}">{parts}</g>')
    o.append(f'<text class="ax" x="{L}" y="{BT - 8}">sessões {unit}</text><text class="ax" x="{L - 8}" y="{BT + 8}" text-anchor="end">{peak}</text>')
    o.append(f'<line class="base" x1="{L}" x2="{W - R}" y1="{BB}" y2="{BB}"/></svg>')
    return "".join(o)


def svg_gpu_strip(rows: list[dict], by_gpu: list[dict]) -> str:
    """Per card: every session's average fps as a dot on one shared axis, the median as a tick."""
    gpus = [g for g in by_gpu if g["sessions"]][:10]
    if not gpus:
        return '<p class="empty">Sem sessões.</p>'
    names = {g["key"] for g in gpus}
    fps_all = [r["avg_fps"] for r in rows if r["avg_fps"] is not None and r["gpu_name"] in names]
    xmax, xstep = nice_max(max(fps_all) if fps_all else 30, 5)
    W, L, R, row, T = 1000, 190, 190, 52, 10
    H = T + row * len(gpus) + 26
    X = lambda v: L + v / xmax * (W - L - R)  # noqa: E731
    o = [f'<svg viewBox="0 0 {W} {H}" class="chart strip" role="img" aria-label="fps de cada sessão por placa de vídeo">']
    v = 0.0
    while v <= xmax + 1e-9:
        x = X(v)
        o.append(f'<line class="grid" x1="{x:.1f}" x2="{x:.1f}" y1="{T}" y2="{H - 22}"/><text class="ax" x="{x:.1f}" y="{H - 6}" text-anchor="middle">{v:g}</text>')
        v += xstep
    o.append(f'<text class="ax" x="{W - R + 14}" y="{H - 6}">fps médio</text>')
    i = 0
    for gi, g in enumerate(gpus):
        cy = T + gi * row + row / 2
        name = short_gpu(g["key"])
        name = name if len(name) <= 22 else name[:21] + "…"
        o.append(f'<line class="lane" x1="{L}" x2="{W - R}" y1="{cy:.1f}" y2="{cy:.1f}"/>')
        o.append(f'<a href="/admin/pcs?{esc(urlencode({"gpu": g["key"]}))}"><text class="lbl" x="0" y="{cy - 2:.1f}">{esc(name)}</text><text class="lnk" x="0" y="{cy + 15:.1f}">comparar PCs</text></a>')
        rs = [r for r in rows if r["gpu_name"] == g["key"]][:150]
        missing = 0
        for r in rs:
            if r["avg_fps"] is None:
                missing += 1
                continue
            jit = (int(r["id"][:4], 16) % 997 / 997 - 0.5) * 22 if re.match(r"^[0-9a-f]{4}", r["id"]) else 0
            crash = r["exit_reason"] in S.CRASH_KINDS
            o.append(f'<g class="pt{" crash" if crash else ""}" transform="translate({X(r["avg_fps"]):.1f} {cy + jit:.1f})" style="--i:{i}" tabindex="0" data-sid="{esc(r["id"])}" data-tip="{session_tip(r)}">{_mark(5, crash)}</g>')
            i += 1
        if g["median_fps"] is not None:
            x = X(g["median_fps"])
            o.append(f'<line class="medtick" x1="{x:.1f}" x2="{x:.1f}" y1="{cy - 17:.1f}" y2="{cy + 17:.1f}"><title>mediana {num(g["median_fps"])} fps</title></line>')
        o.append(f'<text class="meta" x="{W - R + 14}" y="{cy - 2:.1f}">{plural(g["sessions"], "sessão", "sessões")} · {pct(g["crash_rate"])} crash</text>')
        o.append(f'<text class="meta2" x="{W - R + 14}" y="{cy + 15:.1f}">mediana {num(g["median_fps"])} fps · {dur(g["median_duration_s"])}{f" · {missing} sem fps" if missing else ""}</text>')
    o.append("</svg>")
    return "".join(o)


def svg_delta(tags: list[dict], base: str) -> str:
    """Experiments: each tag's median fps change against the reference, as bars from zero."""
    items = [t for t in tags if t["tag"] == base or t["delta"] is not None]
    if len(items) < 2:
        return ""
    m = max(0.05, max(abs(t["delta"] or 0) for t in items))
    m = math.ceil(m / 0.05) * 0.05
    W, L, R, row, T = 1000, 230, 110, 30, 8
    H = T + row * len(items) + 24
    C = L + (W - L - R) / 2
    X = lambda v: C + v / m * ((W - L - R) / 2)  # noqa: E731
    o = [f'<svg viewBox="0 0 {W} {H}" class="chart delta" role="img" aria-label="Variação do fps mediano contra {esc(base)}">']
    for v in (-m, -m / 2, 0, m / 2, m):
        x = X(v)
        o.append(f'<line class="{"zero" if v == 0 else "grid"}" x1="{x:.1f}" x2="{x:.1f}" y1="{T}" y2="{H - 20}"/><text class="ax" x="{x:.1f}" y="{H - 5}" text-anchor="middle">{v * 100:+.0f}%</text>')
    for i, t in enumerate(items):
        cy = T + i * row + row / 2
        o.append(f'<text class="lbl mono" x="0" y="{cy + 4:.1f}">{esc(t["tag"][:30])}</text>')
        if t["tag"] == base:
            o.append(f'<circle class="refdot" cx="{C:.1f}" cy="{cy:.1f}" r="4.5"/><text class="meta2" x="{C + 12:.1f}" y="{cy + 4:.1f}">referência · {num(t["median_fps"])} fps</text>')
            continue
        d = t["delta"]
        x0, x1 = sorted((C, X(d)))
        o.append(f'<g class="dl {"up" if d >= 0 else "down"}" data-tip="{tip_attr([t["tag"], f"{d * 100:+.1f}% contra {base}", f"fps mediano {num(t["median_fps"])} · {plural(t["sessions"], "sessão", "sessões")}"])}"><rect x="{x0:.1f}" y="{cy - 8:.1f}" width="{max(x1 - x0, 2):.1f}" height="16" rx="3"/></g>')
        o.append(f'<text class="val" x="{(x1 + 8) if d >= 0 else (x0 - 8):.1f}" y="{cy + 4:.1f}" text-anchor="{"start" if d >= 0 else "end"}">{d * 100:+.1f}%</text>')
    o.append("</svg>")
    return "".join(o)


def spark(values: list[float | None]) -> str:
    v = [x for x in values if x is not None]
    if len(v) < 2:
        return ""
    W, H = 160, 34
    lo, hi = min(v), max(v)
    span = (hi - lo) or 1
    pts = [(2 + i * (W - 4) / (len(v) - 1), H - 3 - (x - lo) / span * (H - 8)) for i, x in enumerate(v)]
    line = " ".join(f"{x:.1f},{y:.1f}" for x, y in pts)
    area = f"2,{H} {line} {W - 2},{H}"
    return f'<svg class="spark" viewBox="0 0 {W} {H}" preserveAspectRatio="none" aria-hidden="true"><polygon points="{area}"/><polyline points="{line}"/></svg>'


# ---------------------------------------------------------------------------------------------
# Page chrome
# ---------------------------------------------------------------------------------------------

CSS = r"""
:root{color-scheme:dark;
 --bg:#17141b;--surface:#201b25;--raised:#2a2430;--sunken:#120f15;--line:rgba(255,255,255,.08);--line-strong:rgba(255,255,255,.16);
 --text:#f4f2f6;--muted:#bdb6c4;--faint:#8e8797;
 --accent:#e8479f;--accent-press:#d93c92;--accent-soft:#ff7ec0;--good:#5ce69e;--warn:#ffc857;--crash:#e07a22;--bad:#ffa66b;
 --r-sm:6px;--r-md:8px;--r-card:12px;
 --font:"Segoe UI Variable Text","Segoe UI Variable","Segoe UI",system-ui,-apple-system,"Helvetica Neue",Arial,sans-serif;
 --font-title:"Segoe UI Variable Display","Segoe UI",system-ui,-apple-system,"Helvetica Neue",Arial,sans-serif;
 --mono:ui-monospace,"Cascadia Mono",Consolas,monospace;--ease:cubic-bezier(.2,.8,.2,1)}
*{box-sizing:border-box}
html{scroll-behavior:smooth;scroll-padding-top:80px}
body{margin:0;background:var(--bg);color:var(--text);font:14px/1.55 var(--font);-webkit-font-smoothing:antialiased;overflow-x:hidden}
a{color:var(--accent-soft);text-decoration:none}a:hover{text-decoration:underline}
::selection{background:var(--accent);color:#fff}
:focus-visible{outline:2px solid var(--accent-soft);outline-offset:2px;border-radius:4px}
.wrap{max-width:1240px;margin:0 auto;padding:0 24px}
code,.mono{font-family:var(--mono);font-size:12px}
code{background:rgba(0,0,0,.35);border:1px solid var(--line);border-radius:var(--r-sm);padding:1px 6px;color:var(--text);overflow-wrap:anywhere}
.muted{color:var(--muted)}.faint{color:var(--faint)}
.ic{width:16px;height:16px;flex:none;vertical-align:-3px}

/* top bar */
.progress{position:fixed;top:0;left:0;height:2px;width:100%;transform-origin:0 50%;transform:scaleX(0);background:linear-gradient(90deg,var(--accent),var(--accent-soft));z-index:60}
.top{position:sticky;top:0;z-index:50;border-bottom:1px solid transparent;transition:background .3s,border-color .3s}
.top.solid{background:rgba(23,20,27,.8);backdrop-filter:blur(14px);-webkit-backdrop-filter:blur(14px);border-color:var(--line)}
.top .wrap{display:flex;align-items:center;gap:18px;height:62px}
.brand{display:flex;align-items:center;gap:10px;white-space:nowrap;flex:none;font:800 16px var(--font-title);color:var(--text)}
.brand:hover{text-decoration:none}.brand small{font:600 12px var(--font);color:var(--faint);padding-left:10px;border-left:1px solid var(--line-strong)}
.mark{width:30px;height:30px;flex:none}
.top nav{display:flex;gap:4px;margin-left:auto;overflow-x:auto;scrollbar-width:none}
.top nav a{color:var(--muted);font-weight:600;font-size:14px;padding:7px 12px;border-radius:var(--r-md);white-space:nowrap;transition:background .2s,color .2s}
.top nav a:hover{color:var(--text);background:rgba(255,255,255,.05);text-decoration:none}
.top nav a[aria-current]{color:var(--text);background:var(--raised);box-shadow:inset 0 -2px 0 var(--accent)}
.top form{margin:0}

/* buttons + inputs */
button,.btn{display:inline-flex;align-items:center;gap:8px;height:36px;padding:0 14px;border-radius:var(--r-md);font:700 13px var(--font);border:1px solid var(--line-strong);background:rgba(42,36,48,.7);color:var(--text);cursor:pointer;transition:background .2s,transform .2s var(--ease),box-shadow .2s}
button:hover,.btn:hover{background:rgba(58,50,66,.9);text-decoration:none}button:active,.btn:active{transform:scale(.98)}
.primary{background:var(--accent);border-color:var(--accent);color:#fff;box-shadow:0 10px 30px -12px rgba(232,71,159,.8)}
.primary:hover{background:var(--accent-press)}
.ghost{background:transparent}
input,select{height:36px;background:var(--sunken);color:var(--text);border:1px solid var(--line-strong);border-radius:var(--r-md);padding:0 10px;font:inherit;min-width:0}
input:focus,select:focus{outline:none;border-color:var(--accent-soft);box-shadow:0 0 0 3px rgba(255,126,192,.18)}
input[type=checkbox]{height:16px;width:16px;accent-color:var(--accent)}
label{display:flex;flex-direction:column;gap:4px;font-size:12px;font-weight:600;color:var(--faint)}
label.check{flex-direction:row;align-items:center;gap:8px;color:var(--muted);font-size:13px;height:36px}

/* hero: WebGL contour field behind the title */
.hero{position:relative;isolation:isolate;overflow:hidden;margin-top:-62px;padding:118px 0 44px;min-height:380px;display:flex;align-items:flex-end}
.hero canvas{position:absolute;inset:0;width:100%;height:100%;z-index:-2;opacity:0;transition:opacity 1.2s var(--ease)}
.hero.gl-on canvas{opacity:1}
.hero::before{content:"";position:absolute;inset:0;z-index:-3;background:radial-gradient(60% 90% at 78% 30%,rgba(232,71,159,.22),transparent 60%),radial-gradient(50% 70% at 20% 0%,rgba(120,60,160,.18),transparent 70%)}
.hero::after{content:"";position:absolute;inset:0;z-index:-1;background:linear-gradient(180deg,rgba(23,20,27,.7) 0%,rgba(23,20,27,0) 30%),linear-gradient(90deg,rgba(23,20,27,.94) 0%,rgba(23,20,27,.7) 38%,rgba(23,20,27,.1) 70%),linear-gradient(0deg,var(--bg) 0%,rgba(23,20,27,0) 45%)}
.hero-in{display:grid;grid-template-columns:minmax(0,1fr) auto;gap:32px;align-items:end;width:100%}
.chip{display:inline-flex;align-items:center;gap:8px;padding:5px 11px;border:1px solid var(--line-strong);border-radius:var(--r-md);background:rgba(23,20,27,.55);backdrop-filter:blur(8px);color:var(--muted);font-size:13px}
.dot{width:8px;height:8px;border-radius:50%;background:var(--good);animation:ping 2.4s infinite}
.dot.bad{background:var(--crash);animation-name:pingb}
@keyframes ping{0%{box-shadow:0 0 0 0 rgba(92,230,158,.55)}70%{box-shadow:0 0 0 10px rgba(92,230,158,0)}100%{box-shadow:0 0 0 0 rgba(92,230,158,0)}}
@keyframes pingb{0%{box-shadow:0 0 0 0 rgba(224,122,34,.6)}70%{box-shadow:0 0 0 10px rgba(224,122,34,0)}100%{box-shadow:0 0 0 0 rgba(224,122,34,0)}}
h1{font:900 clamp(44px,7.4vw,104px)/.9 var(--font-title);letter-spacing:-.045em;margin:18px 0 18px}
h1 .line{display:block;overflow:hidden;padding-bottom:.06em}
h1 .w{display:inline-block;white-space:nowrap}
h1 .ch{display:inline-block;transform:translateY(110%);transition:transform 1s var(--ease)}
.ready h1 .ch{transform:none}
h1 .accent-line{background:linear-gradient(100deg,#fff 0%,var(--accent-soft) 45%,var(--accent) 100%);-webkit-background-clip:text;background-clip:text;color:transparent}
h1 .accent-line .ch{background:inherit;-webkit-background-clip:text;background-clip:text}
.lead{max-width:640px;color:#e2dde6;font-size:17px;margin:0;text-shadow:0 1px 14px rgba(0,0,0,.5)}
.lead b{color:var(--text)}
.fade{opacity:0;transform:translateY(14px);transition:opacity .9s var(--ease) .45s,transform .9s var(--ease) .45s}
.ready .fade{opacity:1;transform:none}
.last{min-width:260px;max-width:320px;background:rgba(32,27,37,.72);backdrop-filter:blur(12px);-webkit-backdrop-filter:blur(12px);border:1px solid var(--line-strong);border-radius:var(--r-card);padding:16px 18px}
.last .k{font-size:12px;color:var(--faint);font-weight:600}
.last .v{font:800 20px var(--font-title);margin:2px 0 8px;letter-spacing:-.01em}
.last dl{display:grid;grid-template-columns:auto 1fr;gap:3px 12px;margin:10px 0 0;font-size:13px}
.last dt{color:var(--faint)}.last dd{margin:0;text-align:right;font-variant-numeric:tabular-nums}

/* sections */
main{padding-bottom:64px}
section.blk{margin-top:44px}
.sh{display:flex;flex-wrap:wrap;align-items:baseline;justify-content:space-between;gap:6px 18px;margin-bottom:14px}
h2{font:800 clamp(20px,2vw,24px)/1.15 var(--font-title);letter-spacing:-.02em;margin:0}
.sh p{margin:0;color:var(--faint);font-size:13px;max-width:640px}
h3{font:700 15px var(--font-title);margin:0;letter-spacing:-.01em}
.panel{background:var(--surface);border:1px solid var(--line);border-radius:var(--r-card);padding:18px 20px;min-width:0}
.grid2{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:14px}
.grid3{display:grid;grid-template-columns:1.25fr 1fr;gap:14px}
.grid2>*,.grid3>*,.hero-in>*{min-width:0}.top nav{min-width:0}
.scroll{overflow-x:auto}
.empty{color:var(--faint);margin:6px 0}
.note{margin:12px 0 0;font-size:13px;color:var(--muted)}
.note.warn{border-left:3px solid var(--warn);padding:8px 12px;background:rgba(255,200,87,.06);border-radius:0 var(--r-md) var(--r-md) 0}

/* filters */
.toolbar{display:flex;flex-wrap:wrap;gap:10px;align-items:end;padding:14px 16px;background:var(--surface);border:1px solid var(--line);border-radius:var(--r-card);margin-top:8px}
.toolbar .sp{flex:1}
.toolbar .links{display:flex;gap:6px;align-items:center}
.chips{display:flex;flex-wrap:wrap;gap:6px;margin-top:10px}
.fchip{display:inline-flex;align-items:center;gap:6px;height:28px;padding:0 6px 0 10px;border-radius:999px;background:rgba(232,71,159,.12);border:1px solid rgba(232,71,159,.35);color:var(--text);font-size:12px;font-weight:600}
.fchip span{color:var(--faint);font-weight:500}
.fchip a{display:grid;place-items:center;width:18px;height:18px;border-radius:50%;color:var(--muted)}
.fchip a:hover{background:rgba(255,255,255,.1);color:var(--text);text-decoration:none}

/* alerts */
.alerts{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(270px,100%),1fr));gap:12px}
.alert{display:flex;gap:14px;align-items:flex-start;padding:16px;background:var(--surface);border:1px solid var(--line);border-radius:var(--r-card);color:var(--text);transition:border-color .25s,transform .35s var(--ease),background .25s}
.alert:hover{text-decoration:none;transform:translateY(-2px);background:#251f2b}
.alert .tl{width:38px;height:38px;flex:none;border-radius:var(--r-md);display:grid;place-items:center}
.alert .tl .ic{width:19px;height:19px}
.alert b{display:block;font:700 15px/1.3 var(--font-title)}
.alert span{display:block;margin-top:3px;color:var(--muted);font-size:13px;line-height:1.45}
.alert.bad{border-color:rgba(224,122,34,.38)}.alert.bad .tl{background:rgba(224,122,34,.14);color:var(--bad);border:1px solid rgba(224,122,34,.4)}
.alert.warn{border-color:rgba(255,200,87,.3)}.alert.warn .tl{background:rgba(255,200,87,.12);color:var(--warn);border:1px solid rgba(255,200,87,.35)}
.alert.info .tl{background:rgba(255,255,255,.05);color:var(--muted);border:1px solid var(--line-strong)}
.alert.good{border-color:rgba(92,230,158,.3)}.alert.good .tl{background:rgba(92,230,158,.12);color:var(--good);border:1px solid rgba(92,230,158,.35)}

/* stat tiles */
.tiles{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(150px,100%),1fr));gap:12px}
.tile{position:relative;background:linear-gradient(180deg,var(--surface),rgba(32,27,37,.55));border:1px solid var(--line);border-radius:var(--r-card);padding:16px 18px 0;overflow:hidden;display:flex;flex-direction:column;min-height:132px}
.tile .k{font-size:13px;color:var(--muted);font-weight:600}
.tile .v{font:900 clamp(28px,2.6vw,36px)/1.05 var(--font-title);letter-spacing:-.035em;margin-top:6px;font-variant-numeric:tabular-nums;white-space:nowrap}
.tile .v small{font-size:.5em;letter-spacing:0;color:var(--muted);font-weight:700;margin-left:3px}
.tile .s{font-size:12px;color:var(--faint);margin-top:4px}
.tile .spark{margin-top:auto;width:calc(100% + 36px);margin-left:-18px;height:34px;display:block}
.spark polyline{fill:none;stroke:var(--accent-soft);stroke-width:1.6;vector-effect:non-scaling-stroke}
.spark polygon{fill:rgba(232,71,159,.13)}
.tile .bigmeter{margin:auto -18px 0;height:6px;background:rgba(255,255,255,.06)}
.tile .bigmeter i{display:block;height:100%;background:var(--crash)}
.tile.good .v{color:var(--good)}.tile.bad .v{color:var(--bad)}.tile.warn .v{color:var(--warn)}
.tile .pad{height:14px}

/* charts */
.chart{width:100%;height:auto;display:block;overflow:visible}
.chart .ax{fill:var(--faint);font-size:11px;font-variant-numeric:tabular-nums}
.chart .grid{stroke:rgba(255,255,255,.06);stroke-width:1}
.chart .tick{stroke:rgba(255,255,255,.035);stroke-width:1}
.chart .base,.chart .zero{stroke:rgba(255,255,255,.22);stroke-width:1}
.chart .med{stroke:var(--accent-soft);stroke-width:1;stroke-dasharray:4 5;opacity:.6}
.chart .med-l{fill:var(--accent-soft)}
.chart .pt{cursor:pointer;outline:none}
.chart .pt-in{transform-box:fill-box;transform-origin:center;transition:transform .5s var(--ease)}
.chart .pt circle{fill:var(--accent);fill-opacity:.78;stroke:var(--surface);stroke-width:2}
.chart .pt.crash circle{fill:var(--crash);fill-opacity:.95}
.chart .pt path{stroke:#fff;stroke-width:2;stroke-linecap:round}
.chart .pt.nofps circle{fill:var(--surface);stroke:var(--faint);stroke-width:1.5;stroke-dasharray:2 2}
.chart .pt.hot .pt-in,.chart .pt:focus-visible .pt-in{transform:scale(1.4)}
.chart .pt:focus-visible circle{stroke:var(--accent-soft)}
.js .chart:not(.in) .pt-in{transform:scale(0)}
.js .chart.in .pt-in{transition-delay:calc(min(var(--i),60) * 14ms)}
.js .chart.in .pt.hot .pt-in{transition-delay:0s}
.chart .b-ok{fill:var(--accent);opacity:.8}.chart .b-bad{fill:var(--crash)}
.chart .hit{fill:transparent}
.chart .bk{cursor:default}.chart .bk.hot .b-ok{opacity:1}.chart .bk.hot .hit{fill:rgba(255,255,255,.04)}
.js .chart .bk rect:not(.hit){transform-box:fill-box;transform-origin:bottom;transition:transform .8s var(--ease)}
.js .chart:not(.in) .bk rect:not(.hit){transform:scaleY(0)}
.chart .lane{stroke:rgba(255,255,255,.07)}
.chart .lbl{fill:var(--text);font:600 14px var(--font)}
.chart .lbl.mono{font:12px var(--mono)}
.chart .lnk{fill:var(--accent-soft);font-size:12px}
.chart a:hover .lnk{text-decoration:underline}
.chart .meta{fill:var(--text);font-size:12.5px;font-weight:600}
.chart .meta2{fill:var(--faint);font-size:12px}
.chart .medtick{stroke:var(--text);stroke-width:2.5;stroke-linecap:round}
.chart .val{fill:var(--text);font-size:12px;font-weight:700;font-variant-numeric:tabular-nums}
.chart .refdot{fill:var(--text)}
.chart .dl rect{transition:opacity .2s}.chart .dl.up rect{fill:var(--good);opacity:.85}.chart .dl.down rect{fill:var(--crash);opacity:.9}
.chart .dl.hot rect{opacity:1}
.chart-scroll{overflow-x:auto}.chart-scroll .chart{min-width:640px}
.legend{display:flex;flex-wrap:wrap;gap:6px 18px;font-size:12px;color:var(--muted);margin:0 0 10px}
.legend span{display:inline-flex;align-items:center;gap:7px}
.legend i{width:11px;height:11px;border-radius:50%;background:var(--accent);opacity:.85}
.legend i.big{width:16px;height:16px}
.legend i.crash{background:var(--crash);opacity:1;position:relative}
.legend i.crash::after{content:"×";position:absolute;inset:0;display:grid;place-items:center;color:#fff;font:900 10px/1 var(--font)}
.legend i.nofps{background:transparent;border:1.5px dashed var(--faint)}
.legend i.med{width:16px;height:0;border-radius:0;border-top:1.5px dashed var(--accent-soft);background:none}
.legend i.tick{width:3px;height:14px;border-radius:2px;background:var(--text)}
.tip{position:fixed;left:0;top:0;z-index:80;pointer-events:none;max-width:300px;padding:10px 12px;border-radius:var(--r-md);background:rgba(42,36,48,.96);border:1px solid var(--line-strong);box-shadow:0 18px 40px -12px rgba(0,0,0,.7);font-size:12.5px;line-height:1.5;opacity:0;transition:opacity .15s;font-variant-numeric:tabular-nums}
.tip.on{opacity:1}.tip b{display:block;font-size:13px;margin-bottom:2px}.tip span{display:block;color:var(--muted)}

/* bar lists */
.bars{list-style:none;margin:0;padding:0;display:grid;gap:12px}
.bars li{display:grid;grid-template-columns:minmax(0,1.3fr) minmax(0,1fr) auto;gap:14px;align-items:center}
.bars .l{display:flex;align-items:center;gap:8px;min-width:0;font-weight:600}
.bars .l code{font-size:11px;color:var(--faint);background:none;border:0;padding:0}
.bars .b{height:10px;border-radius:5px;background:rgba(255,255,255,.06);overflow:hidden}
.bars .b i{display:block;height:100%;border-radius:5px;background:var(--faint)}
.bars li.bad .b i{background:var(--crash)}.bars li.bad .l{color:var(--bad)}
.bars .v{font-variant-numeric:tabular-nums;font-weight:700;text-align:right;min-width:64px}
.bars .v small{color:var(--faint);font-weight:500;margin-left:4px}
.codes{list-style:none;margin:16px 0 0;padding:14px 0 0;border-top:1px solid var(--line);display:grid;gap:10px}
.codes li{display:grid;grid-template-columns:auto 1fr auto;gap:10px;align-items:baseline;font-size:13px}
.codes li span{color:var(--muted)}.codes b{font-variant-numeric:tabular-nums}

/* VRAM headroom */
.vb{display:grid;grid-template-columns:minmax(0,190px) minmax(0,1fr) auto;gap:14px;align-items:center;padding:8px 10px;margin:0 -10px;border-radius:var(--r-md);color:var(--text)}
.vb:hover{background:rgba(255,255,255,.04);text-decoration:none}
.vb .n{font-weight:600;min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}.vb .n small{color:var(--faint);font-weight:500;margin-left:6px}
.vb .tr{position:relative;height:12px;border-radius:6px;background:rgba(255,255,255,.06)}
.vb .tr i{position:absolute;left:0;top:0;bottom:0;border-radius:6px;background:var(--accent);opacity:.75}
.vb .tr::after{content:"";position:absolute;left:var(--lim);top:-4px;bottom:-4px;width:2px;border-radius:1px;background:var(--text);opacity:.7}
.vb.warn .tr i{background:var(--warn);opacity:.9}.vb.bad .tr i{background:var(--crash);opacity:1}
.vb .x{font-variant-numeric:tabular-nums;font-size:13px;text-align:right;white-space:nowrap}.vb .x em{font-style:normal;font-weight:700;margin-left:6px}
.vb.bad .x em{color:var(--bad)}.vb.warn .x em{color:var(--warn)}

/* tables */
table{border-collapse:collapse;width:100%;font-size:13px;font-variant-numeric:tabular-nums}
th,td{padding:9px 10px;border-bottom:1px solid var(--line);text-align:left;white-space:nowrap}
th{color:var(--faint);font-weight:600;font-size:12px;cursor:pointer;user-select:none;position:relative}
th:hover{color:var(--text)}
th[data-dir="1"]::after{content:" ↑"}th[data-dir="0"]::after{content:" ↓"}
tbody tr{transition:background .15s}
tbody tr:hover td{background:rgba(255,255,255,.03)}
tbody tr:last-child td{border-bottom:0}
tr.best td{background:rgba(92,230,158,.08)}tr.best td:first-child{box-shadow:inset 3px 0 0 var(--good)}
tr.regress td{background:rgba(224,122,34,.08)}tr.regress td:first-child{box-shadow:inset 3px 0 0 var(--crash)}
tr.base td{background:rgba(232,71,159,.08)}
tr:target td{background:rgba(232,71,159,.16)}
td.diff,span.diff{background:rgba(255,200,87,.12);box-shadow:inset 2px 0 0 var(--warn)}
span.diff{padding:0 4px;border-radius:3px}
.meter,.vm{display:inline-block;width:46px;height:6px;border-radius:3px;background:rgba(255,255,255,.08);vertical-align:middle;margin-right:8px;overflow:hidden}
.meter i,.vm i{display:block;height:100%;border-radius:3px;background:var(--faint)}
.meter.good i{background:var(--good)}.meter.warn i{background:var(--warn)}.meter.bad i{background:var(--crash)}
.vm i{background:var(--accent)}.vm.warn i{background:var(--warn)}.vm.bad i{background:var(--crash)}
.pill{display:inline-flex;align-items:center;gap:5px;height:22px;padding:0 9px;border-radius:999px;font-size:12px;font-weight:600;background:rgba(255,255,255,.06);color:var(--muted);border:1px solid var(--line)}
.pill.bad{background:rgba(224,122,34,.14);color:var(--bad);border-color:rgba(224,122,34,.4)}
.pill .ic{width:11px;height:11px;vertical-align:0}
.tag{display:inline-flex;align-items:center;height:20px;padding:0 8px;border-radius:999px;background:rgba(92,230,158,.12);color:var(--good);border:1px solid rgba(92,230,158,.3);font-size:11px;font-weight:700;margin-left:6px}
.tag.x{background:rgba(232,71,159,.12);color:var(--accent-soft);border-color:rgba(232,71,159,.35)}
.open{font-weight:700}
.tblbar{display:flex;flex-wrap:wrap;gap:10px;align-items:center;justify-content:space-between;margin-bottom:12px}
.search{position:relative;display:flex;align-items:center}
.search .ic{position:absolute;left:10px;color:var(--faint);pointer-events:none}
.search input{padding-left:32px;width:min(320px,70vw)}
.count{color:var(--faint);font-size:12px}

/* combos */
.classes{display:grid;gap:14px}
.cls-h{display:flex;flex-wrap:wrap;gap:8px 16px;align-items:baseline;margin-bottom:8px}
.cls-h span{color:var(--faint);font-size:13px}

/* PCs bars */
.pcb{display:grid;grid-template-columns:minmax(0,280px) minmax(0,1fr) auto;gap:14px;align-items:center;padding:7px 0;border-bottom:1px solid var(--line)}
.pcb:last-child{border-bottom:0}
.pcb .n{min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;font-weight:600}.pcb .n small{color:var(--faint);font-weight:500}
.pcb .tr{position:relative;height:12px;border-radius:6px;background:rgba(255,255,255,.06)}
.pcb .tr i{position:absolute;left:0;top:0;bottom:0;border-radius:6px;background:linear-gradient(90deg,var(--accent),var(--accent-soft))}
.pcb .tr b{position:absolute;top:-3px;bottom:-3px;width:3px;border-radius:2px;background:var(--text)}
.pcb .x{font-variant-numeric:tabular-nums;font-size:13px;text-align:right;white-space:nowrap}.pcb .x small{color:var(--faint)}

/* session page */
.kv{display:grid;grid-template-columns:minmax(110px,auto) 1fr;gap:8px 18px;margin:12px 0 0;font-size:13px}
.kv dt{color:var(--faint)}.kv dd{margin:0;overflow-wrap:anywhere;font-variant-numeric:tabular-nums}
details.raw{margin-top:14px}
details.raw summary{cursor:pointer;color:var(--muted);font-weight:600;padding:8px 0}
pre{margin:0;background:var(--sunken);border:1px solid var(--line);border-radius:var(--r-md);padding:12px;overflow:auto;max-height:520px;font:12px/1.55 var(--mono);color:#ddd6e3}
.log{background:var(--sunken);border:1px solid var(--line);border-radius:var(--r-md);max-height:620px;overflow:auto;font:12px/1.6 var(--mono);color:#d9d2df;padding:8px 0;counter-reset:ln}
.log .ln{display:block;white-space:pre;padding:0 14px 0 0}
.log .ln::before{content:attr(data-n);display:inline-block;width:52px;padding-right:12px;text-align:right;color:#5d5665;user-select:none}
.log .ln.w{background:rgba(255,200,87,.07);color:#ffe2a3}
.log .ln.e{background:rgba(224,122,34,.12);color:#ffc7a1}
.log .ln[hidden]{display:none}
.gauge{margin-top:auto;padding-bottom:16px}
.gauge .tr{position:relative;height:8px;border-radius:4px;background:rgba(255,255,255,.07)}
.gauge .tr i{position:absolute;left:0;top:0;bottom:0;border-radius:4px;background:var(--accent)}
.gauge.warn .tr i{background:var(--warn)}.gauge.bad .tr i{background:var(--crash)}

/* login */
.login-hero{min-height:100vh;margin:0;padding:24px;align-items:center;justify-content:center}
.login-hero::after{background:radial-gradient(60% 60% at 50% 50%,rgba(23,20,27,.55),rgba(23,20,27,.9))}
form.login{width:min(400px,100%);background:rgba(32,27,37,.82);backdrop-filter:blur(16px);-webkit-backdrop-filter:blur(16px);border:1px solid var(--line-strong);border-radius:16px;padding:28px;display:flex;flex-direction:column;gap:10px;box-shadow:0 40px 80px -30px rgba(0,0,0,.8)}
form.login .mark{width:40px;height:40px}
form.login h1{font:900 30px/1.05 var(--font-title);letter-spacing:-.03em;margin:8px 0 0}
form.login p{margin:0 0 6px;color:var(--muted)}
form.login input{height:44px;width:100%}
form.login button{height:46px;justify-content:center;font-size:15px;margin-top:6px}
.err{color:var(--bad);background:rgba(224,122,34,.1);border:1px solid rgba(224,122,34,.35);border-radius:var(--r-md);padding:8px 12px;margin:0}

.foot{color:var(--faint);font-size:12px;padding-top:24px;padding-bottom:40px;border-top:1px solid var(--line);display:flex;flex-wrap:wrap;gap:8px 20px;justify-content:space-between}

@media (max-width:980px){.grid2,.grid3{grid-template-columns:1fr}.hero-in{grid-template-columns:1fr}.last{max-width:none}}
@media (max-width:760px){
 .wrap{padding:0 16px}.brand small{display:none}.top .wrap{gap:10px}.top nav a{padding:7px 9px;font-size:13px}
 .hero{padding:96px 0 28px;min-height:320px}.lead{font-size:15px}
 .hero::after{background:linear-gradient(0deg,var(--bg) 0%,rgba(23,20,27,.75) 55%,rgba(23,20,27,.55) 100%)}
 .bars li{grid-template-columns:1fr auto}.bars .b{grid-column:1/-1;grid-row:2}
 .vb,.pcb{grid-template-columns:1fr auto}.vb .tr,.pcb .tr{grid-column:1/-1;grid-row:2}
 .toolbar label{flex:1 1 40%}.toolbar select,.toolbar input[type=date]{width:100%}
}
@media (prefers-reduced-motion:reduce){
 html{scroll-behavior:auto}*,*::before,*::after{animation:none!important;transition:none!important}
 h1 .ch,.fade{transform:none!important;opacity:1!important}
 .js .chart .pt-in,.js .chart .bk rect{transform:none!important}
}
"""

JS = r"""
(function(){
var d=document,R=matchMedia('(prefers-reduced-motion: reduce)').matches;
d.documentElement.classList.add('js');

/* top bar + progress */
var bar=d.querySelector('.top'),pg=d.querySelector('.progress');
function onS(){var y=scrollY,h=d.documentElement.scrollHeight-innerHeight;if(bar)bar.classList.toggle('solid',y>8);if(pg)pg.style.transform='scaleX('+(h>0?y/h:0)+')'}
addEventListener('scroll',onS,{passive:true});onS();

/* headline: words of letters that rise in */
d.querySelectorAll('[data-split]').forEach(function(el,li){
 var t=el.textContent,n=0;el.setAttribute('aria-label',t);el.textContent='';
 t.split(' ').forEach(function(word,wi){
  if(wi)el.appendChild(d.createTextNode(' '));
  var w=d.createElement('span');w.className='w';w.setAttribute('aria-hidden','true');
  word.split('').forEach(function(c){var s=d.createElement('span');s.className='ch';s.textContent=c;s.style.transitionDelay=(.06+li*.14+(n++)*.022)+'s';w.appendChild(s)});
  el.appendChild(w)});
});
requestAnimationFrame(function(){requestAnimationFrame(function(){d.body.classList.add('ready')})});

/* count-up */
function count(el){var to=+el.dataset.count,dec=+(el.dataset.dec||0),suf=el.dataset.suf||'';if(R||!isFinite(to))return;
 var t0=performance.now(),D=1200;(function f(t){var k=Math.min(1,(t-t0)/D),e=1-Math.pow(1-k,3);el.textContent=(to*e).toFixed(dec)+suf;if(k<1)requestAnimationFrame(f)})(t0)}
var io=new IntersectionObserver(function(es){es.forEach(function(e){if(!e.isIntersecting)return;var el=e.target;
 if(el.dataset.count!==undefined)count(el);else el.classList.add('in');io.unobserve(el)})},{threshold:.2});
d.querySelectorAll('[data-count],.chart').forEach(function(el){io.observe(el)});

/* tooltip */
var tip=d.createElement('div');tip.className='tip';tip.setAttribute('role','tooltip');d.body.appendChild(tip);var cur=null;
function fill(el){tip.textContent='';(el.dataset.tip||'').split('\n').forEach(function(l,i){var p=d.createElement(i?'span':'b');p.textContent=l;tip.appendChild(p)})}
function place(x,y){var w=tip.offsetWidth,h=tip.offsetHeight,L=x+16,T=y+16;if(L+w>innerWidth-8)L=x-w-16;if(T+h>innerHeight-8)T=y-h-16;tip.style.transform='translate('+Math.max(8,L)+'px,'+Math.max(8,T)+'px)'}
function show(el,x,y){if(cur)cur.classList.remove('hot');cur=el;el.classList.add('hot');fill(el);tip.classList.add('on');place(x,y)}
function hide(){if(cur)cur.classList.remove('hot');cur=null;tip.classList.remove('on')}
d.addEventListener('pointerover',function(e){var el=e.target.closest&&e.target.closest('[data-tip]');if(el&&el!==cur)show(el,e.clientX,e.clientY)});
d.addEventListener('pointermove',function(e){if(cur)place(e.clientX,e.clientY)});
d.addEventListener('pointerout',function(e){if(cur&&!cur.contains(e.relatedTarget))hide()});
d.addEventListener('focusin',function(e){var el=e.target.closest&&e.target.closest('[data-tip]');if(el){var r=el.getBoundingClientRect();show(el,r.right,r.top)}});
d.addEventListener('focusout',hide);addEventListener('scroll',hide,{passive:true});

/* a mark or row that names a session opens it (the link is the table row's) */
function openSid(el,e){var a=d.querySelector('#s-'+el.dataset.sid+' a.open');if(a){if(e)e.preventDefault();location.href=a.href}}
d.addEventListener('click',function(e){var el=e.target.closest&&e.target.closest('[data-sid]');if(el)openSid(el,e)});
d.addEventListener('keydown',function(e){if(e.key!=='Enter')return;var el=e.target.closest&&e.target.closest('[data-sid]');if(el)openSid(el,e)});

/* sortable tables */
d.querySelectorAll('table.sortable').forEach(function(tb){tb.querySelectorAll('th').forEach(function(th,i){th.tabIndex=0;
 function go(){var body=tb.tBodies[0],rows=[].slice.call(body.rows),dir=th.dataset.dir==='1'?-1:1;tb.querySelectorAll('th').forEach(function(o){delete o.dataset.dir});th.dataset.dir=dir===1?'1':'0';
  var v=function(r){var t=(r.cells[i]||{}).innerText||'',n=parseFloat(t.replace(/[^0-9.\-]/g,''));return isNaN(n)?t.toLowerCase():n};
  rows.sort(function(a,b){var x=v(a),y=v(b);if(typeof x!==typeof y){x=String(x);y=String(y)}return(x>y?1:x<y?-1:0)*dir});rows.forEach(function(r){body.appendChild(r)})}
 th.addEventListener('click',go);th.addEventListener('keydown',function(e){if(e.key==='Enter'){e.preventDefault();go()}})})});

/* table search */
d.querySelectorAll('[data-filter]').forEach(function(inp){var tb=d.querySelector(inp.dataset.filter),out=d.querySelector(inp.dataset.count);if(!tb)return;
 inp.addEventListener('input',function(){var q=inp.value.trim().toLowerCase(),n=0;[].forEach.call(tb.tBodies[0].rows,function(r){var ok=!q||r.innerText.toLowerCase().indexOf(q)>=0;r.hidden=!ok;if(ok)n++});if(out)out.textContent=n+' visíveis'})});

/* log viewer */
var lg=d.getElementById('log');
if(lg){var lq=d.getElementById('logq'),lo=d.getElementById('logonly'),lines=[].slice.call(lg.querySelectorAll('.ln')),lc=d.getElementById('logc');
 function lf(){var q=(lq.value||'').toLowerCase(),only=lo.checked,n=0;lines.forEach(function(l){var ok=(!only||l.classList.contains('w')||l.classList.contains('e'))&&(!q||l.textContent.toLowerCase().indexOf(q)>=0);l.hidden=!ok;if(ok)n++});lc.textContent=n+' linhas'}
 lq.addEventListener('input',lf);lo.addEventListener('change',lf);lg.scrollTop=lg.scrollHeight}

/* WebGL hero: a slow contour field in the brand pink (warmer as the crash rate grows) with a
   ripple that follows the pointer. Plain WebGL, no library; the CSS gradient stays without it. */
var hero=d.querySelector('.hero'),cv=hero&&hero.querySelector('canvas');
if(!cv)return;
var g=null;try{g=cv.getContext('webgl',{antialias:false,alpha:false,depth:false,preserveDrawingBuffer:true,powerPreference:'low-power'})}catch(e){}
if(!g)return;
var der=!!g.getExtension('OES_standard_derivatives');
var fs=(der?'#extension GL_OES_standard_derivatives : enable\n':'')+'precision mediump float;uniform vec2 uR,uM;uniform float uT,uV,uIn,uHeat;'+
'float h(vec2 p){return fract(sin(dot(p,vec2(127.1,311.7)))*43758.5453);}'+
'float n(vec2 p){vec2 i=floor(p),f=fract(p),u=f*f*(3.-2.*f);return mix(mix(h(i),h(i+vec2(1,0)),u.x),mix(h(i+vec2(0,1)),h(i+vec2(1,1)),u.x),u.y);}'+
'float fbm(vec2 p){float v=0.,a=.5;for(int i=0;i<5;i++){v+=a*n(p);p=p*2.03+vec2(1.7,9.2);a*=.5;}return v;}'+
'void main(){vec2 uv=gl_FragCoord.xy/uR;vec2 asp=vec2(uR.x/uR.y,1.);vec2 p=uv*asp;'+
'float dm=length((uv-uM)*asp);float ring=sin(dm*24.-uT*2.4)*exp(-dm*4.5);vec2 dir=normalize((uv-uM)*asp+1e-4);'+
'p+=dir*ring*(.012+.045*uV);'+
'float q=fbm(p*1.3+vec2(uT*.022,-uT*.016));float e=fbm(p*2.1+q*1.9+vec2(-uT*.028,uT*.019));'+
'vec3 bg=vec3(.090,.078,.106),pink=vec3(.91,.28,.62),hot=vec3(.88,.48,.13),vio=vec3(.32,.17,.45);vec3 tint=mix(pink,hot,uHeat);'+
'vec3 c=mix(bg,vio*.62,smoothstep(.28,.86,q));c=mix(c,tint*.5,smoothstep(.55,.95,e)*.55);'+
'float k=e*10.;float l=abs(fract(k)-.5);'+(der?'float w=fwidth(k)*1.2;float line=1.-smoothstep(0.,w,l-.0);':'float line=1.-smoothstep(.0,.06,l);')+
'c+=tint*line*(.07+.20*smoothstep(.35,.9,e));c+=tint*exp(-dm*3.2)*.10;'+
'gl_FragColor=vec4(mix(bg,c,uIn),1.);}';
function sh(t,s){var o=g.createShader(t);g.shaderSource(o,s);g.compileShader(o);return g.getShaderParameter(o,g.COMPILE_STATUS)?o:null}
var v=sh(g.VERTEX_SHADER,'attribute vec2 a;void main(){gl_Position=vec4(a,0.,1.);}'),f=sh(g.FRAGMENT_SHADER,fs);if(!v||!f)return;
var pr=g.createProgram();g.attachShader(pr,v);g.attachShader(pr,f);g.linkProgram(pr);if(!g.getProgramParameter(pr,g.LINK_STATUS))return;g.useProgram(pr);
var b=g.createBuffer();g.bindBuffer(g.ARRAY_BUFFER,b);g.bufferData(g.ARRAY_BUFFER,new Float32Array([-1,-1,3,-1,-1,3]),g.STATIC_DRAW);
var al=g.getAttribLocation(pr,'a');g.enableVertexAttribArray(al);g.vertexAttribPointer(al,2,g.FLOAT,false,0,0);
var U={};['uR','uM','uT','uV','uIn','uHeat'].forEach(function(k){U[k]=g.getUniformLocation(pr,k)});
g.uniform1f(U.uHeat,Math.min(1,Math.max(0,+hero.dataset.heat||0)));
function size(){var dpr=Math.min(devicePixelRatio||1,1.25),w=hero.clientWidth,h=hero.clientHeight;cv.width=Math.max(1,w*dpr|0);cv.height=Math.max(1,h*dpr|0);g.viewport(0,0,cv.width,cv.height);g.uniform2f(U.uR,cv.width,cv.height);if(R&&U.ready)draw(performance.now())}
addEventListener('resize',size);size();U.ready=1;
var mx=.72,my=.55,tx=.72,ty=.55,vel=0,vis=true,t0=performance.now();
hero.addEventListener('pointermove',function(e){var r=hero.getBoundingClientRect();tx=(e.clientX-r.left)/r.width;ty=1-(e.clientY-r.top)/r.height});
new IntersectionObserver(function(es){vis=es[0].isIntersecting}).observe(hero);
function draw(now){var t=(now-t0)/1000,px=mx,py=my;mx+=(tx-mx)*.07;my+=(ty-my)*.07;vel+=(Math.min(1,Math.hypot(mx-px,my-py)*40)-vel)*.08;
 g.uniform1f(U.uT,R?8:t);g.uniform1f(U.uV,vel);g.uniform1f(U.uIn,R?1:Math.min(1,t/1.4));g.uniform2f(U.uM,mx,my);g.drawArrays(g.TRIANGLES,0,3)}
hero.classList.add('gl-on');
if(R){draw(t0);return}
(function loop(now){requestAnimationFrame(loop);if(vis&&!d.hidden)draw(now)})(t0);
})();
"""


def page(title: str, body: str, status: int = 200) -> HTMLResponse:
    doc = (f'<!doctype html><html lang="pt-BR"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">'
           f'<meta name="robots" content="noindex"><meta name="theme-color" content="#17141b"><title>{esc(title)}</title><style>{CSS}</style></head>'
           f'<body>{body}<script>{JS}</script></body></html>')
    return HTMLResponse(doc, status_code=status, headers=SECURITY_HEADERS)


NAV = (("sessions", "/admin", "Sessões"), ("pcs", "/admin/pcs", "PCs"), ("exp", "/admin/experiments", "Experimentos A/B"))


def shell(active: str, hero_html: str, main_html: str) -> str:
    nav = "".join(f'<a href="{h}"{" aria-current=page" if k == active else ""}>{t}</a>' for k, h, t in NAV)
    return (f'<div class="progress"></div><header class="top"><div class="wrap"><a class="brand" href="/admin">{MARK}<span>Project Alpha</span><small>painel</small></a>'
            f'<nav aria-label="Seções do painel">{nav}</nav><form method="post" action="/admin/logout"><button class="ghost" type="submit">Sair</button></form></div></header>'
            f'{hero_html}<main class="wrap">{main_html}</main>'
            '<footer class="wrap foot"><span>Project Alpha · painel de telemetria. Horários em UTC.</span><span>Os dados das sessões apagam sozinhos depois do período de retenção do servidor.</span></footer>')


def hero(line1: str, line2: str, lead: str, chip: str = "", heat: float = 0.0, aside: str = "") -> str:
    """line1/line2: plain text (escaped here). lead/chip/aside: HTML."""
    return (f'<section class="hero" data-heat="{heat:.3f}"><canvas aria-hidden="true"></canvas><div class="wrap hero-in"><div>{chip}'
            f'<h1><span class="line" data-split>{esc(line1)}</span><span class="line accent-line" data-split>{esc(line2)}</span></h1>'
            f'<p class="lead fade">{lead}</p></div>{aside}</div></section>')


def section(id_: str, title: str, body: str, sub: str = "") -> str:
    return f'<section class="blk" id="{id_}"><div class="sh"><h2>{esc(title)}</h2>{f"<p>{sub}</p>" if sub else ""}</div>{body}</section>'


def login_page(message: str = "", status: int = 401) -> HTMLResponse:
    err = f'<p class="err" role="alert">{esc(message)}</p>' if message else ""
    return page(
        "Project Alpha · entrar",
        f"""<section class="hero login-hero" data-heat="0"><canvas aria-hidden="true"></canvas><form class="login" method="post" action="/admin/login" autocomplete="off">
{MARK}<h1>Painel do Project Alpha</h1><p>Cole o ADMIN_TOKEN configurado no servidor.</p>{err}
<label for="tok">Token</label><input id="tok" type="password" name="token" required autofocus><button class="primary" type="submit">Entrar</button></form></section>""",
        status,
    )


def options(name: str, label: str, values: list[str], current: str) -> str:
    opts = '<option value="">todas</option>' + "".join(f'<option value="{esc(v)}"{" selected" if v == current else ""}>{esc(v)}</option>' for v in values)
    return f'<label>{esc(label)}<select name="{name}">{opts}</select></label>'


FILTER_LABELS = {"from": "desde", "to": "até", "vendor": "fabricante", "vram": "VRAM", "ram": "RAM", "version": "launcher", "commit": "runtime", "exp": "experimentos", "base": "referência"}


def filter_chips(action: str, q: dict[str, str]) -> str:
    if not q:
        return ""
    chips = []
    for k, v in q.items():
        rest = urlencode({kk: vv for kk, vv in q.items() if kk != k})
        shown = "incluídos" if k == "exp" else v
        chips.append(f'<span class="fchip"><span>{esc(FILTER_LABELS.get(k, k))}</span>{esc(shown)}<a href="{action}{"?" + esc(rest) if rest else ""}" aria-label="Tirar o filtro {esc(FILTER_LABELS.get(k, k))}">{ICON_X}</a></span>')
    return f'<div class="chips">{"".join(chips)}</div>'


def csv_safe(v: Any) -> Any:
    """No spreadsheet formulas from user-supplied text."""
    if isinstance(v, str) and v[:1] in ("=", "+", "@", "\t", "\r") or (isinstance(v, str) and v[:1] == "-" and not re.match(r"^-?\d+(\.\d+)?$", v)):
        return "'" + v
    return v


# ---------------------------------------------------------------------------------------------
# Routes
# ---------------------------------------------------------------------------------------------


def register(app: FastAPI, cfg: Any, store: S.SessionStore, client_ip: Callable[[Request], str]) -> None:
    token = cfg.admin_token
    if not token:
        return  # no admin routes at all: /admin is a 404
    key = token.encode()
    throttle = Throttle()
    app.state.admin_throttle = throttle

    def sign(exp: int) -> str:
        return hmac.new(key, f"pa-admin:{exp}".encode(), hashlib.sha256).hexdigest()

    def cookie_ok(request: Request) -> bool:
        raw = request.cookies.get(COOKIE, "")
        exp_s, _, sig = raw.partition(".")
        if not exp_s.isdigit() or int(exp_s) < time.time():
            return False
        return hmac.compare_digest(sig.encode(), sign(int(exp_s)).encode())

    def bearer(request: Request) -> str | None:
        h = request.headers.get("authorization", "")
        return h[7:].strip() if h[:7].lower() == "bearer " else None

    def check(request: Request) -> str:
        """"ok", "none" (no credentials), "bad" (wrong bearer) or "throttled"."""
        if cookie_ok(request):
            return "ok"
        b = bearer(request)
        if b is None:
            return "none"
        ip = client_ip(request)
        if throttle.blocked(ip):
            return "throttled"
        if hmac.compare_digest(b.encode(), key):
            return "ok"
        throttle.fail(ip)
        return "bad"

    def deny(state: str, html_page: bool) -> Response:
        if state == "throttled":
            return PlainTextResponse("Muitas tentativas. Tente de novo em 15 minutos.", status_code=429, headers={**SECURITY_HEADERS, "Retry-After": "900"})
        if html_page and state == "none":
            return login_page()
        return PlainTextResponse("Não autorizado.", status_code=401, headers={**SECURITY_HEADERS, "WWW-Authenticate": "Bearer"})

    @app.post("/admin/login")
    async def login(request: Request) -> Response:
        ip = client_ip(request)
        if throttle.blocked(ip):
            return login_page("Muitas tentativas. Tente de novo em 15 minutos.", 429)
        raw = b""
        async for chunk in request.stream():
            raw += chunk
            if len(raw) > 4096:
                return login_page("Pedido grande demais.", 413)
        given = (parse_qs(raw.decode("utf-8", "replace")).get("token") or [""])[0].strip()
        if not given or not hmac.compare_digest(given.encode(), key):
            throttle.fail(ip)
            return login_page("Token incorreto.")
        exp = int(time.time()) + COOKIE_TTL_S
        resp = RedirectResponse("/admin", status_code=303, headers=SECURITY_HEADERS)
        resp.set_cookie(COOKIE, f"{exp}.{sign(exp)}", max_age=COOKIE_TTL_S, path="/admin", httponly=True, secure=True, samesite="strict")
        return resp

    @app.post("/admin/logout")
    async def logout() -> Response:
        resp = RedirectResponse("/admin", status_code=303, headers=SECURITY_HEADERS)
        resp.delete_cookie(COOKIE, path="/admin", httponly=True, secure=True, samesite="strict")
        return resp

    @app.get("/admin")
    async def dashboard(request: Request) -> Response:
        state = check(request)
        if state != "ok":
            return deny(state, html_page=True)
        f = S.Filters.from_query(request.query_params)
        rows = store.rows(f)
        data = S.dashboard_data(rows, cfg.admin_min_combo)
        hidden = store.count(f.but("only")) if f.experiments == "exclude" else 0
        return page("Project Alpha · sessões", render_dashboard(data, rows, f, store, hidden))

    def baseline_of(request: Request) -> str:
        b = (request.query_params.get("base") or "").strip()
        return b if S.EXPERIMENT.match(b) else S.EXPERIMENT_BASELINE

    @app.get("/admin/pcs")
    async def pcs_page(request: Request) -> Response:
        state = check(request)
        if state != "ok":
            return deny(state, html_page=True)
        f = S.Filters.from_query(request.query_params)
        gpu = (request.query_params.get("gpu") or "").strip()
        rows = [r for r in store.rows(f) if not gpu or r["gpu_name"] == gpu]
        return page("Project Alpha · PCs", render_pcs(S.pcs_data(rows), gpu, store.distinct("gpu_name")))

    @app.get("/admin/experiments")
    async def experiments_page(request: Request) -> Response:
        state = check(request)
        if state != "ok":
            return deny(state, html_page=True)
        f = S.Filters.from_query(request.query_params).but("only")
        data = S.experiments_data(store.rows(f), baseline_of(request))
        return page("Project Alpha · experimentos A/B", render_experiments(data, f, store))

    @app.get("/admin/experiments.csv")
    async def experiments_csv(request: Request) -> Response:
        state = check(request)
        if state != "ok":
            return deny(state, html_page=False)
        rows = store.rows(S.Filters.from_query(request.query_params).but("only"))
        cols = ("experiment", "prefix") + tuple(c for c in S.CSV_COLUMNS if c != "experiment")
        buf = io.StringIO()
        w = csv.writer(buf)
        w.writerow(cols)
        for r in sorted(rows, key=lambda r: (r["experiment"], r["created_at"])):
            r = {**r, "prefix": S.experiment_prefix(r["experiment"]), "install": r["install_hash"][:16], "created_at": datetime.fromtimestamp(r["created_at"], timezone.utc).isoformat().replace("+00:00", "Z")}
            w.writerow([csv_safe(r.get(c)) for c in cols])
        name = f"project-alpha-experimentos-{datetime.now(timezone.utc):%Y%m%d}.csv"
        return Response("﻿" + buf.getvalue(), media_type="text/csv; charset=utf-8", headers={**SECURITY_HEADERS, "Content-Disposition": f'attachment; filename="{name}"'})

    @app.get("/admin/sessions/{sid}")
    async def session_page(request: Request, sid: str) -> Response:
        state = check(request)
        if state != "ok":
            return deny(state, html_page=True)
        row = store.get(sid) if _SID.match(sid) else None
        if not row:
            return page("Sessão não encontrada", shell("sessions", "", '<section class="blk"><h2>Sessão não encontrada</h2><p class="muted">Ela pode ter passado do período de retenção ou o endereço está errado.</p><p><a class="btn" href="/admin">Voltar ao painel</a></p></section>'), 404)
        return page(f"Sessão {sid}", render_session(row, store.log_text(sid) or ""))

    @app.get("/admin/sessions/{sid}/log.txt")
    async def session_log(request: Request, sid: str) -> Response:
        state = check(request)
        if state != "ok":
            return deny(state, html_page=False)
        text = store.log_text(sid) if _SID.match(sid) else None
        if text is None:
            return PlainTextResponse("não encontrado", status_code=404, headers=SECURITY_HEADERS)
        return PlainTextResponse(text, headers={**SECURITY_HEADERS, "Content-Disposition": f'attachment; filename="sessao-{sid}.txt"'})

    @app.get("/admin/export.csv")
    async def export_csv(request: Request) -> Response:
        state = check(request)
        if state != "ok":
            return deny(state, html_page=False)
        rows = store.rows(S.Filters.from_query(request.query_params))
        buf = io.StringIO()
        w = csv.writer(buf)
        w.writerow(S.CSV_COLUMNS)
        for r in rows:
            r = {**r, "install": r["install_hash"][:16], "created_at": datetime.fromtimestamp(r["created_at"], timezone.utc).isoformat().replace("+00:00", "Z")}
            w.writerow([csv_safe(r.get(c)) for c in S.CSV_COLUMNS])
        name = f"project-alpha-sessoes-{datetime.now(timezone.utc):%Y%m%d}.csv"
        return Response("﻿" + buf.getvalue(), media_type="text/csv; charset=utf-8", headers={**SECURITY_HEADERS, "Content-Disposition": f'attachment; filename="{name}"'})


# ---------------------------------------------------------------------------------------------
# Pages
# ---------------------------------------------------------------------------------------------


def regressions(d: dict) -> list[dict]:
    """Builds with at least 10 sessions whose crash rate is well above the period's."""
    overall = d["totals"]["crash_rate"] or 0
    return [v for v in d["versions"] if v["sessions"] >= 10 and (v["crash_rate"] or 0) > max(overall * 1.5, overall + 0.05)]


def alerts_html(rows: list[dict], d: dict) -> str:
    """What needs a look, worked out from the period's sessions: each card links to the detail."""
    items: list[tuple[str, str, str, str, str]] = []
    measured = [r for r in rows if r.get("vram_peak_mb") and r.get("vram_budget_mb")]
    near = [r for r in measured if r["vram_peak_mb"] >= 0.98 * r["vram_budget_mb"]]
    if near:
        worst = max(near, key=lambda r: r["vram_peak_mb"] / r["vram_budget_mb"])
        over = sum(1 for r in near if r["vram_peak_mb"] > r["vram_budget_mb"])
        ratio = worst["vram_peak_mb"] / worst["vram_budget_mb"]
        items.append(("bad" if over else "warn", ICON_MEM, f"{plural(len(near), 'sessão chegou', 'sessões chegaram')} ao limite de VRAM",
                      (f"{plural(over, 'passou', 'passaram')} do orçamento. " if over else "")
                      + f"Pior caso: {short_gpu(worst['gpu_name'])}, {worst['vram_peak_mb']} de {worst['vram_budget_mb']} MB ({ratio * 100:.0f}%).", "#vram"))
    crashes = [r for r in rows if r["exit_reason"] in S.CRASH_KINDS]
    if crashes:
        last = max(crashes, key=lambda r: r["created_at"])
        kinds = ", ".join(f"{v}× {exit_label(k).lower()}" for k, v in Counter(r["exit_reason"] for r in crashes).most_common())
        items.append(("bad", ICON_CRASH, f"{plural(len(crashes), 'sessão terminou', 'sessões terminaram')} em problema",
                      f"{kinds}. A última foi numa {short_gpu(last['gpu_name'])} em {when_short(last['created_at'])}.", f"#s-{last['id']}"))
    for k, v in d["device_removed"][:2]:
        items.append(("warn", ICON_GPU, f"device_removed {k}", f"{DEVICE_REMOVED_NAMES.get(k, 'Código do Direct3D sem nome conhecido')}. {plural(v, 'sessão', 'sessões')}.", "#exits"))
    overall = d["totals"]["crash_rate"] or 0
    for v in regressions(d)[:2]:
        items.append(("bad", ICON_BUILD, f"Launcher {v['launcher_version']} com mais crash que a média",
                      f"{pct(v['crash_rate'])} em {v['sessions']} sessões, contra {pct(overall)} no período (runtime {v['runtime_commit']}).", "#builds"))
    nofps = sum(1 for r in rows if r["avg_fps"] is None)
    if nofps:
        items.append(("info", ICON_INFO, f"{plural(nofps, 'sessão', 'sessões')} sem fps medido",
                      "O relatório não trouxe fps e o trecho de log não tinha a linha de fps. Ficam fora das medianas de fps.", "#sessions"))
    if not items:
        items.append(("good", ICON_CHECK, "Nada fora do normal", "Nenhum crash, nenhuma sessão no limite de VRAM e nenhuma build com regressão no período.", "#timeline"))
    return '<div class="alerts">' + "".join(
        f'<a class="alert {tone}" href="{esc(href)}"><span class="tl">{icon}</span><span><b>{esc(title)}</b><span>{esc(detail)}</span></span></a>'
        for tone, icon, title, detail, href in items
    ) + "</div>"


def tiles_html(rows: list[dict], d: dict) -> str:
    t = d["totals"]
    chrono = sorted(rows, key=lambda r: r["created_at"])
    hours, acc = [], 0.0
    for r in chrono:
        acc += (r["duration_s"] or 0) / 3600
        hours.append(acc)
    p1 = S.median(r.get("p1_low_fps") for r in rows)
    ratios = [r["vram_peak_mb"] / r["vram_budget_mb"] for r in chrono if r.get("vram_peak_mb") and r.get("vram_budget_mb")]
    med_ratio = S.median(ratios)
    near = sum(1 for x in ratios if x >= 0.98)
    longest = max((r["duration_s"] or 0 for r in rows), default=0)
    cr = t["crash_rate"]

    def tile(k: str, v: str, s: str, foot: str, tone: str = "", count: float | None = None, dec: int = 0, suf: str = "") -> str:
        data = f' data-count="{count}" data-dec="{dec}" data-suf="{esc(suf)}"' if count is not None else ""
        return f'<div class="tile {tone}"><span class="k">{esc(k)}</span><span class="v"><span{data}>{v}</span></span><span class="s">{s}</span>{foot or "<span class=pad></span>"}</div>'

    out = [
        tile("Horas jogadas", num(t["hours"]), f"em {plural(t['installs'], 'PC', 'PCs')}", spark(hours), count=round(t["hours"], 1), dec=1),
        tile("Terminaram em problema", pct(cr), f"{t['crashes']} de {plural(t['sessions'], 'sessão', 'sessões')}",
             f'<span class="bigmeter"><i style="width:{(cr or 0) * 100:.1f}%"></i></span>' if cr is not None else "", tone_of(cr) if cr else ("good" if cr == 0 else ""),
             count=round(cr * 100, 1) if cr is not None else None, dec=1, suf="%"),
        tile("fps mediano", num(t["median_fps"]), f"1% low mediano {num(p1)}", spark([r["avg_fps"] for r in chrono]),
             count=round(t["median_fps"], 1) if t["median_fps"] is not None else None, dec=1),
        tile("Duração mediana", dur(t["median_duration_s"]), f"a mais longa: {dur(longest)}", spark([r["duration_s"] for r in chrono])),
        tile("Pico de VRAM / orçamento", f"{med_ratio * 100:.0f}%" if med_ratio is not None else "—", f"mediana; {plural(near, 'sessão', 'sessões')} acima de 98%",
             spark(ratios), "warn" if med_ratio and med_ratio >= 0.98 else "", count=round(med_ratio * 100) if med_ratio is not None else None, suf="%"),
    ]
    return '<div class="tiles">' + "".join(out) + "</div>"


def vram_html(rows: list[dict]) -> str:
    measured = [r for r in rows if r.get("vram_peak_mb") and r.get("vram_budget_mb")]
    if not measured:
        return '<p class="empty">Nenhuma sessão do período trouxe pico de VRAM e orçamento.</p>'
    measured.sort(key=lambda r: -(r["vram_peak_mb"] / r["vram_budget_mb"]))
    top = measured[:10]
    scale = max(1.15, max(r["vram_peak_mb"] / r["vram_budget_mb"] for r in top))
    lim = 100 / scale
    out = []
    for r in top:
        ratio = r["vram_peak_mb"] / r["vram_budget_mb"]
        tone = "bad" if ratio > 1 else "warn" if ratio >= 0.98 else ""
        out.append(f'<a class="vb {tone}" href="#s-{esc(r["id"])}" data-sid="{esc(r["id"])}" style="--lim:{lim:.1f}%"><span class="n">{esc(short_gpu(r["gpu_name"]))}<small>{when_short(r["created_at"])}</small></span>'
                   f'<span class="tr"><i style="width:{ratio / scale * 100:.1f}%"></i></span><span class="x">{r["vram_peak_mb"]} / {r["vram_budget_mb"]} MB<em>{ratio * 100:.0f}%</em></span></a>')
    more = f'<p class="note faint">As {len(top)} mais perto do limite, de {len(measured)} com medição. A linha branca marca o orçamento.</p>'
    return "".join(out) + more


def exits_html(d: dict) -> str:
    total = d["totals"]["sessions"] or 1
    reasons = d["exit_reasons"]
    if not reasons:
        return '<p class="empty">Sem sessões.</p>'
    peak = max(v for _, v in reasons)
    lis = "".join(
        f'<li class="{"bad" if k in S.CRASH_KINDS else ""}"><span class="l">{ICON_X if k in S.CRASH_KINDS else ""}{esc(exit_label(k))} <code>{esc(k)}</code></span>'
        f'<span class="b"><i style="width:{v / peak * 100:.1f}%"></i></span><span class="v">{v}<small>{pct(v / total)}</small></span></li>'
        for k, v in reasons
    )
    codes = ""
    if d["device_removed"]:
        codes = '<ul class="codes">' + "".join(
            f'<li><code>{esc(k)}</code><span>{esc(DEVICE_REMOVED_NAMES.get(k, "código do Direct3D"))}</span><b>{v}</b></li>' for k, v in d["device_removed"]
        ) + "</ul>"
    return f'<ul class="bars">{lis}</ul>{codes}'


def class_bars(items: list[dict], unit: str) -> str:
    items = [i for i in items if i["sessions"]]
    if not items:
        return '<p class="empty">Sem dados.</p>'
    peak = max(i["sessions"] for i in items)
    return '<ul class="bars">' + "".join(
        f'<li><span class="l">{esc(str(i["key"]))} {unit} <code>{num(i["median_fps"])} fps</code></span><span class="b"><i style="width:{i["sessions"] / peak * 100:.1f}%;background:var(--accent)"></i></span>'
        f'<span class="v">{i["sessions"]}<small>{pct(i["crash_rate"])} crash</small></span></li>'
        for i in items
    ) + "</ul>"


def sessions_table(rows: list[dict]) -> str:
    head = ["Quando (UTC)", "GPU", "VRAM/RAM", "CPU", "Console · DLSS · FG · mip", "Duração", "Saída", "fps médio", "1% low", "Pico VRAM / orçamento", "Launcher", ""]
    body = []
    for r in rows[:100]:
        exp = f' <span class="tag x">{esc(r["experiment"])}</span>' if r.get("experiment") else ""
        fps = num(r["avg_fps"]) + ('<span class="faint" title="lido do trecho de log">*</span>' if r.get("fps_from_log") else "")
        cells = [when(r["created_at"]), f'<span title="{esc(r["gpu_name"])}">{esc(short_gpu(r["gpu_name"]))}</span>', f'{esc(r["vram_class"])} / {esc(r["ram_class"])}',
                 f'<span title="{esc(r.get("cpu_name") or "")}">{esc(short_cpu(r.get("cpu_name")))}</span>', esc(r["combo"].replace("|", " · ")),
                 dur(r["duration_s"]), pill(r["exit_reason"]) + exp, fps, num(r.get("p1_low_fps")), vram_cell(r.get("vram_peak_mb"), r.get("vram_budget_mb")),
                 esc(r["launcher_version"]), f'<a class="open" href="/admin/sessions/{esc(r["id"])}">abrir</a>']  # fmt: skip
        body.append(f'<tr id="s-{esc(r["id"])}">' + "".join(f"<td>{c}</td>" for c in cells) + "</tr>")
    th = "".join(f"<th>{esc(h)}</th>" for h in head)
    tb = "".join(body) or "<tr><td colspan=99 class=muted>Nenhuma sessão no período.</td></tr>"
    n = min(len(rows), 100)
    return (f'<div class="panel"><div class="tblbar"><label class="search" aria-label="Buscar nas sessões">{ICON_SEARCH}<input type="search" placeholder="Buscar GPU, CPU, saída, build…" data-filter="#tbl-sessions" data-count="#cnt-sessions"></label>'
            f'<span class="count" id="cnt-sessions">{n} de {len(rows)}</span></div><div class="scroll"><table class="sortable" id="tbl-sessions"><thead><tr>{th}</tr></thead><tbody>{tb}</tbody></table></div>'
            '<p class="note faint">* fps lido do trecho de log que o launcher enviou (launchers até 0.2.4 mandavam o relatório antes de ler o fps): vale para o fim da sessão.</p></div>')


def last_card(rows: list[dict]) -> str:
    if not rows:
        return ""
    r = max(rows, key=lambda r: r["created_at"])
    return (f'<a class="last fade" href="#s-{esc(r["id"])}" data-sid="{esc(r["id"])}" style="color:inherit;text-decoration:none"><span class="k">Última sessão · {ago(r["created_at"])}</span>'
            f'<div class="v">{esc(short_gpu(r["gpu_name"]))}</div>{pill(r["exit_reason"])}'
            f'<dl><dt>fps médio</dt><dd>{num(r["avg_fps"])}</dd><dt>Duração</dt><dd>{dur(r["duration_s"])}</dd><dt>CPU</dt><dd>{esc(short_cpu(r.get("cpu_name")))}</dd><dt>Launcher</dt><dd>{esc(r["launcher_version"])}</dd></dl></a>')


def render_dashboard(d: dict, rows: list[dict], f: S.Filters, store: S.SessionStore, hidden: int = 0) -> str:
    t = d["totals"]
    q = urlencode(f.query())
    filters = f"""<form class="toolbar" method="get" action="/admin" aria-label="Filtros">
<label>De<input type="date" name="from" value="{esc(f.date_from)}"></label>
<label>Até<input type="date" name="to" value="{esc(f.date_to)}"></label>
{options("vendor", "Fabricante", store.distinct("gpu_vendor"), f.vendor)}
{options("vram", "VRAM (GB)", list(S.VRAM_CLASSES), f.vram)}
{options("ram", "RAM (GB)", list(S.RAM_CLASSES), f.ram)}
{options("version", "Launcher", store.distinct("launcher_version"), f.version)}
{options("commit", "Runtime", store.distinct("runtime_commit"), f.commit)}
<label class="check"><input type="checkbox" name="exp" value="1"{" checked" if f.experiments == "include" else ""}> incluir experimentos</label>
<span class="sp"></span><span class="links"><button class="primary" type="submit">Filtrar</button><a class="btn ghost" href="/admin">Limpar</a><a class="btn ghost" href="/admin/export.csv{'?' + esc(q) if q else ''}">{ICON_DOWN}Exportar CSV</a></span></form>{filter_chips("/admin", f.query())}"""
    if f.experiments == "include":
        exp_note = '<p class="note warn">Incluindo sessões de experimentos A/B (efeitos desligados de propósito): os números abaixo não valem como dados da comunidade.</p>'
    elif hidden:
        q_inc = urlencode({**f.query(), "exp": "1"})
        exp_note = f'<p class="note faint">{hidden} sessões de experimentos A/B ficaram fora destes números · <a href="/admin?{esc(q_inc)}">incluir experimentos</a> · <a href="/admin/experiments">ver experimentos</a></p>'
    else:
        exp_note = ""

    # hero: the period in one sentence
    if rows:
        first, last = min(r["created_at"] for r in rows), max(r["created_at"] for r in rows)
        same_day = when(first)[:10] == when(last)[:10]
        period = f"{when_short(first)} a {datetime.fromtimestamp(last, timezone.utc):%H:%M} UTC" if same_day else f"{when_short(first)} a {when_short(last)} UTC"
        bad = t["crashes"]
        chip = f'<span class="chip fade"><span class="dot{" bad" if bad else ""}"></span>Sessões de {period}</span>'
        lead = (f"<b>{num(t['hours'])} horas</b> jogadas, fps mediano de <b>{num(t['median_fps'])}</b> e "
                + (f"<b>{plural(bad, 'sessão', 'sessões')}</b> que {'terminou' if bad == 1 else 'terminaram'} em problema ({pct(t['crash_rate'])})." if bad else "<b>nenhuma</b> sessão terminou em problema."))
        top = hero(plural(t["sessions"], "sessão", "sessões"), f"em {plural(t['installs'], 'PC', 'PCs')}.", lead, chip, min(1.0, (t["crash_rate"] or 0) * 2.5), last_card(rows))
    else:
        top = hero("Nenhuma sessão", "no período.", "Ajuste as datas, tire um filtro ou inclua os experimentos A/B.", '<span class="chip fade"><span class="dot"></span>Sem dados</span>')

    matrix = []
    for c in d["classes"]:
        rows_html, cls = [], []
        for x in c["combos"]:
            star = ' <span class="tag">mais estável</span>' if x["combo"] == c["best"] else ""
            rows_html.append([esc(x["console"]), esc(x["dlss"]), esc(x["framegen"]), esc(x["mip_drop"]) + star, str(x["sessions"]), dur(x["median_duration_s"]), crash_cell(x["crash_rate"]), num(x["median_fps"])])
            cls.append("best" if x["combo"] == c["best"] else "")
        matrix.append(
            f'<div class="panel"><div class="cls-h"><h3>VRAM {esc(c["vram_class"])} GB · RAM {esc(c["ram_class"])} GB</h3><span>{plural(c["sessions"], "sessão", "sessões")}, {pct(c["crash_rate"])} em problema, fps mediano {num(c["median_fps"])}</span></div>'
            + table(["Console", "DLSS", "FG", "Mip drop", "Sessões", "Duração mediana", "Crash", "fps mediano"], rows_html, row_cls=cls) + "</div>"
        )
    matrix_html = '<div class="classes">' + ("".join(matrix) or '<p class="empty">Sem dados.</p>') + "</div>"

    regress_keys = {(v["launcher_version"], v["runtime_commit"]) for v in regressions(d)}
    ver_rows, ver_cls = [], []
    for v in d["versions"]:
        regress = (v["launcher_version"], v["runtime_commit"]) in regress_keys
        ver_rows.append([esc(v["launcher_version"]), f'<code>{esc(v["runtime_commit"])}</code>', str(v["sessions"]), crash_cell(v["crash_rate"]) + (' <span class="pill bad">regressão</span>' if regress else ""), num(v["median_fps"]), dur(v["median_duration_s"]), when(v["first"]), when(v["last"])])
        ver_cls.append("regress" if regress else "")
    versions = table(["Launcher", "Runtime", "Sessões", "Crash", "fps mediano", "Duração mediana", "Primeira", "Última"], ver_rows, row_cls=ver_cls)

    legend = ('<div class="legend"><span><i></i>sessão</span><span><i class="big"></i>maior = mais longa</span><span><i class="crash"></i>terminou em problema</span>'
              '<span><i class="nofps"></i>sem fps medido</span><span><i class="med"></i>mediana do período</span></div>')
    main = (
        f'{filters}{exp_note}'
        + section("attention", "Precisa de atenção", alerts_html(rows, d), "Calculado a partir das sessões do período e dos filtros acima. Clique para ver o detalhe.")
        + section("numbers", "Números do período", tiles_html(rows, d))
        + section("timeline", "Cada sessão no tempo", f'<div class="panel">{legend}<div class="chart-scroll">{svg_timeline(rows)}</div></div>',
                  "Passe o mouse num ponto para ver a sessão; clique para abrir. Problema: crash, gpu_hung, out_of_ram ou gpu_command.")
        + section("gpus", "fps por placa de vídeo", f'<div class="panel"><div class="legend"><span><i></i>uma sessão</span><span><i class="crash"></i>terminou em problema</span><span><i class="tick"></i>mediana da placa</span></div><div class="chart-scroll">{svg_gpu_strip(rows, d["by_gpu"])}</div></div>',
                  "O jogo é limitado pelo processador: com a mesma placa, compare os PCs para achar o que muda.")
        + '<div class="grid3">'
        + section("vram", "Memória de vídeo", f'<div class="panel">{vram_html(rows)}</div>', "Pico de cada sessão contra o orçamento do runtime.")
        + section("exits", "Como as sessões terminaram", f'<div class="panel">{exits_html(d)}</div>')
        + "</div>"
        + '<div class="grid2">'
        + section("vram-class", "Por classe de VRAM", f'<div class="panel">{class_bars(d["by_vram"], "GB")}</div>')
        + section("ram-class", "Por classe de RAM", f'<div class="panel">{class_bars(d["by_ram"], "GB")}</div>')
        + "</div>"
        + section("combos", "Combinações por classe", matrix_html, f"Mais estável: menor limite superior de crash (Wilson 95%), depois maior duração; só entre combinações com sessões suficientes.")
        + section("builds", "Builds", f'<div class="panel">{versions}</div>', "Regressão: crash bem acima da média do período, com 10 sessões ou mais.")
        + section("sessions", "Sessões recentes", sessions_table(rows), "As 100 mais novas. Clique num título de coluna para ordenar.")
    )
    return shell("sessions", top, main)


def render_pcs(pcs: list[dict], gpu: str, gpus: list[str]) -> str:
    """One row per PC. With a GPU picked, the PCs with that card side by side: each cell that
    differs from the best-fps PC's is marked, so what sets a slower PC apart stands out."""
    def yes(v: Any) -> str:
        return "sim" if v in (1, True, "1", "on") else ("não" if v in (0, False, "0", "off") else esc(str(v or "—")))

    def gfx(raw: str | None) -> str:
        if not raw:
            return "—"
        try:
            g = json.loads(raw)
        except ValueError:
            return "—"
        bits = []
        if g.get("anisotropy"):
            bits.append(f"AF {g['anisotropy']}x")
        if g.get("fps_limit"):
            bits.append(f"limite {g['fps_limit']}")
        if g.get("vsync"):
            bits.append("VSync")
        if g.get("effects_off"):
            bits.append("efeitos off: " + " ".join(g["effects_off"]))
        return esc(", ".join(bits)) or "padrão"

    cols: list[tuple[str, Any]] = [
        ("PC", lambda p: f'<code>{esc(p["install"])}</code>'),
        ("GPU", lambda p: esc(p["gpu_name"] or "—")),
        ("VRAM / RAM", lambda p: f'{num(p["vram_gb"], 0)} / {num(p["ram_gb"], 0)} GB'),
        ("CPU", lambda p: f'{esc(p["cpu_name"] or "—")} <span class="muted">({p["cpu_cores"] or "?"}n/{p["cpu_logical"] or "?"}t)</span>'),
        ("Paginação", lambda p: f'{num(p["pagefile_gb"], 0)} GB'),
        ("Windows", lambda p: esc(str(p["windows_build"] or "—"))),
        ("Driver", lambda p: esc(p["driver"] or "—")),
        ("HAGS", lambda p: yes(p["hags"])),
        ("ReBAR", lambda p: yes(p["rebar"])),
        ("Launcher / runtime", lambda p: f'{esc(p["launcher_version"] or "—")} / <code>{esc(str(p["runtime_commit"] or "—"))[:12]}</code>'),
        ("Console · DLSS · FG · mip", lambda p: esc((p["combo"] or "—").replace("|", " · "))),
        ("Gráficos", lambda p: gfx(p["graphics"])),
        ("Sessões", lambda p: str(p["sessions"])),
        ("Horas", lambda p: num(p["hours"])),
        ("fps mediano", lambda p: num(p["median_fps"]) + (' <span class="muted" title="lido do trecho de log que o launcher enviou">*</span>' if p["fps_from_log"] else "")),
        ("1% low", lambda p: num(p["median_p1_low_fps"])),
        ("Pico de VRAM / orçamento", lambda p: f'{p["vram_peak_mb"] or "—"} / {p["vram_budget_mb"] or "—"} MB' + (f' <span class="tag x">{p["over_budget"]}× no limite</span>' if p["over_budget"] else "")),
        ("Crash", lambda p: crash_cell(p["crash_rate"])),
        ("Última", lambda p: when(p["last"])),
    ]
    best = pcs[0] if gpu and pcs else None
    compare = {"VRAM / RAM", "CPU", "Paginação", "Windows", "Driver", "HAGS", "ReBAR", "Launcher / runtime", "Console · DLSS · FG · mip", "Gráficos"}
    head = "".join(f"<th>{esc(h)}</th>" for h, _ in cols)
    body = []
    for p in pcs:
        cells = []
        for h, fn in cols:
            v = fn(p)
            differs = best is not None and p is not best and h in compare and v != fn(best)
            cells.append(f'<td class="diff">{v}</td>' if differs else f"<td>{v}</td>")
        body.append(f'<tr{" class=best" if p is best else ""}>{"".join(cells)}</tr>')
    table_html = f'<div class="scroll"><table class="sortable"><thead><tr>{head}</tr></thead><tbody>{"".join(body)}</tbody></table></div>' if pcs else '<p class="empty">Sem sessões.</p>'

    # ranking: each PC's median fps (bar) and 1% low (tick), on one scale
    ranked = [p for p in pcs if p["median_fps"] is not None][:20]
    bars = ""
    if ranked:
        peak = max(p["median_fps"] for p in ranked) * 1.08
        bars = "".join(
            f'<div class="pcb" data-tip="{tip_attr([short_gpu(p["gpu_name"]) + " · " + short_cpu(p["cpu_name"]), f"fps mediano {num(p["median_fps"])} · 1% low {num(p["median_p1_low_fps"])}", f"{num(p["vram_gb"], 0)} GB VRAM · {num(p["ram_gb"], 0)} GB RAM", plural(p["sessions"], "sessão", "sessões") + f" · {num(p["hours"])} h"])}">'
            f'<span class="n"><code>{esc(p["install"][:6])}</code> {esc(short_gpu(p["gpu_name"]))} <small>{esc(short_cpu(p["cpu_name"]))}</small></span>'
            f'<span class="tr"><i style="width:{p["median_fps"] / peak * 100:.1f}%"></i>{f"<b style=left:{p['median_p1_low_fps'] / peak * 100:.1f}%></b>" if p["median_p1_low_fps"] else ""}</span>'
            f'<span class="x">{num(p["median_fps"])} fps <small>· 1% low {num(p["median_p1_low_fps"])}</small></span></div>'
            for p in ranked
        )
        bars = f'<div class="panel"><div class="legend"><span><i></i>fps mediano</span><span><i class="tick"></i>1% low mediano</span></div>{bars}</div>'

    picker = "".join(f'<option value="{esc(g)}"{" selected" if g == gpu else ""}>{esc(g)}</option>' for g in gpus)
    note = (f'<p class="note">Comparando os PCs com <b>{esc(gpu)}</b>: a primeira linha é a de maior fps mediano; '
            'as células <span class="diff">marcadas</span> são o que os outros têm de diferente dela (hardware, versão, configuração).</p>') if gpu else \
        '<p class="note faint">Escolha uma placa para comparar os PCs que a usam. O jogo é limitado pelo processador: com a mesma placa, a CPU e a configuração costumam explicar a diferença de fps.</p>'
    filters = (f'<form class="toolbar" method="get" action="/admin/pcs"><label>Placa<select name="gpu"><option value="">todas</option>{picker}</select></label>'
               f'<span class="sp"></span><span class="links"><button class="primary" type="submit">Comparar</button><a class="btn ghost" href="/admin/pcs">Limpar</a></span></form>')
    hours = sum(p["hours"] for p in pcs)
    top = hero("PCs", f"com {esc(short_gpu(gpu))}" if gpu else "lado a lado.",
               f"<b>{plural(len(pcs), 'PC', 'PCs')}</b> com sessões, somando <b>{num(hours)} horas</b>. Um PC é uma instalação do launcher; vale a configuração da sessão mais nova.")
    main = (filters + note
            + (section("ranking", "fps de cada PC", bars, "Passe o mouse para ver o hardware.") if bars else "")
            + section("pcs", "Lado a lado", f'<div class="panel">{table_html}</div><p class="note faint">* fps lido do trecho de log que o launcher enviou (launchers até 0.2.4 mandavam o relatório antes de ler o fps): vale para o fim da sessão.</p>'))
    return shell("pcs", top, main)


LOG_ERR = re.compile(r"\b(ERROR|FATAL|PANIC|panicked)\b|\berror:", re.I)
LOG_WARN = re.compile(r"\bWARN(ING)?\b", re.I)


def render_session(r: dict, log_text: str) -> str:
    skip = {"install_hash", "overrides", "budget_lines"}
    kv = [[esc(k), esc(str(when(v) if k == "created_at" else v))] for k, v in r.items() if k not in skip]
    kv.insert(1, ["install (hash)", f"<code>{esc(r['install_hash'][:16])}</code>"])
    overrides = json.dumps(json.loads(r["overrides"] or "{}"), indent=2, ensure_ascii=False)
    budget = "\n".join(json.loads(r["budget_lines"] or "[]"))
    lines = log_text.splitlines()
    start = max(0, len(lines) - 300)
    log_html = "".join(
        f'<span class="ln{" e" if LOG_ERR.search(l) else " w" if LOG_WARN.search(l) else ""}" data-n="{start + i + 1}">{esc(l)}\n</span>' for i, l in enumerate(lines[start:])
    )
    crash = r["exit_reason"] in S.CRASH_KINDS
    peak, budget_mb = r.get("vram_peak_mb"), r.get("vram_budget_mb")
    ratio = peak / budget_mb if peak and budget_mb else None
    gtone = "bad" if ratio and ratio > 1 else "warn" if ratio and ratio >= 0.98 else ""

    def tile(k: str, v: str, s: str, foot: str = "", tone: str = "") -> str:
        return f'<div class="tile {tone}"><span class="k">{esc(k)}</span><span class="v">{v}</span><span class="s">{s}</span>{foot or "<span class=pad></span>"}</div>'

    tiles = '<div class="tiles">' + "".join([
        tile("fps médio", num(r["avg_fps"]) + ('<small>do log</small>' if r.get("fps_from_log") else ""), f"mín. {num(r.get('min_fps'))} · máx. {num(r.get('max_fps'))}"),
        tile("1% low", num(r.get("p1_low_fps")), f"{r.get('frames') or '—'} quadros"),
        tile("Duração", dur(r["duration_s"]), f"começou {esc(str(r.get('started_at') or '—'))}"),
        tile("Pico de VRAM", f"{peak or '—'}<small>MB</small>", f"orçamento {budget_mb or '—'} MB" + (f" · {ratio * 100:.0f}%" if ratio else ""),
             f'<div class="gauge {gtone}"><div class="tr"><i style="width:{min(ratio, 1) * 100:.0f}%"></i></div></div>' if ratio else "", gtone),
        tile("RAM livre mínima", f"{r.get('ram_free_min_mb') or '—'}<small>MB</small>", f"de {num(r.get('ram_gb'), 0)} GB, paginação {num(r.get('pagefile_gb'), 0)} GB"),
    ]) + "</div>"  # fmt: skip

    def dl(pairs: list[tuple[str, Any]]) -> str:
        return '<dl class="kv">' + "".join(f"<dt>{esc(k)}</dt><dd>{v if isinstance(v, str) and v.startswith('<') else esc(str(v if v not in (None, '') else '—'))}</dd>" for k, v in pairs) + "</dl>"

    yes = lambda v: "sim" if v in (1, True) else "não" if v in (0, False) else v  # noqa: E731
    groups = '<div class="grid3" style="grid-template-columns:repeat(3,minmax(0,1fr))">' + "".join([
        f'<div class="panel"><h3>Hardware</h3>{dl([("GPU", r["gpu_name"]), ("VRAM", f"{num(r.get("vram_gb"), 0)} GB"), ("Driver", r.get("driver")), ("CPU", r.get("cpu_name")), ("Núcleos", f"{r.get("cpu_cores") or "?"} / {r.get("cpu_logical") or "?"} threads"), ("RAM", f"{num(r.get("ram_gb"), 0)} GB"), ("Windows", r.get("windows_build")), ("HAGS", yes(r.get("hags"))), ("ReBAR", yes(r.get("rebar")))])}</div>',
        f'<div class="panel"><h3>Configuração</h3>{dl([("Console", r.get("console")), ("DLSS", r.get("dlss")), ("Geração de quadros", r.get("framegen")), ("Ray tracing", r.get("ray_tracing")), ("Mip drop", r.get("mip_drop")), ("Residency", r.get("residency")), ("Controle", r.get("controller")), ("Teclado e mouse", yes(r.get("keyboard_mouse"))), ("Experimento", r.get("experiment"))])}</div>',
        f'<div class="panel"><h3>Fim da sessão</h3>{dl([("Saída", pill(r["exit_reason"])), ("Código de saída", r.get("exit_code")), ("device_removed", (f"<code>{esc(r['device_removed_code'])}</code> " + esc(DEVICE_REMOVED_NAMES.get(r["device_removed_code"], ""))) if r.get("device_removed_code") else None), ("Launcher", r.get("launcher_version")), ("Runtime", f"<code>{esc(str(r.get('runtime_commit')))}</code>"), ("Idioma", r.get("lang")), ("Linhas de log", r.get("log_lines"))])}</div>',
    ]) + "</div>"  # fmt: skip

    lead = (f"Começou em {when(r['created_at'])} UTC e terminou em <b>{esc(exit_label(r['exit_reason']).lower())}</b> depois de {dur(r['duration_s'])}. "
            f"{esc(short_cpu(r.get('cpu_name')))}, {esc(str(r['vram_class']))} GB de VRAM e {esc(str(r['ram_class']))} GB de RAM.")
    chip = f'<span class="chip fade"><span class="dot{" bad" if crash else ""}"></span>Sessão <code>{esc(r["id"])}</code></span>'
    top = hero(short_gpu(r["gpu_name"]), dur(r["duration_s"]), lead, chip, 0.9 if crash else 0.0)
    main = (
        f'<p><a class="btn ghost" href="/admin">← Voltar ao painel</a> <a class="btn ghost" href="/admin/sessions/{esc(r["id"])}/log.txt">{ICON_DOWN}baixar .txt</a></p>'
        + section("sess-numbers", "Medições", tiles)
        + section("sess-detail", "Detalhes", groups)
        + '<div class="grid2">'
        + section("sess-overrides", "Switches (overrides)", f"<pre>{esc(overrides)}</pre>")
        + section("sess-budget", "Linhas de orçamento", f'<pre>{esc(budget) or "—"}</pre>')
        + "</div>"
        + section("log", "Log", f'<div class="panel"><div class="tblbar"><label class="search" aria-label="Buscar no log">{ICON_SEARCH}<input id="logq" type="search" placeholder="Buscar no log…"></label>'
                  f'<label class="check"><input id="logonly" type="checkbox"> só avisos e erros</label><span class="count" id="logc">{len(lines) - start} linhas</span></div>'
                  f'<div class="log" id="log" tabindex="0">{log_html or "<span class=ln data-n=—>—</span>"}</div></div>',
                  f'{len(lines)} linhas{", truncado pelo launcher" if r["log_truncated"] else ""}; as últimas 300 abaixo.')
        + f'<details class="raw"><summary>Todos os campos ({len(kv)})</summary><div class="panel">{table(["Campo", "Valor"], kv)}</div></details>'
    )
    return shell("sessions", top, main)


def delta_cell(x: float | None) -> str:
    if x is None:
        return "—"
    tone = "up" if x > 0.005 else "down" if x < -0.005 else "muted"
    color = {"up": "var(--good)", "down": "var(--bad)", "muted": "var(--faint)"}[tone]
    return f'<span class="{tone}" style="color:{color};font-weight:700">{x * 100:+.1f}%</span>'


def render_experiments(d: dict, f: S.Filters, store: S.SessionStore) -> str:
    q = urlencode(f.query())
    base = d["baseline"]
    tags = d["tags"] if base in d["tags"] else [base] + d["tags"]
    base_opts = "".join(f'<option value="{esc(t)}"{" selected" if t == base else ""}>{esc(t)}</option>' for t in tags)
    filters = f"""<form class="toolbar" method="get" action="/admin/experiments">
<label>De<input type="date" name="from" value="{esc(f.date_from)}"></label>
<label>Até<input type="date" name="to" value="{esc(f.date_to)}"></label>
{options("vendor", "Fabricante", store.distinct("gpu_vendor"), f.vendor)}
{options("version", "Launcher", store.distinct("launcher_version"), f.version)}
{options("commit", "Runtime", store.distinct("runtime_commit"), f.commit)}
<label>Referência<select name="base">{base_opts}</select></label>
<span class="sp"></span><span class="links"><button class="primary" type="submit">Aplicar</button><a class="btn ghost" href="/admin/experiments">Limpar</a><a class="btn ghost" href="/admin/experiments.csv{'?' + esc(q) if q else ''}">{ICON_DOWN}Exportar CSV</a></span></form>"""
    missing = "" if d["baseline_found"] or not d["sessions"] else f'<p class="note warn">Nenhuma sessão com a referência <code>{esc(base)}</code> no período: sem Δ.</p>'
    groups = []
    for g in d["groups"]:
        rows_html, cls = [], []
        for t in g["tags"]:
            links = " ".join(f'<a href="/admin/sessions/{esc(i)}">{esc(i[:6])}</a>' for i in t["ids"][:12]) + (" …" if len(t["ids"]) > 12 else "")
            runtimes = ", ".join(f"<code>{esc(c)}</code>" for c in t["runtimes"][:3]) + (" …" if len(t["runtimes"]) > 3 else "")
            rows_html.append([
                f"<code>{esc(t['tag'])}</code>" + (' <span class="tag x">referência</span>' if t["tag"] == base else ""),
                str(t["sessions"]), num(t["median_fps"]), num(t["p5_fps"]), "—" if t["tag"] == base else delta_cell(t["delta"]),
                num(t["median_p1_low_fps"]), crash_cell(t["crash_rate"]), pct(t["crash_upper"]), dur(t["median_duration_s"]),
                num(t["median_vram_peak_mb"], 0), runtimes, links,
            ])  # fmt: skip
            cls.append("base" if t["tag"] == base else "")
        chart = svg_delta(g["tags"], base)
        groups.append(
            f'<div class="panel"><div class="cls-h"><h3><code>{esc(g["prefix"])}</code></h3><span>{plural(g["sessions"], "sessão", "sessões")}</span></div>'
            + (f'<div class="chart-scroll">{chart}</div>' if chart else "")
            + table(["Experimento", "Sessões", "fps mediano", "fps p5", f"Δ vs {base}", "1% low mediano", "Crash", "Crash (limite sup. 95%)", "Duração mediana", "VRAM pico mediano (MB)", "Runtime", "Sessões"], rows_html, row_cls=cls)
            + "</div>"
        )
    body = '<div class="classes">' + "".join(groups) + "</div>" if groups else '<p class="empty">Nenhuma sessão de experimento no período. O launcher marca uma sessão com <code>--experiment &lt;tag&gt;</code>.</p>'
    top = hero("Experimentos", "A/B.", f"<b>{plural(d['sessions'], 'sessão marcada', 'sessões marcadas')}</b> com uma tag de experimento, comparadas com <code>{esc(base)}</code>. Ficam fora dos números da comunidade.")
    main = (
        filters + missing
        + '<p class="note faint">Sessões marcadas com <code>--experiment</code> do launcher, ou o override VICTORY_AB_TAG de launchers mais antigos. Ficam fora do painel, de /v1/insights e da recomendação por IA. fps: a média de cada sessão; mediana e p5 entre as sessões da tag. Δ: a mediana contra a da referência. Crash: crash / gpu_hung / out_of_ram / gpu_command.</p>'
        + section("experiments", "Resultados por grupo", body, "A barra mostra quanto o fps mediano mudou contra a referência.")
    )
    return shell("exp", top, main)
