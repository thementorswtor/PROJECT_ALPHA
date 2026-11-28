"""POST /v1/sessions, DELETE /v1/sessions/mine, retention, aggregates and /v1/insights."""

import copy
import gzip
import json
import time
import uuid

import pytest

from app import sessions as S
from conftest import HEADERS, request_body

URL = "/v1/sessions"


def report(**over) -> dict:
    hw = copy.deepcopy(request_body()["hardware"])
    r = {
        "install_id": str(uuid.uuid4()),
        "launcher_version": "0.2.0",
        "runtime_commit": "a1b2c3d",
        "lang": "pt-BR",
        "hardware": hw,
        "settings": {
            "console": "series-s", "dlss": "performance", "framegen": "0", "ray_tracing": False, "mip_drop": "1",
            "residency": "off", "keyboard_mouse": False, "controller": "xbox", "overrides": {"VICTORY_THIN": "1"},
        },
        "session": {
            "started_at": "2026-11-28T17:30:00Z", "duration_s": 1380, "exit_reason": "closed", "exit_code": 0,
            "avg_fps": 21.4, "min_fps": 9.8, "max_fps": 31.0, "p1_low_fps": 11.2, "frames": 29500,
            "vram_budget_mb": 7600, "vram_peak_mb": 7420, "ram_free_min_mb": 2100,
            "budget_lines": ["budget: VRAM 7.1/8 GB, shared 2.3 GB"], "device_removed_code": None,
        },
        "log": {"lines": ["[victory] start", "\tshader cache: 1200 hits (render.cpp@412)", "frame 100: 21 fps", "window closed"], "truncated": False},
    }  # fmt: skip
    for k, v in over.items():
        r[k] = v
    return r


def post(tc, body, headers=None, gz=False):
    data = json.dumps(body).encode()
    h = {"Content-Type": "application/json", **HEADERS, **(headers or {})}
    if gz:
        data = gzip.compress(data)
        h["Content-Encoding"] = "gzip"
    return tc.post(URL, content=data, headers=h)


def test_report_is_stored(api):
    tc, _, app = api
    body = report()
    r = post(tc, body)
    assert r.status_code == 201, r.text
    sid = r.json()["id"]
    row = app.state.sessions.get(sid)
    assert row["gpu_name"] == "NVIDIA GeForce RTX 4060" and row["vram_class"] == "8" and row["ram_class"] == "16"
    assert row["combo"] == "series-s|performance|0|1" and row["controller"] == "xbox"
    assert row["install_hash"] != body["install_id"] and body["install_id"] not in json.dumps(row)
    assert app.state.sessions.log_text(sid) == "\n".join(body["log"]["lines"])
    cols = [c[1] for c in app.state.sessions.db.execute("PRAGMA table_info(sessions)").fetchall()]
    assert not any("ip" == c or c.startswith("ip_") for c in cols), "no IP column"


def test_gzip_body(api):
    tc, _, _ = api
    assert post(tc, report(), gz=True).status_code == 201


def test_body_and_encoding_errors(make_app):
    tc, _, _ = make_app(sessions_max_body_bytes=2000, sessions_max_uncompressed_bytes=50_000)
    big = report()
    big["log"]["lines"] = [f"line {i} " + "x" * 400 for i in range(100)]
    assert post(tc, big).status_code == 413, "plain body over the compressed limit"
    assert post(tc, big, gz=True).status_code == 201, "the same report gzipped fits"
    bomb = gzip.compress(b"{" + b" " * 200_000 + b"}")
    r = tc.post(URL, content=bomb, headers={"Content-Type": "application/json", "Content-Encoding": "gzip", **HEADERS})
    assert r.status_code == 413 and r.json()["error"] == "too_large"
    r = tc.post(URL, content=b"not gzip", headers={"Content-Type": "application/json", "Content-Encoding": "gzip", **HEADERS})
    assert r.status_code == 400 and r.json()["error"] == "bad_gzip"
    r = tc.post(URL, content=b"{}", headers={"Content-Type": "application/json", "Content-Encoding": "br", **HEADERS})
    assert r.status_code == 415
    r = tc.post(URL, content=json.dumps(report()), headers={"Content-Type": "text/plain", **HEADERS})
    assert r.status_code == 415
    assert post(tc, report(), headers={"X-Project-Alpha": ""}).status_code == 403


@pytest.mark.parametrize(
    "where,text",
    [
        ("log", "loading C:\\Users\\leo\\AppData\\Local\\victory\\x.bin"),
        ("log", "cache at D:\\Games\\title"),
        ("log", "opened \\Users\\leo\\file"),
        ("log", "mounted /Users/leo/Library"),
        ("log", "proton prefix /home/leo/.steam"),
        ("log", "contact leo.silva@example.com"),
        ("log", "share \\\\NAS01\\games"),
        ("budget", "budget E:/data/x"),
        ("override", "C:\\victory\\bindings.ini"),
        ("exit_text_like_log", "bad\x07bell"),
    ],
)
def test_unscrubbed_text_is_rejected(api, where, text):
    tc, _, app = api
    body = report()
    if where in ("log", "exit_text_like_log"):
        body["log"]["lines"].append(text)
    elif where == "budget":
        body["session"]["budget_lines"].append(text)
    else:
        body["settings"]["overrides"]["VICTORY_MNK_BINDINGS"] = text
    r = post(tc, body)
    assert r.status_code == 422, r.text
    assert "leo" not in r.text, "the rejected value is not echoed"
    assert app.state.sessions.rows() == []


def test_scrub_check_leaves_ordinary_log_text_alone():
    for ok in ["shader cache (render.cpp@412)", "0x887A0006 DXGI_ERROR_DEVICE_HUNG", "VRAM 7.1/8 GB", "victory.exe exited", "module@1.2.3", "frame 100: 21 fps\tok", "assets/textures/a.dds"]:
        assert S.unscrubbed(ok) is None, ok


@pytest.mark.parametrize(
    "mutate",
    [
        lambda b: b.__setitem__("extra", 1),
        lambda b: b["settings"].__setitem__("controller", "wheel"),
        lambda b: b["session"].__setitem__("exit_reason", "boom"),
        lambda b: b["session"].__setitem__("started_at", "2026-11-28T17:30:00"),  # no timezone
        lambda b: b["session"].__setitem__("budget_lines", ["x"] * 51),
        lambda b: b["session"].__setitem__("device_removed_code", "DEVICE_HUNG"),
        lambda b: b["log"].__setitem__("lines", ["x"] * 4001),
        lambda b: b["log"].__setitem__("lines", ["x" * 501]),
        lambda b: b.__setitem__("runtime_commit", "a b c"),
        lambda b: b["session"].__setitem__("duration_s", "1380"),
    ],
)
def test_strict_report_shape(api, mutate):
    tc, _, _ = api
    body = report()
    mutate(body)
    assert post(tc, body).status_code == 422


def test_session_limits(make_app):
    tc, _, _ = make_app(sessions_per_install=2, sessions_per_ip=3)
    install = str(uuid.uuid4())
    assert post(tc, report(install_id=install)).status_code == 201
    assert post(tc, report(install_id=install)).status_code == 201
    r = post(tc, report(install_id=install))
    assert r.status_code == 429 and r.json()["scope"] == "install"
    assert post(tc, report()).status_code == 201
    assert post(tc, report()).json()["scope"] == "ip"


def test_session_limits_are_separate_from_recommend(make_app):
    tc, _, _ = make_app(per_install=1, sessions_per_install=5)
    install = str(uuid.uuid4())
    for _ in range(3):
        assert post(tc, report(install_id=install)).status_code == 201
    b = request_body()
    b["install_id"] = install
    assert tc.post("/v1/recommend", content=json.dumps(b), headers={"Content-Type": "application/json", **HEADERS}).status_code == 200


def test_install_hash_is_stable_and_salted(tmp_path, make_app):
    tc, _, app = make_app()
    install = str(uuid.uuid4())
    a = post(tc, report(install_id=install)).json()["id"]
    b = post(tc, report(install_id=install)).json()["id"]
    st = app.state.sessions
    assert st.get(a)["install_hash"] == st.get(b)["install_hash"], "one install's sessions group together"
    assert st.get(a)["install_hash"] != S.hashlib.sha256(install.encode()).hexdigest(), "salted"
    salt_file = tmp_path / "sessions.salt"
    assert salt_file.exists() and len(salt_file.read_text().strip()) == 64
    again = S.SessionStore(str(tmp_path / "sessions.sqlite3"))
    assert again.install_hash(install) == st.get(a)["install_hash"], "the salt survives a restart"
    other = S.SessionStore(str(tmp_path / "other" / "s.sqlite3"))
    assert other.install_hash(install) != st.get(a)["install_hash"]


def test_delete_mine(api):
    tc, _, app = api
    mine, theirs = str(uuid.uuid4()), str(uuid.uuid4())
    for i in (mine, mine, theirs):
        post(tc, report(install_id=i))
    r = tc.request("DELETE", "/v1/sessions/mine", content=json.dumps({"install_id": mine}), headers={"Content-Type": "application/json", **HEADERS})
    assert r.status_code == 200 and r.json() == {"deleted": 2}
    assert len(app.state.sessions.rows()) == 1
    assert app.state.sessions.db.execute("SELECT COUNT(*) FROM session_logs").fetchone()[0] == 1, "logs go with their rows"
    r = tc.request("DELETE", "/v1/sessions/mine", content=json.dumps({"install_id": "nope"}), headers={"Content-Type": "application/json", **HEADERS})
    assert r.status_code == 422


def test_retention(tmp_path):
    st = S.SessionStore(str(tmp_path / "r.sqlite3"), retention_days=90)
    now = time.time()
    old = st.add(S.SessionReport.model_validate_json(json.dumps(report())), now=now - 91 * 86400)
    new = st.add(S.SessionReport.model_validate_json(json.dumps(report())), now=now - 89 * 86400)
    assert st.purge(now=now) == 1
    assert st.get(old) is None and st.log_text(old) is None
    assert st.get(new) is not None


def test_classes():
    assert [S.vram_class(g) for g in (4, 6, 6.4, 8, 7.6, 10, 12, 16, 15.9, 20, 24)] == ["≤6", "≤6", "≤6", "8", "8", "10–12", "10–12", "16", "16", "20+", "20+"]
    assert [S.ram_class(g) for g in (8, 7.9, 15.8, 16, 32, 31.9, 64)] == ["8", "8", "16", "16", "32+", "32+", "32+"]


def row(combo: str, exit_reason: str = "closed", duration: int = 1000, fps: float | None = 20.0, vc: str = "8", rc: str = "16", **kw) -> dict:
    base = {
        "id": uuid.uuid4().hex[:16], "created_at": 1_800_000_000.0, "day": "2027-01-15", "install_hash": "h", "gpu_name": "RTX 4060", "gpu_vendor": "NVIDIA",
        "vram_class": vc, "ram_class": rc, "combo": combo, "exit_reason": exit_reason, "duration_s": duration, "avg_fps": fps,
        "device_removed_code": None, "launcher_version": "0.2.0", "runtime_commit": "a1b2c3d",
    }  # fmt: skip
    base.update(kw)
    return base


SAFE = "series-s|performance|0|1"
HEAVY = "series-x|quality|2|auto"


def test_aggregate_math():
    rows = (
        [row(SAFE, duration=1200 + i * 10, fps=20 + i) for i in range(9)] + [row(SAFE, "gpu_hung", duration=300, fps=15)]
        + [row(HEAVY, "out_of_ram" if i < 6 else "closed", duration=200, fps=30) for i in range(10)]
        + [row("series-s|dlaa|0|0", duration=5000, fps=40), row("series-s|dlaa|0|0", duration=5000, fps=40)]
        + [row(SAFE, vc="16", rc="32+", device_removed_code="0x887A0006", launcher_version="0.3.0", day="2027-01-16", created_at=1_800_090_000.0)]
    )  # fmt: skip
    d = S.dashboard_data(rows, min_combo=5)
    t = d["totals"]
    assert t["sessions"] == 23 and t["crashes"] == 7 and abs(t["crash_rate"] - 7 / 23) < 1e-12
    cls = next(c for c in d["classes"] if c["vram_class"] == "8" and c["ram_class"] == "16")
    assert cls["best"] == SAFE, "few crashes over 10 sessions beats a 2-session combo and a crashy one"
    safe = next(c for c in cls["combos"] if c["combo"] == SAFE)
    assert safe["sessions"] == 10 and safe["crashes"] == 1 and abs(safe["crash_rate"] - 0.1) < 1e-12
    assert safe["median_fps"] == 23.5  # median of 15, 20..28
    heavy = next(c for c in cls["combos"] if c["combo"] == HEAVY)
    assert abs(heavy["crash_rate"] - 0.6) < 1e-12 and heavy["median_duration_s"] == 200
    assert [x["key"] for x in d["by_vram"]] == ["8", "16"], "fixed class order"
    assert dict(d["exit_reasons"])["out_of_ram"] == 6
    assert d["device_removed"] == [("0x887A0006", 1)]
    assert [v["launcher_version"] for v in d["versions"]] == ["0.3.0", "0.2.0"], "newest build first"
    assert [p["day"] for p in d["per_day"]] == ["2027-01-15", "2027-01-16"]
    assert S.wilson_upper(0, 2) > S.wilson_upper(1, 10), "two clean sessions are weaker evidence than 1 crash in 10"


def test_insights_need_enough_sessions():
    rows = [row(SAFE) for _ in range(19)]
    assert S.insights(rows, 20) == []
    rows.append(row(SAFE))
    out = S.insights(rows, 20)
    assert len(out) == 1 and out[0]["best"]["console"] == "series-s" and out[0]["best"]["sessions"] == 20
    assert "install_hash" not in json.dumps(out) and "crashes" not in out[0]["best"]


def seed(store, n: int, combo_settings: dict, exit_reason: str = "closed"):
    for _ in range(n):
        r = report()
        r["settings"].update(combo_settings)
        r["session"]["exit_reason"] = exit_reason
        store.add(S.SessionReport.model_validate_json(json.dumps(r)))


def test_insights_endpoint_and_recommend_context(api):
    tc, fake, app = api
    assert tc.get("/v1/insights").json()["classes"] == []
    seed(app.state.sessions, 20, {})
    seed(app.state.sessions, 20, {"console": "series-x", "dlss": "quality", "framegen": "2", "mip_drop": "auto"}, "gpu_hung")
    app.state.refresh_insights()
    r = tc.get("/v1/insights", params={"vram_class": "8", "ram_class": "16"})
    assert r.status_code == 200 and "max-age" in r.headers["Cache-Control"]
    body = r.json()
    assert body["min_sessions"] == 20 and len(body["classes"]) == 1
    best = body["classes"][0]["best"]
    assert (best["console"], best["dlss"], best["framegen"], best["mip_drop"], best["crash_rate"]) == ("series-s", "performance", "0", "1", 0.0)
    assert tc.get("/v1/insights", params={"vram_class": "16"}).json()["classes"] == []
    assert tc.get("/v1/insights", params={"vram_class": "9"}).status_code == 422
    assert tc.get("/v1/insights?ram_class=32+").status_code == 200, "a '+' decoded as a space still works"

    # The same aggregate goes to the model, in the user message (the system prompt stays the same).
    r = tc.post("/v1/recommend", content=json.dumps(request_body()), headers={"Content-Type": "application/json", **HEADERS})
    assert r.status_code == 200
    user = fake.calls[-1][1]["messages"][0]["content"]
    assert "<dados_da_comunidade>" in user and '"crash_rate": 0.0' in user
    assert '"crash_rate": 0.0' not in fake.calls[-1][1]["system"][0]["text"], "the aggregate is not in the cached system prompt"


def test_community_off(make_app):
    tc, fake, app = make_app(community_in_prompt=False)
    seed(app.state.sessions, 20, {})
    tc.post("/v1/recommend", content=json.dumps(request_body()), headers={"Content-Type": "application/json", **HEADERS})
    assert "<dados_da_comunidade>" not in fake.calls[-1][1]["messages"][0]["content"]
