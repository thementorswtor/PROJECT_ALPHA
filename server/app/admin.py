"""The admin dashboard (/admin), protected by ADMIN_TOKEN.

- ADMIN_TOKEN unset: no admin route exists (404).
- `Authorization: Bearer <token>` (constant-time compare), or the login form, which sets an
  HttpOnly + Secure + SameSite=Strict cookie holding an expiring HMAC (never the token itself, and
  the token never goes in a URL).
- Wrong credentials are throttled per IP and globally.
- One server-rendered page: inline CSS, a few lines of vanilla JS, inline SVG charts, no CDN.
"""

from __future__ import annotations

import csv
import hashlib
import hmac
import html
import io
import json
import re
import time
from collections import deque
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


def table(headers: list[str], rows: list[list[str]], cls: str = "", row_cls: list[str] | None = None) -> str:
    """Cells are already-escaped HTML."""
    head = "".join(f"<th>{esc(h)}</th>" for h in headers)
    body = "".join(f"<tr class=\"{(row_cls or [''] * len(rows))[i]}\">" + "".join(f"<td>{c}</td>" for c in r) + "</tr>" for i, r in enumerate(rows))
    return f'<table class="sortable {cls}"><thead><tr>{head}</tr></thead><tbody>{body or "<tr><td colspan=99 class=muted>Sem dados.</td></tr>"}</tbody></table>'


def crash_cell(rate: float | None) -> str:
    if rate is None:
        return "—"
    w = max(1, round(rate * 60))
    tone = "bad" if rate >= 0.3 else "warn" if rate >= 0.1 else "good"
    return f'<span class="bar {tone}" style="width:{w}px"></span> {pct(rate)}'


def svg_per_day(per_day: list[dict]) -> str:
    if not per_day:
        return '<p class="muted">Sem sessões no período.</p>'
    W, H, pad = 760, 170, 24
    n = len(per_day)
    peak = max(d["sessions"] for d in per_day) or 1
    bw = (W - 2 * pad) / n
    parts = [f'<svg viewBox="0 0 {W} {H}" class="chart" role="img" aria-label="Sessões por dia">']
    for i, d in enumerate(per_day):
        x = pad + i * bw
        h_all = (H - 2 * pad) * d["sessions"] / peak
        h_bad = (H - 2 * pad) * d["crashes"] / peak
        y = H - pad - h_all
        parts.append(f'<rect x="{x + 1:.1f}" y="{y:.1f}" width="{max(bw - 2, 1):.1f}" height="{h_all - h_bad:.1f}" class="ok"><title>{esc(d["day"])}: {d["sessions"]} sessões, {d["crashes"]} com crash</title></rect>')
        if h_bad:
            parts.append(f'<rect x="{x + 1:.1f}" y="{H - pad - h_bad:.1f}" width="{max(bw - 2, 1):.1f}" height="{h_bad:.1f}" class="crash"><title>{esc(d["day"])}: {d["crashes"]} com crash</title></rect>')
        if n <= 14 or i % max(1, n // 10) == 0 or i == n - 1:
            parts.append(f'<text x="{x + bw / 2:.1f}" y="{H - 6}" text-anchor="middle">{esc(d["day"][5:])}</text>')
    parts.append(f'<text x="{pad}" y="14">máx. {peak}/dia</text></svg>')
    return "".join(parts)


def svg_hbars(items: list[dict], title: str) -> str:
    """Crash rate (bar) and median fps (label) per class."""
    items = [i for i in items if i["sessions"]]
    if not items:
        return '<p class="muted">Sem dados.</p>'
    W, row = 360, 26
    H = row * len(items) + 10
    parts = [f'<svg viewBox="0 0 {W} {H}" class="chart small" role="img" aria-label="{esc(title)}">']
    for i, it in enumerate(items):
        y = 5 + i * row
        w = 200 * (it["crash_rate"] or 0)
        parts.append(f'<text x="0" y="{y + 16}">{esc(str(it["key"]))} GB</text>')
        parts.append(f'<rect x="60" y="{y + 4}" width="200" height="14" class="track"/>')
        parts.append(f'<rect x="60" y="{y + 4}" width="{w:.1f}" height="14" class="crash"><title>{pct(it["crash_rate"])} crash, {it["sessions"]} sessões</title></rect>')
        parts.append(f'<text x="268" y="{y + 16}">{pct(it["crash_rate"])} · {num(it["median_fps"])} fps</text>')
    parts.append("</svg>")
    return "".join(parts)


CSS = """
:root{color-scheme:dark;--bg:#0f1115;--panel:#171a21;--line:#2a2f3a;--text:#e6e8ee;--muted:#8b93a7;--accent:#5aa9ff;--good:#3ecf8e;--warn:#f5b84a;--bad:#ff5d6c}
*{box-sizing:border-box}body{margin:0;background:var(--bg);color:var(--text);font:14px/1.45 system-ui,-apple-system,"Segoe UI",Roboto,sans-serif}
header{display:flex;flex-wrap:wrap;gap:12px;align-items:center;justify-content:space-between;padding:16px 20px;border-bottom:1px solid var(--line)}
h1{font-size:18px;margin:0}h2{font-size:15px;margin:28px 0 10px}h3{font-size:13px;margin:18px 0 6px;color:var(--muted)}
main{padding:0 20px 40px;max-width:1280px;margin:0 auto}
.cards{display:grid;grid-template-columns:repeat(auto-fit,minmax(150px,1fr));gap:10px;margin-top:18px}
.card{background:var(--panel);border:1px solid var(--line);border-radius:10px;padding:12px}.card b{display:block;font-size:22px}.card span{color:var(--muted);font-size:12px}
.grid2{display:grid;grid-template-columns:repeat(auto-fit,minmax(360px,1fr));gap:16px}
.panel{background:var(--panel);border:1px solid var(--line);border-radius:10px;padding:12px;overflow-x:auto}
table{border-collapse:collapse;width:100%;font-size:13px}th,td{padding:6px 8px;border-bottom:1px solid var(--line);text-align:left;white-space:nowrap}
th{color:var(--muted);font-weight:600;cursor:pointer;user-select:none}tr.best td{background:rgba(62,207,142,.12)}tr.regress td{background:rgba(255,93,108,.10)}
.bar{display:inline-block;height:9px;border-radius:3px;vertical-align:middle}.bar.good{background:var(--good)}.bar.warn{background:var(--warn)}.bar.bad{background:var(--bad)}
.muted{color:var(--muted)}a{color:var(--accent)}code,pre{font-family:ui-monospace,Consolas,monospace;font-size:12px}
pre{background:#0b0d11;border:1px solid var(--line);border-radius:8px;padding:10px;overflow:auto;max-height:520px}
form.filters{display:flex;flex-wrap:wrap;gap:8px;align-items:end}label{display:flex;flex-direction:column;font-size:12px;color:var(--muted);gap:3px}
input,select,button{background:#0b0d11;color:var(--text);border:1px solid var(--line);border-radius:6px;padding:6px 8px;font:inherit}button{cursor:pointer;background:#1f2633}
.chart{width:100%;height:auto}.chart text{fill:var(--muted);font-size:10px}.chart .ok{fill:var(--accent)}.chart .crash{fill:var(--bad)}.chart .track{fill:#232834}.chart.small{max-width:420px}
.tag{display:inline-block;padding:1px 6px;border-radius:999px;background:#233;color:var(--good);font-size:11px}
.check{flex-direction:row;align-items:center;gap:6px}form.inline{display:inline}nav{display:flex;gap:12px;align-items:center}.note{margin:10px 0 0}
tr.base td{background:rgba(90,169,255,.10)}.up{color:var(--good)}.down{color:var(--bad)}
td.diff,span.diff{background:rgba(255,193,77,.16);box-shadow:inset 2px 0 0 var(--warn)}.scroll{overflow-x:auto}
.login{max-width:360px;margin:12vh auto;background:var(--panel);border:1px solid var(--line);border-radius:12px;padding:22px}.login input{width:100%;margin:8px 0 12px}.err{color:var(--bad)}
"""

JS = """
document.querySelectorAll('table.sortable th').forEach((th,i)=>th.addEventListener('click',()=>{
 const tb=th.closest('table').tBodies[0];const rows=[...tb.rows];const dir=th.dataset.dir==='1'?-1:1;th.dataset.dir=dir===1?'1':'0';
 const v=r=>{const t=(r.cells[i]||{}).innerText||'';const n=parseFloat(t.replace(/[^0-9.\\-]/g,''));return isNaN(n)?t:n};
 rows.sort((a,b)=>{const x=v(a),y=v(b);return (x>y?1:x<y?-1:0)*dir});rows.forEach(r=>tb.appendChild(r));}));
"""


def page(title: str, body: str, status: int = 200) -> HTMLResponse:
    doc = f'<!doctype html><html lang="pt-BR"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><meta name="robots" content="noindex"><title>{esc(title)}</title><style>{CSS}</style></head><body>{body}<script>{JS}</script></body></html>'
    return HTMLResponse(doc, status_code=status, headers=SECURITY_HEADERS)


def login_page(message: str = "", status: int = 401) -> HTMLResponse:
    err = f'<p class="err">{esc(message)}</p>' if message else ""
    return page(
        "Project Alpha · entrar",
        f"""<form class="login" method="post" action="/admin/login" autocomplete="off">
<h1>Project Alpha · painel</h1><p class="muted">Cole o ADMIN_TOKEN configurado no servidor.</p>{err}
<input type="password" name="token" required autofocus aria-label="Token"><button type="submit">Entrar</button></form>""",
        status,
    )


def options(name: str, label: str, values: list[str], current: str) -> str:
    opts = '<option value="">todas</option>' + "".join(f'<option value="{esc(v)}"{" selected" if v == current else ""}>{esc(v)}</option>' for v in values)
    return f'<label>{esc(label)}<select name="{name}">{opts}</select></label>'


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
        return page("Project Alpha · painel", render_dashboard(data, rows, f, store, hidden))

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
        return Response("\ufeff" + buf.getvalue(), media_type="text/csv; charset=utf-8", headers={**SECURITY_HEADERS, "Content-Disposition": f'attachment; filename="{name}"'})

    @app.get("/admin/sessions/{sid}")
    async def session_page(request: Request, sid: str) -> Response:
        state = check(request)
        if state != "ok":
            return deny(state, html_page=True)
        row = store.get(sid) if _SID.match(sid) else None
        if not row:
            return page("Sessão não encontrada", '<main><p>Sessão não encontrada.</p><p><a href="/admin">voltar</a></p></main>', 404)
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


def render_dashboard(d: dict, rows: list[dict], f: S.Filters, store: S.SessionStore, hidden: int = 0) -> str:
    t = d["totals"]
    q = urlencode(f.query())
    filters = f"""<form class="filters" method="get" action="/admin">
<label>De<input type="date" name="from" value="{esc(f.date_from)}"></label>
<label>Até<input type="date" name="to" value="{esc(f.date_to)}"></label>
{options("vendor", "Fabricante", store.distinct("gpu_vendor"), f.vendor)}
{options("vram", "VRAM (GB)", list(S.VRAM_CLASSES), f.vram)}
{options("ram", "RAM (GB)", list(S.RAM_CLASSES), f.ram)}
{options("version", "Launcher", store.distinct("launcher_version"), f.version)}
{options("commit", "Runtime", store.distinct("runtime_commit"), f.commit)}
<label class="check"><input type="checkbox" name="exp" value="1"{" checked" if f.experiments == "include" else ""}> incluir experimentos</label>
<button type="submit">Filtrar</button> <a href="/admin">limpar</a> · <a href="/admin/export.csv{'?' + esc(q) if q else ''}">exportar CSV</a></form>"""
    if f.experiments == "include":
        exp_note = '<p class="note">Incluindo sessões de experimentos A/B (efeitos desligados de propósito): os números abaixo não valem como dados da comunidade.</p>'
    elif hidden:
        q_inc = urlencode({**f.query(), "exp": "1"})
        exp_note = f'<p class="note muted">{hidden} sessões de experimentos A/B ficaram fora destes números · <a href="/admin?{esc(q_inc)}">incluir experimentos</a> · <a href="/admin/experiments">ver experimentos</a></p>'
    else:
        exp_note = ""

    cards = "".join(
        f'<div class="card"><b>{v}</b><span>{esc(k)}</span></div>'
        for k, v in (
            ("sessões", t["sessions"]), ("instalações", t["installs"]), ("horas jogadas", num(t["hours"])),
            ("taxa de crash", pct(t["crash_rate"])), ("fps mediano", num(t["median_fps"])), ("duração mediana", dur(t["median_duration_s"])),
        )
    )  # fmt: skip

    def class_table(items: list[dict]) -> str:
        return table(["Classe", "Sessões", "Crash", "fps mediano", "Duração mediana"], [[esc(str(i["key"])), str(i["sessions"]), crash_cell(i["crash_rate"]), num(i["median_fps"]), dur(i["median_duration_s"])] for i in items if i["sessions"]])

    gpu = table(["GPU", "Sessões", "Crash", "fps mediano", "Duração mediana", ""], [[esc(i["key"]), str(i["sessions"]), crash_cell(i["crash_rate"]), num(i["median_fps"]), dur(i["median_duration_s"]), f'<a href="/admin/pcs?{esc(urlencode({"gpu": i["key"]}))}">comparar PCs</a>'] for i in d["by_gpu"]])

    matrix = []
    for c in d["classes"]:
        rows_html, cls = [], []
        for x in c["combos"]:
            star = ' <span class="tag">mais estável</span>' if x["combo"] == c["best"] else ""
            rows_html.append([esc(x["console"]), esc(x["dlss"]), esc(x["framegen"]), esc(x["mip_drop"]) + star, str(x["sessions"]), dur(x["median_duration_s"]), crash_cell(x["crash_rate"]), num(x["median_fps"])])
            cls.append("best" if x["combo"] == c["best"] else "")
        matrix.append(
            f'<h3>VRAM {esc(c["vram_class"])} GB · RAM {esc(c["ram_class"])} GB — {c["sessions"]} sessões, crash {pct(c["crash_rate"])}</h3>'
            + table(["Console", "DLSS", "FG", "Mip drop", "Sessões", "Duração mediana", "Crash", "fps mediano"], rows_html, row_cls=cls)
        )
    matrix_html = "".join(matrix) or '<p class="muted">Sem dados.</p>'

    exits = table(["Motivo de saída", "Sessões"], [[esc(k), str(v)] for k, v in d["exit_reasons"]])
    removed = table(["device_removed", "Sessões"], [[f"<code>{esc(k)}</code>", str(v)] for k, v in d["device_removed"]])

    overall = t["crash_rate"] or 0
    ver_rows, ver_cls = [], []
    for v in d["versions"]:
        regress = v["sessions"] >= 10 and (v["crash_rate"] or 0) > max(overall * 1.5, overall + 0.05)
        ver_rows.append([esc(v["launcher_version"]), f'<code>{esc(v["runtime_commit"])}</code>', str(v["sessions"]), crash_cell(v["crash_rate"]) + (" ⚠" if regress else ""), num(v["median_fps"]), dur(v["median_duration_s"]), when(v["first"]), when(v["last"])])
        ver_cls.append("regress" if regress else "")
    versions = table(["Launcher", "Runtime", "Sessões", "Crash", "fps mediano", "Duração mediana", "Primeira", "Última"], ver_rows, row_cls=ver_cls)

    recent = table(
        ["Quando (UTC)", "GPU", "VRAM/RAM", "CPU", "Console · DLSS · FG · mip", "Controle", "Duração", "Saída", "fps médio", "1% low", "Pico VRAM / orçamento", "Launcher", ""],
        [
            [when(r["created_at"]), esc(r["gpu_name"]), f'{esc(r["vram_class"])} / {esc(r["ram_class"])}', esc(r.get("cpu_name") or "—"), esc(r["combo"].replace("|", " · ")), esc(r["controller"]), dur(r["duration_s"]), esc(r["exit_reason"]) + (f' <span class="tag">{esc(r["experiment"])}</span>' if r.get("experiment") else ""), num(r["avg_fps"]) + ("*" if r.get("fps_from_log") else ""), num(r.get("p1_low_fps")), f'{r.get("vram_peak_mb") or "—"} / {r.get("vram_budget_mb") or "—"}', esc(r["launcher_version"]), f'<a href="/admin/sessions/{esc(r["id"])}">abrir</a>']
            for r in rows[:100]
        ],
    )

    return f"""<header><h1>Project Alpha · sessões</h1><nav><a href="/admin/pcs">PCs</a> <a href="/admin/experiments">Experimentos A/B</a> <form method="post" action="/admin/logout" class="inline"><button type="submit">Sair</button></form></nav></header>
<main>{filters}{exp_note}<div class="cards">{cards}</div>
<h2>Sessões por dia <span class="muted">(vermelho: terminaram em crash / gpu_hung / out_of_ram / gpu_command)</span></h2><div class="panel">{svg_per_day(d["per_day"])}</div>
<div class="grid2"><div><h2>Por classe de VRAM</h2><div class="panel">{svg_hbars(d["by_vram"], "Crash por VRAM")}{class_table(d["by_vram"])}</div></div>
<div><h2>Por classe de RAM</h2><div class="panel">{svg_hbars(d["by_ram"], "Crash por RAM")}{class_table(d["by_ram"])}</div></div></div>
<h2>Por GPU</h2><div class="panel">{gpu}</div>
<h2>Combinações por classe <span class="muted">(mais estável: menor limite superior de crash (Wilson 95%), depois maior duração; mínimo de sessões por combinação)</span></h2><div class="panel">{matrix_html}</div>
<div class="grid2"><div><h2>Motivos de saída</h2><div class="panel">{exits}</div></div><div><h2>Códigos device_removed</h2><div class="panel">{removed}</div></div></div>
<h2>Builds <span class="muted">(⚠: crash bem acima da média do período, com ≥ 10 sessões)</span></h2><div class="panel">{versions}</div>
<h2>Sessões recentes <span class="muted">(até 100)</span></h2><div class="panel">{recent}</div></main>"""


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
        ("Pico de VRAM / orçamento", lambda p: f'{p["vram_peak_mb"] or "—"} / {p["vram_budget_mb"] or "—"} MB' + (f' <span class="tag">{p["over_budget"]}× no limite</span>' if p["over_budget"] else "")),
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
    table_html = f'<div class="scroll"><table><thead><tr>{head}</tr></thead><tbody>{"".join(body)}</tbody></table></div>' if pcs else '<p class="muted">Sem sessões.</p>'
    picker = "".join(f'<option value="{esc(g)}"{" selected" if g == gpu else ""}>{esc(g)}</option>' for g in gpus)
    note = (f'<p class="note">Comparando os PCs com <b>{esc(gpu)}</b>: a primeira linha é a de maior fps mediano; '
            'as células <span class="diff">marcadas</span> são o que os outros têm de diferente dela (hardware, versão, configuração).</p>') if gpu else \
        '<p class="note muted">Escolha uma placa para comparar os PCs que a usam. O jogo é limitado pelo processador: com a mesma placa, a CPU e a configuração costumam explicar a diferença de fps.</p>'
    return f"""<header><h1>Project Alpha · PCs</h1><nav><a href="/admin">painel</a> <a href="/admin/experiments">Experimentos A/B</a></nav></header>
<main><form class="filters" method="get" action="/admin/pcs"><label>Placa<select name="gpu"><option value="">todas</option>{picker}</select></label><button type="submit">Comparar</button> <a href="/admin/pcs">limpar</a></form>
{note}<div class="panel">{table_html}</div>
<p class="muted">* fps lido do trecho de log que o launcher enviou (launchers até 0.2.4 mandavam o relatório antes de ler o fps): vale para o fim da sessão.</p></main>"""


def render_session(r: dict, log_text: str) -> str:
    skip = {"install_hash", "overrides", "budget_lines"}
    kv = [[esc(k), esc(str(when(v) if k == "created_at" else v))] for k, v in r.items() if k not in skip]
    kv.insert(1, ["install (hash)", f"<code>{esc(r['install_hash'][:16])}</code>"])
    overrides = json.dumps(json.loads(r["overrides"] or "{}"), indent=2, ensure_ascii=False)
    budget = "\n".join(json.loads(r["budget_lines"] or "[]"))
    lines = log_text.splitlines()
    tail = "\n".join(lines[-300:])
    return f"""<header><h1>Sessão <code>{esc(r["id"])}</code></h1><a href="/admin">← painel</a></header>
<main><div class="grid2"><div><h2>Dados</h2><div class="panel">{table(["Campo", "Valor"], kv)}</div></div>
<div><h2>Switches (overrides)</h2><pre>{esc(overrides)}</pre><h2>Linhas de orçamento</h2><pre>{esc(budget) or "—"}</pre></div></div>
<h2>Log <span class="muted">({len(lines)} linhas{", truncado pelo launcher" if r["log_truncated"] else ""}; últimas 300 abaixo)</span> · <a href="/admin/sessions/{esc(r["id"])}/log.txt">baixar .txt</a></h2>
<pre>{esc(tail) or "—"}</pre></main>"""


def delta_cell(x: float | None) -> str:
    if x is None:
        return "—"
    tone = "up" if x > 0.005 else "down" if x < -0.005 else "muted"
    return f'<span class="{tone}">{x * 100:+.1f}%</span>'


def render_experiments(d: dict, f: S.Filters, store: S.SessionStore) -> str:
    q = urlencode(f.query())
    base = d["baseline"]
    tags = d["tags"] if base in d["tags"] else [base] + d["tags"]
    base_opts = "".join(f'<option value="{esc(t)}"{" selected" if t == base else ""}>{esc(t)}</option>' for t in tags)
    filters = f"""<form class="filters" method="get" action="/admin/experiments">
<label>De<input type="date" name="from" value="{esc(f.date_from)}"></label>
<label>Até<input type="date" name="to" value="{esc(f.date_to)}"></label>
{options("vendor", "Fabricante", store.distinct("gpu_vendor"), f.vendor)}
{options("version", "Launcher", store.distinct("launcher_version"), f.version)}
{options("commit", "Runtime", store.distinct("runtime_commit"), f.commit)}
<label>Referência<select name="base">{base_opts}</select></label>
<button type="submit">Aplicar</button> <a href="/admin/experiments">limpar</a> · <a href="/admin/experiments.csv{'?' + esc(q) if q else ''}">exportar CSV</a></form>"""
    missing = "" if d["baseline_found"] or not d["sessions"] else f'<p class="note muted">Nenhuma sessão com a referência <code>{esc(base)}</code> no período: sem Δ.</p>'
    groups = []
    for g in d["groups"]:
        rows_html, cls = [], []
        for t in g["tags"]:
            links = " ".join(f'<a href="/admin/sessions/{esc(i)}">{esc(i[:6])}</a>' for i in t["ids"][:12]) + (" …" if len(t["ids"]) > 12 else "")
            runtimes = ", ".join(f"<code>{esc(c)}</code>" for c in t["runtimes"][:3]) + (" …" if len(t["runtimes"]) > 3 else "")
            rows_html.append([
                f"<code>{esc(t['tag'])}</code>" + (' <span class="tag">referência</span>' if t["tag"] == base else ""),
                str(t["sessions"]), num(t["median_fps"]), num(t["p5_fps"]), "—" if t["tag"] == base else delta_cell(t["delta"]),
                num(t["median_p1_low_fps"]), crash_cell(t["crash_rate"]), pct(t["crash_upper"]), dur(t["median_duration_s"]),
                num(t["median_vram_peak_mb"], 0), runtimes, links,
            ])  # fmt: skip
            cls.append("base" if t["tag"] == base else "")
        groups.append(
            f'<h3><code>{esc(g["prefix"])}</code> — {g["sessions"]} sessões</h3>'
            + table(["Experimento", "Sessões", "fps mediano", "fps p5", f"Δ vs {base}", "1% low mediano", "Crash", "Crash (limite sup. 95%)", "Duração mediana", "VRAM pico mediano (MB)", "Runtime", "Sessões"], rows_html, row_cls=cls)
        )
    body = "".join(groups) or '<p class="muted">Nenhuma sessão de experimento no período. O launcher marca uma sessão com <code>--experiment &lt;tag&gt;</code>.</p>'
    return f"""<header><h1>Project Alpha · experimentos A/B</h1><nav><a href="/admin">← painel</a> <form method="post" action="/admin/logout" class="inline"><button type="submit">Sair</button></form></nav></header>
<main>{filters}
<p class="note muted">Sessões marcadas com uma tag de experimento (<code>--experiment</code> do launcher, ou o override VICTORY_AB_TAG de launchers mais antigos): {d["sessions"]} no período. Ficam fora dos números da comunidade (painel, /v1/insights e a recomendação por IA). fps: a média de cada sessão; mediana e p5 entre as sessões da tag. Δ: a mediana contra a da referência. Crash: crash / gpu_hung / out_of_ram / gpu_command.</p>
{missing}<div class="panel">{body}</div></main>"""
