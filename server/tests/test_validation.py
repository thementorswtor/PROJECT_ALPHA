"""Input checks: size, strict types, no path-like text, the client header."""

import json

import pytest

from app import schemas
from conftest import HEADERS, request_body


def post(tc, body, headers=HEADERS):
    return tc.post("/v1/recommend", content=json.dumps(body), headers={"Content-Type": "application/json", **headers})


def test_valid_request_is_answered(api):
    tc, fake, _ = api
    r = post(tc, request_body())
    assert r.status_code == 200, r.text
    assert len(fake.calls) == 1


def test_missing_api_key_is_reported_not_a_500(tmp_path, catalog_file, monkeypatch):
    from fastapi.testclient import TestClient

    from app.main import Config, create_app

    for name in ("ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN"):
        monkeypatch.delenv(name, raising=False)
    cfg = Config(db_path=str(tmp_path / "db.sqlite3"), sessions_db_path=str(tmp_path / "s.sqlite3"), catalog_path=str(catalog_file), per_install=1)
    tc = TestClient(create_app(cfg))  # the real SDK client, with no credentials
    assert tc.get("/v1/health").json()["configured"] is False
    for _ in range(2):  # the daily limit (1) is not spent on it
        r = post(tc, request_body(install_id="6f1c2b1e-8a5e-4d4f-9a51-0d1f3c2b7e10"))
        assert (r.status_code, r.json()["error"]) == (502, "not_configured")


def test_oversized_body_is_rejected_before_parsing(api):
    tc, fake, _ = api
    body = request_body()
    body["history"][0]["exit_text"] = "x" * 70_000
    r = post(tc, body)
    assert r.status_code == 413 and r.json()["error"] == "too_large"
    # A lying Content-Length does not get past the streamed count either.
    r = tc.post("/v1/recommend", content=b"{" + b" " * 70_000 + b"}", headers={**HEADERS, "Content-Type": "application/json"})
    assert r.status_code == 413
    assert fake.calls == []


@pytest.mark.parametrize(
    "mutate",
    [
        lambda b: b["hardware"]["gpu"].__setitem__("name", "C:\\Users\\leo\\gpu"),
        lambda b: b["hardware"]["cpu"].__setitem__("name", "D:/Games/cpu"),
        lambda b: b["current"]["overrides"].__setitem__("VICTORY_MNK_BINDINGS", "C:\\victory\\bindings.ini"),
        lambda b: b["current"]["overrides"].__setitem__("VICTORY_X", "/home/leo/x"),
        lambda b: b["history"][0].__setitem__("budget_line", "see %USERPROFILE% now"),
        lambda b: b["history"][0].__setitem__("exit_text", "log em ~/victory/err.log"),
        lambda b: b["history"][0].__setitem__("exit_text", "file://server/share"),
    ],
)
def test_path_like_content_is_rejected(api, mutate):
    tc, fake, _ = api
    body = request_body()
    mutate(body)
    r = post(tc, body)
    assert r.status_code == 422, r.text
    assert r.json()["error"] == "invalid"
    assert "leo" not in r.text, "the rejected value is not echoed back"
    assert fake.calls == []


@pytest.mark.parametrize(
    "mutate",
    [
        lambda b: b.__setitem__("extra", 1),
        lambda b: b["hardware"].__setitem__("username", "leo"),
        lambda b: b.__setitem__("install_id", "not-a-uuid"),
        lambda b: b["hardware"]["gpu"].__setitem__("vram_gb", "8"),
        lambda b: b["hardware"]["cpu"].__setitem__("cores", 14.5),
        lambda b: b["hardware"].__setitem__("hags", "true"),
        lambda b: b["current"].__setitem__("console", "ps5"),
        lambda b: b["current"].__setitem__("framegen", "1"),
        lambda b: b["current"].__setitem__("overrides", {f"VICTORY_S{i}": "1" for i in range(201)}),
        lambda b: b["current"].__setitem__("overrides", {"PATH": "x"}),
        lambda b: b["current"]["overrides"].__setitem__("VICTORY_LONG", "1" * 201),
        lambda b: b.__setitem__("history", b["history"] * 3),
        lambda b: b["history"][0].__setitem__("exit_reason", "exploded"),
        lambda b: b["history"][0].__setitem__("exit_text", "x" * 201),
        lambda b: b["history"][0].__setitem__("budget_line", "x" * 301),
        lambda b: b["hardware"]["gpu"].__setitem__("name", "bad\x00name"),
    ],
)
def test_strict_shapes(api, mutate):
    tc, fake, _ = api
    body = request_body()
    mutate(body)
    r = post(tc, body)
    assert r.status_code == 422, r.text
    assert fake.calls == []


def test_invalid_json_is_422(api):
    tc, _, _ = api
    r = tc.post("/v1/recommend", content=b"{not json", headers={**HEADERS, "Content-Type": "application/json"})
    assert r.status_code == 422


def test_client_header_is_required(api):
    tc, fake, _ = api
    assert post(tc, request_body(), headers={}).status_code == 403
    assert post(tc, request_body(), headers={"X-Project-Alpha": "bad build id!"}).status_code == 403
    assert fake.calls == []


def test_allowed_builds(make_app):
    tc, _, _ = make_app(allowed_builds=["0.2.0"])
    assert post(tc, request_body()).status_code == 403
    assert post(tc, request_body(), headers={"X-Project-Alpha": "0.2.0"}).status_code == 200


def test_ordinary_text_is_not_mistaken_for_a_path():
    for ok in ["28/11/2026 17:30", "VRAM 7.1/8 GB", "0x887A0005/0x887A0001", "Series S + DLSS", "RTX 40/50", "NVIDIA GeForce RTX 4060 Laptop GPU"]:
        assert not schemas.looks_like_path(ok), ok
    for bad in ["C:\\x", "c:/x", "\\\\server\\share", "/home/user/x", " /Users/me/x", "~/x", "%APPDATA%", "file://x"]:
        assert schemas.looks_like_path(bad), bad


def test_rebar_words_are_normalized():
    body = request_body()
    req = schemas.RecommendRequest.model_validate_json(json.dumps(body))
    assert req.hardware.rebar == "on"
