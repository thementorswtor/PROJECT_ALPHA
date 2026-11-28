"""Rate limits (install / IP), the client IP behind Caddy, the daily budget and the cost."""

import json
import uuid
from types import SimpleNamespace

import anthropic
import httpx2

from app import claude
from app.limits import Limits, Store, ip_key
from conftest import HEADERS, message, request_body


def post(tc, body, headers=None):
    return tc.post("/v1/recommend", content=json.dumps(body), headers={"Content-Type": "application/json", **HEADERS, **(headers or {})})


def varied(i: int, install: str | None = None) -> dict:
    """A request that misses the cache (a different page file each time)."""
    b = request_body()
    b["hardware"]["pagefile_gb"] = 20 + i
    if install:
        b["install_id"] = install
    return b


def test_per_install_limit(make_app):
    tc, fake, _ = make_app(per_install=3, per_ip=100)
    install = str(uuid.uuid4())
    for i in range(3):
        assert post(tc, varied(i, install)).status_code == 200
    r = post(tc, varied(99, install))
    assert r.status_code == 429 and r.json() == {"error": "rate_limit", "scope": "install"}
    assert int(r.headers["Retry-After"]) > 0
    assert len(fake.calls) == 3
    assert post(tc, varied(100)).status_code == 200, "another install still has its quota"


def test_per_ip_limit(make_app):
    tc, fake, _ = make_app(per_install=100, per_ip=2)
    assert post(tc, varied(1)).status_code == 200
    assert post(tc, varied(2)).status_code == 200
    r = post(tc, varied(3))
    assert r.status_code == 429 and r.json()["scope"] == "ip"


def test_cache_hits_do_not_use_the_quota(make_app):
    tc, fake, _ = make_app(per_install=1)
    body = request_body()
    assert post(tc, body).status_code == 200
    for _ in range(3):
        r = post(tc, body)
        assert r.status_code == 200 and r.json()["cached"] is True
    assert len(fake.calls) == 1


def test_forwarded_for_is_trusted_only_from_the_proxy(make_app):
    # From Caddy (a compose-network address): each X-Forwarded-For is its own client.
    tc, _, _ = make_app(peer=("172.18.0.3", 40000), per_install=100, per_ip=1)
    assert post(tc, varied(1), {"X-Forwarded-For": "203.0.113.7"}).status_code == 200
    assert post(tc, varied(2), {"X-Forwarded-For": "203.0.113.8"}).status_code == 200
    assert post(tc, varied(3), {"X-Forwarded-For": "203.0.113.7"}).status_code == 429
    # Only the last entry counts (Caddy's): a spoofed first entry does not dodge the limit.
    assert post(tc, varied(4), {"X-Forwarded-For": "1.2.3.4, 203.0.113.8"}).status_code == 429


def test_forwarded_for_is_ignored_from_anyone_else(make_app):
    tc, _, _ = make_app(peer=("198.51.100.20", 40000), per_install=100, per_ip=1)
    assert post(tc, varied(1), {"X-Forwarded-For": "203.0.113.7"}).status_code == 200
    assert post(tc, varied(2), {"X-Forwarded-For": "203.0.113.9"}).status_code == 429, "same real peer"


def test_upstream_failures_give_the_quota_back(make_app):
    tc, fake, _ = make_app(per_install=1)
    req = httpx2.Request("POST", "https://api.anthropic.com/v1/messages")
    fake.replies = [anthropic.APIConnectionError(request=req)]
    install = str(uuid.uuid4())
    assert post(tc, varied(1, install)).status_code == 502
    assert post(tc, varied(2, install)).status_code == 200, "the failed call was not counted"


def test_budget_cap_returns_503_without_calling(make_app):
    tc, fake, app = make_app(daily_budget_usd=1.0, budget_reserve_usd=0.25)
    app.state.store.add_spend(0.80)
    r = post(tc, request_body())
    assert r.status_code == 503 and r.json() == {"error": "budget"}
    assert fake.calls == []
    h = tc.get("/v1/health").json()
    assert h["ok"] is True and h["model"] == "claude-opus-5-5" and abs(h["budget_left_usd"] - 0.2) < 1e-9


def test_spend_is_recorded_from_usage(make_app):
    tc, fake, app = make_app()
    fake.replies = [message(usage={"input_tokens": 1_000_000, "output_tokens": 0, "cache_read_input_tokens": 0})]
    assert post(tc, request_body()).status_code == 200
    assert abs(app.state.store.spent_today() - 4.0) < 1e-9
    assert abs(tc.get("/v1/health").json()["budget_left_usd"] - 1.0) < 1e-9


def test_prices():
    m = 1_000_000
    assert claude.usage_cost("claude-opus-5-5", m, m, 0, 0) == 24.0
    assert claude.usage_cost("claude-sonnet-5-5", m, m, 0, 0) == 12.0
    assert abs(claude.usage_cost("claude-haiku-5-5", m, m, 0, 0) - 0.6) < 1e-12
    assert abs(claude.usage_cost("claude-opus-5-5", 0, 0, m, 0) - 5.0) < 1e-12, "5-minute cache writes are 1.25x input"
    assert abs(claude.usage_cost("claude-opus-5-5", 0, 0, 0, m) - 0.20) < 1e-12, "cache reads $0.20 on Opus 5.5"
    assert abs(claude.usage_cost("claude-sonnet-5-5", 0, 0, 0, m) - 0.10) < 1e-12
    assert claude.usage_cost("some-unknown-model", m, 0, 0, 0) == 5.0, "unknown: the most expensive row"


def test_fallback_iterations_are_all_priced():
    it = lambda model, i, o: SimpleNamespace(type="message", model=model, input_tokens=i, output_tokens=o, cache_creation_input_tokens=0, cache_read_input_tokens=0)  # noqa: E731
    resp = message(model="claude-opus-4-8", iterations=[it("claude-opus-5-5", 1_000_000, 0), it("claude-opus-4-8", 0, 1_000_000)])
    assert claude.response_cost(resp, "claude-opus-5-5") == 4.0 + 25.0


def test_store_hashes_and_rotates(tmp_path):
    s = Store(str(tmp_path / "s.db"), Limits(per_install=1, per_ip=10))
    install, ip = str(uuid.uuid4()), "203.0.113.5"
    day1 = 1_800_000_000.0
    assert s.take(install, ip, now=day1) is None
    assert s.take(install, ip, now=day1) == "install"
    rows = s.db.execute("SELECT key FROM hits").fetchall()
    assert all(install not in k and ip not in k for (k,) in rows), "only hashes are stored"
    assert s.take(install, ip, now=day1 + 86400) is None, "a new day, a new quota"
    assert s.db.execute("SELECT COUNT(*) FROM salt").fetchone()[0] == 1, "yesterday's salt is gone"
    assert s.db.execute("SELECT COUNT(*) FROM hits WHERE day < '2027-01-16'").fetchone()[0] == 0


def test_ipv6_is_limited_by_its_64():
    assert ip_key("2001:db8:1:2:3:4:5:6") == ip_key("2001:db8:1:2:ffff::1") == "2001:db8:1:2::/64"
    assert ip_key("::ffff:203.0.113.5") == "203.0.113.5"
    assert ip_key("203.0.113.5") == "203.0.113.5"
