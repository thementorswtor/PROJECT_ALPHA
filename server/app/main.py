"""Project Alpha recommendation server: POST /v1/recommend and GET /v1/health.

Run (inside the container): uvicorn --factory app.main:create_app --host 0.0.0.0 --port 8000
"""

from __future__ import annotations

import asyncio
import contextlib
import ipaddress
import logging
import os
import re
import time
import zlib
from dataclasses import dataclass, field
from datetime import datetime, timezone
from typing import Any

import anthropic
from fastapi import FastAPI, Request
from fastapi.responses import JSONResponse
from pydantic import ValidationError

from . import admin, claude, schemas, sessions
from .limits import Limits, Store, cache_key, seconds_to_midnight

log = logging.getLogger("projectalpha")

CLIENT_HEADER = "x-project-alpha"
_BUILD_ID = re.compile(r"^[0-9A-Za-z.+_\-]{1,64}$")
# GET /v1/health "features"
FEATURES = ("experiment",)


def _env(name: str, default: str) -> str:
    v = os.environ.get(name, "").strip()
    return v or default


def _flag(name: str, default: bool) -> bool:
    return _env(name, "1" if default else "0").lower() in ("1", "true", "yes", "on")


@dataclass
class Config:
    model: str = "claude-opus-5-5"
    fallbacks: str = "default"  # "default" or "off"
    effort: str = "medium"
    max_tokens: int = 16000
    daily_budget_usd: float = 5.0
    budget_reserve_usd: float = 0.25
    per_install: int = 20
    per_ip: int = 20
    cache_ttl_days: float = 7
    db_path: str = "/data/projectalpha.sqlite3"
    catalog_path: str = "/app/catalog/switches.json"
    trusted_proxies: list[str] = field(default_factory=lambda: ["172.16.0.0/12", "10.0.0.0/8", "192.168.0.0/16", "127.0.0.0/8", "::1/128"])
    require_client_header: bool = True
    allowed_builds: list[str] = field(default_factory=list)
    request_timeout_s: float = 120
    anthropic_timeout_s: float = 100
    anthropic_max_retries: int = 1
    max_body_bytes: int = 64 * 1024
    max_concurrent: int = 4
    # Session reports
    sessions_db_path: str = "/data/sessions.sqlite3"
    sessions_salt_path: str = ""  # default: sessions.salt next to the database
    sessions_per_install: int = 30
    sessions_per_ip: int = 100
    retention_days: float = 90
    sessions_max_body_bytes: int = 1024 * 1024
    sessions_max_uncompressed_bytes: int = 8 * 1024 * 1024
    insights_min_sessions: int = 20
    community_in_prompt: bool = True
    # Admin dashboard (empty: the admin routes answer 404)
    admin_token: str = ""
    admin_min_combo: int = 5

    @classmethod
    def from_env(cls) -> "Config":
        fb = _env("FALLBACKS", "default").lower()
        return cls(
            model=_env("MODEL", "claude-opus-5-5"),
            fallbacks="off" if fb in ("off", "0", "false", "no", "none") else "default",
            max_tokens=int(_env("MAX_TOKENS", "16000")),
            daily_budget_usd=float(_env("DAILY_BUDGET_USD", "5")),
            budget_reserve_usd=float(_env("BUDGET_RESERVE_USD", "0.25")),
            per_install=int(_env("LIMIT_PER_INSTALL", "20")),
            per_ip=int(_env("LIMIT_PER_IP", "20")),
            cache_ttl_days=float(_env("CACHE_TTL_DAYS", "7")),
            db_path=_env("DB_PATH", "/data/projectalpha.sqlite3"),
            catalog_path=_env("CATALOG_PATH", "/app/catalog/switches.json"),
            trusted_proxies=[c.strip() for c in _env("TRUSTED_PROXIES", "172.16.0.0/12,10.0.0.0/8,192.168.0.0/16,127.0.0.0/8,::1/128").split(",") if c.strip()],
            require_client_header=_flag("REQUIRE_CLIENT_HEADER", True),
            allowed_builds=[b.strip() for b in _env("ALLOWED_BUILDS", "").split(",") if b.strip()],
            request_timeout_s=float(_env("REQUEST_TIMEOUT_S", "120")),
            anthropic_timeout_s=float(_env("ANTHROPIC_TIMEOUT_S", "100")),
            anthropic_max_retries=int(_env("ANTHROPIC_MAX_RETRIES", "1")),
            max_concurrent=int(_env("MAX_CONCURRENT", "4")),
            sessions_db_path=_env("SESSIONS_DB_PATH", "/data/sessions.sqlite3"),
            sessions_salt_path=_env("SESSIONS_SALT_PATH", ""),
            sessions_per_install=int(_env("SESSIONS_PER_INSTALL", "30")),
            sessions_per_ip=int(_env("SESSIONS_PER_IP", "100")),
            retention_days=float(_env("RETENTION_DAYS", "90")),
            insights_min_sessions=int(_env("INSIGHTS_MIN_SESSIONS", "20")),
            community_in_prompt=_flag("COMMUNITY_IN_PROMPT", True),
            admin_token=os.environ.get("ADMIN_TOKEN", "").strip(),
            admin_min_combo=int(_env("ADMIN_MIN_COMBO", "5")),
        )


def error(http_status: int, code: str, headers: dict[str, str] | None = None, **extra: Any) -> JSONResponse:
    return JSONResponse({"error": code, **extra}, status_code=http_status, headers=headers)


class BodyTooLarge(Exception):
    pass


async def read_body(request: Request, limit: int) -> bytes:
    declared = request.headers.get("content-length")
    if declared is not None:
        try:
            if int(declared) > limit:
                raise BodyTooLarge
        except ValueError:
            raise BodyTooLarge from None
    buf = bytearray()
    async for chunk in request.stream():
        buf += chunk
        if len(buf) > limit:
            raise BodyTooLarge
    return bytes(buf)


class BadGzip(Exception):
    pass


def gunzip_limited(data: bytes, limit: int) -> bytes:
    """Decompresses one gzip member, refusing more than `limit` bytes of output (gzip bombs)."""
    d = zlib.decompressobj(16 + zlib.MAX_WBITS)
    try:
        out = d.decompress(data, limit + 1)
    except zlib.error:
        raise BadGzip from None
    if len(out) > limit or d.unconsumed_tail:
        raise BodyTooLarge
    if not d.eof or d.unused_data:
        raise BadGzip
    return out


def validation_error(e: ValidationError) -> JSONResponse:
    # Where and why, never the rejected value itself.
    detail = [{"loc": ".".join(str(p) for p in err["loc"]), "msg": err["msg"]} for err in e.errors(include_input=False, include_url=False)][:20]
    return error(422, "invalid", detail=detail)


_VRAM_ALIASES = {"≤6": "≤6", "<=6": "≤6", "le6": "≤6", "6": "≤6", "8": "8", "10–12": "10–12", "10-12": "10–12", "10": "10–12", "12": "10–12", "16": "16", "20+": "20+", "20": "20+", "20plus": "20+"}
_RAM_ALIASES = {"8": "8", "16": "16", "32+": "32+", "32": "32+", "32plus": "32+"}


def create_app(config: Config | None = None, client: Any = None) -> FastAPI:
    logging.basicConfig(level=_env("LOG_LEVEL", "INFO").upper(), format="%(asctime)s %(levelname)s %(name)s: %(message)s")
    cfg = config or Config.from_env()
    if cfg.model not in claude.ALLOWED_MODELS:
        raise SystemExit(f"MODEL={cfg.model!r} is not allowed; use one of {', '.join(claude.ALLOWED_MODELS)}")
    configured = True
    if client is None:
        # Credentials from ANTHROPIC_API_KEY (the SDK's default); never in the launcher.
        client = anthropic.AsyncAnthropic(timeout=cfg.anthropic_timeout_s, max_retries=cfg.anthropic_max_retries)
        # Without credentials the SDK raises a TypeError on every call, before any request.
        configured = any(getattr(client, k, None) for k in ("api_key", "auth_token", "credentials"))
        if not configured:
            log.error("ANTHROPIC_API_KEY is not set: /v1/recommend answers 502 not_configured until it is")

    store = Store(cfg.db_path, Limits(cfg.per_install, cfg.per_ip, cfg.daily_budget_usd, int(cfg.cache_ttl_days * 86400)))
    sstore = sessions.SessionStore(cfg.sessions_db_path, cfg.sessions_salt_path or None, cfg.retention_days)
    advisor = claude.Advisor(client, cfg.model, cfg.fallbacks, cfg.effort, cfg.max_tokens)
    trusted = [ipaddress.ip_network(c, strict=False) for c in cfg.trusted_proxies]
    state: dict[str, Any] = {"catalog": claude.load_catalog(cfg.catalog_path), "inflight": 0, "insights": None, "insights_at": 0.0}
    gate = asyncio.Semaphore(cfg.max_concurrent)

    @contextlib.asynccontextmanager
    async def lifespan(_: FastAPI):
        async def retention_loop():
            while True:
                try:
                    n = await asyncio.to_thread(sstore.purge)
                    if n:
                        log.info("sessions: %d rows past retention deleted", n)
                except Exception:  # noqa: BLE001
                    log.exception("sessions: retention purge failed")
                await asyncio.sleep(3600)

        task = asyncio.create_task(retention_loop())
        try:
            yield
        finally:
            task.cancel()

    app = FastAPI(title="Project Alpha recommendations", docs_url=None, redoc_url=None, openapi_url=None, lifespan=lifespan)
    app.state.store = store
    app.state.sessions = sstore
    app.state.config = cfg
    app.state.advisor = advisor

    def client_ip(request: Request) -> str:
        """The peer, unless the peer is the reverse proxy (Caddy on the compose network): then the
        address Caddy put in X-Forwarded-For (the last one; Caddy overwrites the header)."""
        peer = request.client.host if request.client else ""
        try:
            peer_addr = ipaddress.ip_address(peer)
        except ValueError:
            return peer or "unknown"
        if any(peer_addr in n for n in trusted):
            xff = request.headers.get("x-forwarded-for", "")
            last = xff.split(",")[-1].strip() if xff else ""
            try:
                return str(ipaddress.ip_address(last))
            except ValueError:
                pass
        return str(peer_addr)

    def client_header_ok(request: Request) -> bool:
        if not cfg.require_client_header:
            return True
        build = request.headers.get(CLIENT_HEADER, "").strip()
        if not _BUILD_ID.match(build):
            return False
        return not cfg.allowed_builds or build in cfg.allowed_builds

    @app.exception_handler(Exception)
    async def _internal(_: Request, exc: Exception) -> JSONResponse:
        log.exception("internal error: %s", type(exc).__name__)
        return error(500, "internal")

    @app.get("/v1/health")
    async def health() -> dict:
        # features: what POST /v1/sessions accepts beyond the first schema (the launcher sends the
        # optional `experiment` field only when it is listed here; else the tag goes as the
        # VICTORY_AB_TAG override, which every version stores)
        return {"ok": True, "model": cfg.model, "configured": configured, "budget_left_usd": round(store.budget_left(), 4), "features": list(FEATURES)}

    @app.post("/v1/recommend")
    async def recommend(request: Request) -> JSONResponse:
        if not client_header_ok(request):
            return error(403, "client")
        try:
            body = await read_body(request, cfg.max_body_bytes)
        except BodyTooLarge:
            return error(413, "too_large", limit_bytes=cfg.max_body_bytes)
        try:
            req = schemas.RecommendRequest.model_validate_json(body)
        except ValidationError as e:
            return validation_error(e)

        catalog = state["catalog"] = claude.refresh_catalog(state["catalog"])
        community = community_for(req.hardware) if cfg.community_in_prompt else None
        best = community["best"] if community else {}
        community_tag = "|".join(str(best.get(k, "")) for k in ("console", "dlss", "framegen", "mip_drop"))
        key = cache_key(req, cfg.model, claude.PROMPT_VERSION + ":" + catalog.digest() + ":" + community_tag)
        hit = store.cache_get(key)
        if hit is not None:
            log.info("recommend: cache hit")
            return JSONResponse({**hit, "cached": True})
        if not configured:
            # Before the rate limit: the player's daily requests are not spent on it.
            return error(502, "not_configured")

        ip = client_ip(request)
        install = str(req.install_id)
        over = store.take(install, ip)
        if over is not None:
            log.info("recommend: %s limit reached", over)
            return error(429, "rate_limit", headers={"Retry-After": str(seconds_to_midnight())}, scope=over)

        reserve = cfg.budget_reserve_usd
        if store.spent_today() + (state["inflight"] + 1) * reserve > cfg.daily_budget_usd:
            store.give_back(install, ip)
            log.warning("recommend: daily budget reached")
            return error(503, "budget", headers={"Retry-After": str(seconds_to_midnight())})

        state["inflight"] += 1
        try:
            async with gate:
                async with asyncio.timeout(cfg.request_timeout_s - 5):
                    answer = await advisor.recommend(req, catalog, community)
        except claude.Refused as e:
            store.add_spend(e.cost)
            return error(422, "refused")
        except claude.Truncated as e:
            store.add_spend(e.cost)
            store.give_back(install, ip)
            return error(502, "max_tokens")
        except claude.BadOutput as e:
            store.add_spend(e.cost)
            store.give_back(install, ip)
            return error(502, "bad_output")
        except anthropic.RateLimitError as e:
            store.give_back(install, ip)
            retry = e.response.headers.get("retry-after", "60")
            log.warning("recommend: upstream rate limited (retry-after %s)", retry)
            return error(503, "upstream_rate_limited", headers={"Retry-After": retry if retry.isdigit() else "60"})
        except anthropic.APIStatusError as e:
            store.give_back(install, ip)
            log.error("recommend: upstream error %s (%s)", e.status_code, getattr(e, "type", None))
            return error(502, "upstream", status=e.status_code)
        except anthropic.APIConnectionError as e:
            store.give_back(install, ip)
            log.error("recommend: upstream unreachable (%s)", type(e).__name__)
            return error(502, "upstream_unreachable")
        except TimeoutError:
            # Usage unknown: charge the worst case so the cap still holds.
            store.add_spend(claude.worst_case_cost(cfg.model, cfg.max_tokens, advisor.fallbacks == "default"))
            store.give_back(install, ip)
            log.error("recommend: timed out")
            return error(504, "timeout")
        finally:
            state["inflight"] -= 1

        store.add_spend(answer.cost)
        out = claude.sanitize(answer.data, req.current, catalog, req.lang)
        resp = schemas.RecommendResponse(**out, model=answer.model, cached=False).model_dump(mode="json")
        store.cache_put(key, resp)
        log.info("recommend: ok model=%s cost=$%.4f switches=%d", answer.model, answer.cost, len(out["switches"]))
        return JSONResponse(resp)

    # -----------------------------------------------------------------------------------------
    # Session reports (opt-in)
    # -----------------------------------------------------------------------------------------

    async def read_json_body(request: Request, compressed_limit: int, plain_limit: int) -> bytes | JSONResponse:
        ctype = request.headers.get("content-type", "").split(";")[0].strip().lower()
        if ctype != "application/json":
            return error(415, "content_type", expected="application/json")
        encoding = request.headers.get("content-encoding", "identity").strip().lower()
        if encoding not in ("identity", "gzip"):
            return error(415, "content_encoding", accepted=["gzip", "identity"])
        try:
            if encoding == "gzip":
                return gunzip_limited(await read_body(request, compressed_limit), plain_limit)
            return await read_body(request, min(compressed_limit, plain_limit))
        except BodyTooLarge:
            return error(413, "too_large", limit_bytes=compressed_limit, limit_uncompressed_bytes=plain_limit)
        except BadGzip:
            return error(400, "bad_gzip")

    @app.post("/v1/sessions", status_code=201)
    async def post_session(request: Request) -> JSONResponse:
        if not client_header_ok(request):
            return error(403, "client")
        body = await read_json_body(request, cfg.sessions_max_body_bytes, cfg.sessions_max_uncompressed_bytes)
        if isinstance(body, JSONResponse):
            return body
        try:
            report = sessions.SessionReport.model_validate_json(body)
        except ValidationError as e:
            return validation_error(e)
        ip = client_ip(request)
        over = store.take(str(report.install_id), ip, scope="sessions:", per_install=cfg.sessions_per_install, per_ip=cfg.sessions_per_ip)
        if over is not None:
            log.info("sessions: %s limit reached", over)
            return error(429, "rate_limit", headers={"Retry-After": str(seconds_to_midnight())}, scope=over)
        sid = await asyncio.to_thread(sstore.add, report)
        log.info("sessions: stored (%d log lines, exit %s%s)", len(report.log.lines), report.session.exit_reason, ", experiment" if sessions.experiment_of(report.experiment, report.settings.overrides) else "")
        return JSONResponse({"id": sid}, status_code=201)

    @app.delete("/v1/sessions/mine")
    async def delete_mine(request: Request) -> JSONResponse:
        """LGPD: deletes every session report of one install (the launcher's "apagar meus dados")."""
        if not client_header_ok(request):
            return error(403, "client")
        body = await read_json_body(request, cfg.max_body_bytes, cfg.max_body_bytes)
        if isinstance(body, JSONResponse):
            return body
        try:
            req = sessions.DeleteMine.model_validate_json(body)
        except ValidationError as e:
            return validation_error(e)
        n = await asyncio.to_thread(sstore.delete_install, str(req.install_id))
        state["insights_at"] = 0.0
        log.info("sessions: deleted on request (%d rows)", n)
        return JSONResponse({"deleted": n})

    def current_insights() -> list[dict]:
        now = time.time()
        if state["insights"] is None or now - state["insights_at"] > 600:
            state["insights"] = sessions.insights(sstore.rows(), cfg.insights_min_sessions)
            state["insights_at"] = now
        return state["insights"]

    def community_for(hw: schemas.Hardware) -> dict | None:
        vc, rc = sessions.vram_class(hw.gpu.vram_gb), sessions.ram_class(hw.ram_gb)
        return next((c for c in current_insights() if c["vram_class"] == vc and c["ram_class"] == rc), None)

    app.state.refresh_insights = lambda: state.update(insights_at=0.0)

    @app.get("/v1/insights")
    async def get_insights(request: Request) -> JSONResponse:
        q = request.query_params
        vc_raw, rc_raw = (q.get("vram_class") or "").strip(), (q.get("ram_class") or "").strip()
        vc = _VRAM_ALIASES.get(vc_raw) if vc_raw else ""
        rc = _RAM_ALIASES.get(rc_raw) if rc_raw else ""
        if vc is None or rc is None:
            return error(422, "invalid", vram_classes=list(sessions.VRAM_CLASSES), ram_classes=list(sessions.RAM_CLASSES))
        data = await asyncio.to_thread(current_insights)
        classes = [c for c in data if (not vc or c["vram_class"] == vc) and (not rc or c["ram_class"] == rc)]
        body = {
            "min_sessions": cfg.insights_min_sessions,
            "generated_at": datetime.fromtimestamp(state["insights_at"], timezone.utc).isoformat().replace("+00:00", "Z"),
            "classes": classes,
        }
        return JSONResponse(body, headers={"Cache-Control": "public, max-age=600"})

    admin.register(app, cfg, sstore, client_ip)
    return app
