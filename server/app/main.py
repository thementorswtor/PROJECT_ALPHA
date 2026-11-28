"""Project Alpha recommendation server: POST /v1/recommend and GET /v1/health.

Run (inside the container): uvicorn --factory app.main:create_app --host 0.0.0.0 --port 8000
"""

from __future__ import annotations

import asyncio
import ipaddress
import logging
import os
import re
from dataclasses import dataclass, field
from typing import Any

import anthropic
from fastapi import FastAPI, Request
from fastapi.responses import JSONResponse
from pydantic import ValidationError

from . import claude, schemas
from .limits import Limits, Store, cache_key, seconds_to_midnight

log = logging.getLogger("projectalpha")

CLIENT_HEADER = "x-project-alpha"
_BUILD_ID = re.compile(r"^[0-9A-Za-z.+_\-]{1,64}$")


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
    per_install: int = 5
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

    @classmethod
    def from_env(cls) -> "Config":
        fb = _env("FALLBACKS", "default").lower()
        return cls(
            model=_env("MODEL", "claude-opus-5-5"),
            fallbacks="off" if fb in ("off", "0", "false", "no", "none") else "default",
            max_tokens=int(_env("MAX_TOKENS", "16000")),
            daily_budget_usd=float(_env("DAILY_BUDGET_USD", "5")),
            budget_reserve_usd=float(_env("BUDGET_RESERVE_USD", "0.25")),
            per_install=int(_env("LIMIT_PER_INSTALL", "5")),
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


def create_app(config: Config | None = None, client: Any = None) -> FastAPI:
    logging.basicConfig(level=_env("LOG_LEVEL", "INFO").upper(), format="%(asctime)s %(levelname)s %(name)s: %(message)s")
    cfg = config or Config.from_env()
    if cfg.model not in claude.ALLOWED_MODELS:
        raise SystemExit(f"MODEL={cfg.model!r} is not allowed; use one of {', '.join(claude.ALLOWED_MODELS)}")
    if client is None:
        # Credentials from ANTHROPIC_API_KEY (the SDK's default); never in the launcher.
        client = anthropic.AsyncAnthropic(timeout=cfg.anthropic_timeout_s, max_retries=cfg.anthropic_max_retries)

    store = Store(cfg.db_path, Limits(cfg.per_install, cfg.per_ip, cfg.daily_budget_usd, int(cfg.cache_ttl_days * 86400)))
    advisor = claude.Advisor(client, cfg.model, cfg.fallbacks, cfg.effort, cfg.max_tokens)
    trusted = [ipaddress.ip_network(c, strict=False) for c in cfg.trusted_proxies]
    state: dict[str, Any] = {"catalog": claude.load_catalog(cfg.catalog_path), "inflight": 0}
    gate = asyncio.Semaphore(cfg.max_concurrent)

    app = FastAPI(title="Project Alpha recommendations", docs_url=None, redoc_url=None, openapi_url=None)
    app.state.store = store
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
        return {"ok": True, "model": cfg.model, "budget_left_usd": round(store.budget_left(), 4)}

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
            # Where and why, never the rejected value itself.
            detail = [{"loc": ".".join(str(p) for p in err["loc"]), "msg": err["msg"]} for err in e.errors(include_input=False, include_url=False)][:20]
            return error(422, "invalid", detail=detail)

        catalog = state["catalog"] = claude.refresh_catalog(state["catalog"])
        key = cache_key(req, cfg.model, claude.PROMPT_VERSION + ":" + catalog.digest())
        hit = store.cache_get(key)
        if hit is not None:
            log.info("recommend: cache hit")
            return JSONResponse({**hit, "cached": True})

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
                    answer = await advisor.recommend(req, catalog)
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

    return app
