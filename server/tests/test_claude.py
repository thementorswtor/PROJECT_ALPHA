"""The Claude call (mocked client): request shape, cache, output checks, refusal / max_tokens and
upstream errors. No real API calls."""

import copy
import json

import anthropic
import httpx2
import pytest
from pydantic import ValidationError

from app import claude, schemas
from conftest import CATALOG, HEADERS, MODEL_ANSWER, message, request_body


def post(tc, body):
    return tc.post("/v1/recommend", content=json.dumps(body), headers={"Content-Type": "application/json", **HEADERS})


def test_request_follows_the_api_guidance(api):
    tc, fake, _ = api
    body = request_body()
    r = post(tc, body)
    assert r.status_code == 200, r.text
    surface, kw = fake.calls[0]
    assert surface == "beta"
    assert kw["model"] == "claude-opus-5-5"
    assert kw["betas"] == ["server-side-fallback-2026-07-01"] and kw["fallbacks"] == "default"
    assert kw["output_config"]["effort"] == "medium"
    assert kw["output_config"]["format"] == {"type": "json_schema", "schema": schemas.OUTPUT_SCHEMA}
    for banned in ("thinking", "temperature", "top_p", "top_k", "tool_choice", "tools"):
        assert banned not in kw, banned
    assert kw["messages"][-1]["role"] == "user" and len(kw["messages"]) == 1, "no assistant prefill"
    sys_block = kw["system"][0]
    assert sys_block["cache_control"] == {"type": "ephemeral"}
    assert "VICTORY_TEXTURE_POOL" in sys_block["text"] and "português" in sys_block["text"]
    user = kw["messages"][0]["content"]
    assert body["install_id"] not in user, "the install id never goes to the model"
    assert "RTX 4060" in user and "<dados_do_pc>" in user


def test_system_prompt_is_byte_identical_between_requests(api):
    tc, fake, _ = api
    post(tc, request_body())
    b = request_body()
    b["hardware"]["ram_gb"] = 31.9
    post(tc, b)
    assert fake.calls[0][1]["system"] == fake.calls[1][1]["system"]


def test_fallbacks_off_and_haiku_use_the_plain_endpoint(make_app):
    tc, fake, _ = make_app(fallbacks="off")
    post(tc, request_body())
    assert fake.calls[0][0] == "messages" and "fallbacks" not in fake.calls[0][1] and "betas" not in fake.calls[0][1]
    tc, fake, _ = make_app(model="claude-haiku-5-5")
    post(tc, request_body())
    assert fake.calls[0][0] == "messages" and fake.calls[0][1]["model"] == "claude-haiku-5-5"


def test_response_shape(api):
    tc, _, _ = api
    r = post(tc, request_body()).json()
    assert set(r) == {"summary", "settings", "reasons", "switches", "warnings", "graphics", "model", "cached"}
    assert r["settings"] == MODEL_ANSWER["settings"]
    assert set(r["reasons"]) == set(schemas.SETTING_FIELDS)
    assert r["switches"] == [{"name": "VICTORY_ALLOCATOR_TRIM", "value": "1", "reason": "Libera RAM."}]
    assert r["model"] == "claude-opus-5-5" and r["cached"] is False
    # an answer without "graphics" keeps the game's defaults
    assert r["graphics"] == {"anisotropy": "", "fps_limit": "", "vsync": False, "effects_off": [], "reason": ""}


def test_graphics_are_checked_against_the_lists():
    cur = schemas.CurrentGraphics(anisotropy="4", fps_limit="", vsync=False, effects_off=["glare"])
    raw = {"anisotropy": "32", "fps_limit": "60", "vsync": "yes", "effects_off": ["rtshadow", "sunshadow", "ao", "ao"], "reason": "Por causa da VRAM."}
    g = claude.sanitize_graphics(raw, cur)
    assert g == {"anisotropy": "4", "fps_limit": "60", "vsync": False, "effects_off": ["ao", "rtshadow"], "reason": "Por causa da VRAM."}
    assert claude.sanitize_graphics(None, None)["effects_off"] == []
    # the schema the model answers in names every effect, and the request takes the page's state
    assert schemas.OUTPUT_SCHEMA["properties"]["graphics"]["properties"]["effects_off"]["items"]["enum"] == list(schemas.EFFECTS)
    body = request_body()
    body["current"]["graphics"] = {"anisotropy": "8", "fps_limit": "", "vsync": False, "effects_off": ["ao"]}
    assert schemas.RecommendRequest.model_validate_json(json.dumps(body)).current.graphics.effects_off == ["ao"]
    body["current"]["graphics"]["effects_off"] = ["bloom"]
    with pytest.raises(ValidationError):
        schemas.RecommendRequest.model_validate_json(json.dumps(body))


def test_cache_hit_returns_the_stored_answer_without_a_call(api):
    tc, fake, _ = api
    body = request_body()
    first = post(tc, body).json()
    again = request_body()  # another install, same PC, same settings, same exit reasons
    again["hardware"]["ram_gb"] = 16.1  # rounds to the same 16 GB
    again["history"][0]["avg_fps"] = 30.0  # only the exit reasons are part of the key
    second = post(tc, again).json()
    assert second["cached"] is True
    assert {k: v for k, v in second.items() if k != "cached"} == {k: v for k, v in first.items() if k != "cached"}
    assert len(fake.calls) == 1
    changed = request_body()
    changed["current"]["dlss"] = "quality"
    assert post(tc, changed).json()["cached"] is False
    assert len(fake.calls) == 2


def test_cache_expires(make_app):
    tc, fake, app = make_app()
    body = request_body()
    post(tc, body)
    app.state.store.db.execute("UPDATE cache SET created = created - 8 * 86400")
    assert post(tc, body).json()["cached"] is False
    assert len(fake.calls) == 2


def test_output_validation_drops_what_the_schema_does_not_allow(api):
    tc, fake, _ = api
    bad = copy.deepcopy(MODEL_ANSWER)
    bad["settings"]["console"] = "ps5"
    bad["settings"]["framegen"] = "8"
    bad["settings"]["ray_tracing"] = "yes"
    bad["switches"] = [
        {"name": "VICTORY_MADE_UP", "value": "1", "reason": "não existe"},
        {"name": "VICTORY_TEXTURE_POOL", "value": "7", "reason": "fora da lista"},
        {"name": "VICTORY_THIN", "value": "C:\\x", "reason": "caminho"},
        {"name": "VICTORY_THIN", "value": "1", "reason": "ok"},
        {"name": "VICTORY_THIN", "value": "0", "reason": "repetido"},
        {"name": "VICTORY_TEXTURE_POOL", "value": "1", "reason": "ok"},
        {"name": "rm -rf", "value": "1", "reason": "lixo"},
    ]
    bad["warnings"] = ["a"] * 30
    fake.replies = [message(bad)]
    body = request_body()
    body["current"]["framegen"] = "0"
    r = post(tc, body).json()
    assert r["settings"]["console"] == "series-s", "out-of-schema value: the current one"
    assert r["settings"]["framegen"] == "0"
    assert r["settings"]["ray_tracing"] is False
    assert "Mantido" in r["reasons"]["console"]
    assert [s["name"] for s in r["switches"]] == ["VICTORY_THIN", "VICTORY_TEXTURE_POOL"]
    assert len(r["warnings"]) == claude.MAX_WARNINGS


def test_empty_catalog_means_no_switches(make_app, tmp_path):
    tc, fake, app = make_app(catalog_path=str(tmp_path / "missing.json"))
    r = post(tc, request_body()).json()
    assert r["switches"] == []
    assert "catálogo vazio" in fake.calls[0][1]["system"][0]["text"]


def test_refusal_is_422_and_still_costs(api):
    tc, fake, app = api
    fake.replies = [message(stop_reason="refusal")]
    r = post(tc, request_body())
    assert r.status_code == 422 and r.json() == {"error": "refused"}
    assert app.state.store.spent_today() > 0


def test_max_tokens_is_502(api):
    tc, fake, app = api
    fake.replies = [message(data='{"summary": "cut', stop_reason="max_tokens")]
    r = post(tc, request_body())
    assert r.status_code == 502 and r.json() == {"error": "max_tokens"}
    assert app.state.store.spent_today() > 0
    assert app.state.store.db.execute("SELECT COUNT(*) FROM cache").fetchone()[0] == 0


def test_non_json_answer_is_502(api):
    tc, fake, _ = api
    fake.replies = [message(data="não é JSON")]
    assert post(tc, request_body()).json() == {"error": "bad_output"}


def test_upstream_errors(api):
    tc, fake, _ = api
    req = httpx2.Request("POST", "https://api.anthropic.com/v1/messages")
    fake.replies = [
        anthropic.RateLimitError("slow down", response=httpx2.Response(429, headers={"retry-after": "30"}, request=req), body=None),
        anthropic.InternalServerError("boom", response=httpx2.Response(500, request=req), body=None),
        anthropic.AuthenticationError("bad key", response=httpx2.Response(401, request=req), body=None),
        anthropic.APIConnectionError(request=req),
    ]
    r = post(tc, request_body())
    assert r.status_code == 503 and r.json()["error"] == "upstream_rate_limited" and r.headers["Retry-After"] == "30"
    r = post(tc, request_body())
    assert r.status_code == 502 and r.json() == {"error": "upstream", "status": 500}
    r = post(tc, request_body())
    assert r.status_code == 502 and r.json() == {"error": "upstream", "status": 401}
    r = post(tc, request_body())
    assert r.status_code == 502 and r.json() == {"error": "upstream_unreachable"}


def test_catalog_formats():
    names = lambda d: sorted(claude.parse_catalog(d))  # noqa: E731
    assert names(CATALOG) == ["VICTORY_ALLOCATOR_TRIM", "VICTORY_TEXTURE_POOL", "VICTORY_THIN"]
    assert names(["VICTORY_A", "bad", 3]) == ["VICTORY_A"]
    assert names({"VICTORY_A": "desc", "VICTORY_B": {"values": [0, 1]}, "nope": "x"}) == ["VICTORY_A", "VICTORY_B"]
    assert claude.parse_catalog({"VICTORY_B": {"values": [0, 1]}})["VICTORY_B"].values == ("0", "1")
    assert names({"switches": {"VICTORY_C": {}}}) == ["VICTORY_C"]
    assert names(42) == []


def test_catalog_reloads_when_the_file_changes(api, catalog_file):
    import os

    tc, fake, _ = api
    post(tc, request_body())
    catalog_file.write_text(json.dumps(["VICTORY_NEW_ONE"]), encoding="utf-8")
    st = os.stat(catalog_file)
    os.utime(catalog_file, (st.st_atime, st.st_mtime + 10))
    post(tc, request_body())
    assert "VICTORY_NEW_ONE" in fake.calls[1][1]["system"][0]["text"]


def test_model_must_be_allowed(tmp_path, catalog_file):
    import pytest

    from app.main import Config, create_app
    from conftest import FakeClient

    with pytest.raises(SystemExit):
        create_app(Config(model="claude-3-opus", db_path=str(tmp_path / "x.db"), catalog_path=str(catalog_file)), FakeClient())


def test_real_sdk_sends_the_expected_wire_request(tmp_path, catalog_file):
    """The real AsyncAnthropic over a mock transport (no network): the SDK accepts the arguments
    and puts the beta header, fallbacks, output_config and the cached system block on the wire."""
    from fastapi.testclient import TestClient

    from app.main import Config, create_app

    seen = {}

    def handler(request: httpx2.Request) -> httpx2.Response:
        seen["url"] = str(request.url)
        seen["beta"] = request.headers.get("anthropic-beta")
        seen["key"] = request.headers.get("x-api-key")
        seen["body"] = json.loads(request.content)
        return httpx2.Response(
            200,
            json={
                "id": "msg_test",
                "type": "message",
                "role": "assistant",
                "model": "claude-opus-5-5",
                "content": [{"type": "text", "text": json.dumps(MODEL_ANSWER)}],
                "stop_reason": "end_turn",
                "stop_sequence": None,
                "usage": {"input_tokens": 100, "output_tokens": 200, "cache_creation_input_tokens": 1500, "cache_read_input_tokens": 0},
            },
        )

    client = anthropic.AsyncAnthropic(api_key="test-key", max_retries=0, http_client=anthropic.DefaultAsyncHttpxClient(transport=httpx2.MockTransport(handler)))
    app = create_app(Config(db_path=str(tmp_path / "w.db"), sessions_db_path=str(tmp_path / "ws.db"), catalog_path=str(catalog_file)), client)
    r = TestClient(app).post("/v1/recommend", content=json.dumps(request_body()), headers={"Content-Type": "application/json", **HEADERS})
    assert r.status_code == 200, r.text
    assert seen["url"].endswith("/v1/messages?beta=true") or seen["url"].endswith("/v1/messages")
    assert "server-side-fallback-2026-07-01" in seen["beta"]
    body = seen["body"]
    assert body["fallbacks"] == "default"
    assert body["output_config"]["effort"] == "medium" and body["output_config"]["format"]["type"] == "json_schema"
    assert body["system"][0]["cache_control"] == {"type": "ephemeral"}
    assert "thinking" not in body and "temperature" not in body
    expected = (100 * 4 + 1500 * 4 * 1.25 + 200 * 20) / 1_000_000
    assert abs(app.state.store.spent_today() - expected) < 1e-12


def test_lang_reaches_the_model_and_the_cache_key(api):
    tc, fake, _ = api
    pt = request_body()  # no "lang": pt-BR
    r1 = post(tc, pt).json()
    assert "<idioma>pt-BR</idioma>" in fake.calls[0][1]["messages"][0]["content"]
    en = request_body(lang="en")  # same PC and settings, other language: not a cache hit
    r2 = post(tc, en).json()
    assert r1["cached"] is False and r2["cached"] is False and len(fake.calls) == 2
    user = fake.calls[1][1]["messages"][0]["content"]
    assert "<idioma>en</idioma>" in user and "Recommend the settings." in user and '"lang"' not in user
    assert fake.calls[0][1]["system"] == fake.calls[1][1]["system"], "one cached system prompt for every language"
    sys_text = fake.calls[0][1]["system"][0]["text"]
    assert '"en" = inglês' in sys_text and "Não traduza nomes de switches" in sys_text
    assert post(tc, request_body(lang="en")).json()["cached"] is True
    assert post(tc, request_body(lang="fr")).status_code == 422


def test_kept_value_reason_follows_lang(api):
    tc, fake, _ = api
    bad = copy.deepcopy(MODEL_ANSWER)
    bad["settings"]["console"] = "ps5"
    fake.replies = [message(bad)]
    r = post(tc, request_body(lang="en")).json()
    assert r["reasons"]["console"] == "Current value kept (unexpected answer)."
