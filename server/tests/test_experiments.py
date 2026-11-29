"""A/B experiment sessions: the tag (field or VICTORY_AB_TAG override), the migration of an older
database, their exclusion from the community numbers, the experiments page and its CSV, and the
health features the launcher reads."""

import csv
import io
import json
import sqlite3

import pytest

from app import sessions as S
from conftest import HEADERS, request_body
from test_admin import TOKEN
from test_admin import make as make_admin
from test_sessions import post, report


def tagged(tag: str | None = None, override: str | None = None, fps: float = 30.0, exit_reason: str = "closed", **settings) -> dict:
    r = report()
    if tag is not None:
        r["experiment"] = tag
    if override is not None:
        r["settings"]["overrides"]["VICTORY_AB_TAG"] = override
    r["settings"].update(settings)
    r["session"]["avg_fps"] = fps
    r["session"]["exit_reason"] = exit_reason
    return r


def test_health_lists_the_experiment_feature(api):
    tc, _, _ = api
    body = tc.get("/v1/health").json()
    assert "experiment" in body["features"]


def test_tag_by_field_and_by_override(api):
    tc, _, app = api
    st = app.state.sessions
    r = post(tc, tagged("fx-bloom-off"))
    assert r.status_code == 201, r.text
    assert st.get(r.json()["id"])["experiment"] == "fx-bloom-off"
    r = post(tc, tagged(override="fx-base"))
    assert r.status_code == 201, r.text
    row = st.get(r.json()["id"])
    assert row["experiment"] == "fx-base" and json.loads(row["overrides"])["VICTORY_AB_TAG"] == "fx-base"
    r = post(tc, tagged("fx-a", override="fx-b"))
    assert st.get(r.json()["id"])["experiment"] == "fx-a", "the field wins over the override"
    r = post(tc, tagged(override="Not A Tag"))
    assert r.status_code == 201 and st.get(r.json()["id"])["experiment"] is None, "an override that is not a tag is just an override"
    assert st.get(post(tc, report()).json()["id"])["experiment"] is None


@pytest.mark.parametrize("bad", ["FX-Base", "fx base", "", "x" * 49, "fx/base", "c:\\x"])
def test_bad_experiment_field_is_refused(api, bad):
    tc, _, _ = api
    assert post(tc, tagged(bad)).status_code == 422


def test_migration_adds_the_column_and_fills_it(tmp_path):
    db = tmp_path / "old.sqlite3"
    old_cols = [c for c in S.COLUMNS if c != "experiment"]
    con = sqlite3.connect(db)
    con.execute(f"CREATE TABLE sessions ({', '.join(c + (' TEXT PRIMARY KEY' if c == 'id' else '') for c in old_cols)})")
    con.execute("CREATE TABLE session_logs (id TEXT PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE, gz BLOB NOT NULL)")
    for sid, ov in (("a" * 16, {"VICTORY_AB_TAG": "fx-base", "VICTORY_THIN": "1"}), ("b" * 16, {"VICTORY_THIN": "1"}), ("c" * 16, {"VICTORY_AB_TAG": "BAD TAG"})):
        con.execute("INSERT INTO sessions (id, created_at, overrides) VALUES (?, ?, ?)", (sid, 1.0e9, json.dumps(ov)))
    con.commit()
    con.close()
    st = S.SessionStore(str(db), str(tmp_path / "salt"))
    cols = [c[1] for c in st.db.execute("PRAGMA table_info(sessions)").fetchall()]
    assert "experiment" in cols
    assert st.get("a" * 16)["experiment"] == "fx-base"
    assert st.get("b" * 16)["experiment"] is None and st.get("c" * 16)["experiment"] is None
    # opening it again changes nothing
    S.SessionStore(str(db), str(tmp_path / "salt"))
    assert "experiment IS NULL" in S.Filters().sql()[0]


def test_experiments_stay_out_of_the_community_numbers(api):
    tc, fake, app = api
    st = app.state.sessions
    for _ in range(20):
        st.add(S.SessionReport.model_validate_json(json.dumps(report())))
    # 25 experiment sessions with another combo that never crashes: they must not become "the best"
    for i in range(25):
        st.add(S.SessionReport.model_validate_json(json.dumps(tagged(override=f"fx-run{i % 3}", console="series-x", dlss="quality", framegen="2", mip_drop="auto"))))
    assert len(st.rows()) == 20 and len(st.rows(S.Filters(experiments="include"))) == 45 and len(st.rows(S.Filters(experiments="only"))) == 25
    app.state.refresh_insights()
    classes = tc.get("/v1/insights").json()["classes"]
    assert len(classes) == 1 and classes[0]["sessions"] == 20
    assert [c["console"] for c in classes[0]["combos"]] == ["series-s"]
    r = tc.post("/v1/recommend", content=json.dumps(request_body()), headers={"Content-Type": "application/json", **HEADERS})
    assert r.status_code == 200
    user = fake.calls[-1][1]["messages"][0]["content"]
    assert '"sessions": 20' in user and "series-x" not in user.split("<dados_da_comunidade>")[1]


def test_dashboard_toggle(make_app):
    tc, _, app = make_admin(make_app)
    post(tc, report())
    for _ in range(2):
        post(tc, tagged("fx-bloom-off"))
    tc.post("/admin/login", data={"token": TOKEN})
    r = tc.get("/admin")
    assert r.status_code == 200
    assert "2 sessões de experimentos A/B ficaram fora" in r.text and 'name="exp"' in r.text
    assert r.text.count("/admin/sessions/") == 1, "only the community session is listed"
    r = tc.get("/admin", params={"exp": "1"})
    assert r.text.count("/admin/sessions/") == 3 and "fx-bloom-off" in r.text and "Incluindo sessões de experimentos" in r.text
    rows = list(csv.DictReader(io.StringIO(tc.get("/admin/export.csv").text.lstrip("\ufeff"))))
    assert len(rows) == 1 and rows[0]["experiment"] == ""
    rows = list(csv.DictReader(io.StringIO(tc.get("/admin/export.csv", params={"exp": "1"}).text.lstrip("\ufeff"))))
    assert len(rows) == 3


def row(tag: str, fps: float | None, exit_reason: str = "closed", duration: int = 300, vram: int | None = 7000, created_at: float = 1.8e9, commit: str = "abc1234") -> dict:
    return {"id": f"{abs(hash((tag, fps, created_at, exit_reason))):016x}"[:16], "experiment": tag, "avg_fps": fps, "p1_low_fps": None, "exit_reason": exit_reason, "duration_s": duration, "vram_peak_mb": vram, "created_at": created_at, "runtime_commit": commit}


def test_experiments_aggregation_and_delta():
    rows = (
        [row("fx-base", f, created_at=1.8e9 + i) for i, f in enumerate([30.0, 31.0, 32.0])]
        + [row("fx-bloom-off", f, created_at=1.8e9 + 10 + i) for i, f in enumerate([33.0, 34.5, 35.0])]
        + [row("fx-ao-off", 31.0, "gpu_hung", created_at=1.8e9 + 20), row("fx-ao-off", 31.0, created_at=1.8e9 + 21)]
        + [row("other", 10.0), row(None, 99.0)]
    )  # fmt: skip
    d = S.experiments_data(rows)
    assert d["baseline"] == "fx-base" and d["baseline_found"] and d["sessions"] == 9
    assert [g["prefix"] for g in d["groups"]] == ["fx-", "other"]
    fx = d["groups"][0]["tags"]
    assert [t["tag"] for t in fx] == ["fx-base", "fx-ao-off", "fx-bloom-off"], "the baseline first"
    base, ao, bloom = fx
    assert base["median_fps"] == 31.0 and base["delta"] == 0.0 and base["p5_fps"] == 30.0
    assert abs(bloom["delta"] - (34.5 / 31.0 - 1)) < 1e-12
    assert ao["crashes"] == 1 and ao["crash_rate"] == 0.5 and abs(ao["crash_upper"] - S.wilson_upper(1, 2)) < 1e-12
    assert ao["median_vram_peak_mb"] == 7000 and ao["median_duration_s"] == 300
    assert bloom["ids"][0] == rows[5]["id"], "newest session first"
    d2 = S.experiments_data(rows, baseline="fx-bloom-off")
    assert next(t for t in d2["groups"][0]["tags"] if t["tag"] == "fx-base")["delta"] == pytest.approx(31.0 / 34.5 - 1)
    d3 = S.experiments_data(rows, baseline="fx-missing")
    assert not d3["baseline_found"] and all(t["delta"] is None for g in d3["groups"] for t in g["tags"])
    assert S.experiment_prefix("fx-bloom-off") == "fx-" and S.experiment_prefix("plain") == "plain" and S.experiment_prefix("fx-") == "fx-"
    assert S.quantile([5.0, 1.0, 3.0], 0.05) == 1.0 and S.quantile([], 0.5) is None


def test_experiments_page_and_csv(make_app):
    tc, _, _ = make_admin(make_app)
    ids = {}
    for tag, fps in (("fx-base", 30.0), ("fx-base", 32.0), ("fx-bloom-off", 34.0), ("fx-ao-off", 29.0)):
        ids.setdefault(tag, []).append(post(tc, tagged(tag, fps=fps)).json()["id"])
    community = post(tc, report()).json()["id"]
    assert tc.get("/admin/experiments").status_code == 401
    tc.post("/admin/login", data={"token": TOKEN})
    r = tc.get("/admin/experiments")
    assert r.status_code == 200 and "experimentos A/B" in r.text
    assert "fx-bloom-off" in r.text and "+9.7%" in r.text, "34 against the baseline's median 31"
    assert f"/admin/sessions/{ids['fx-base'][0]}" in r.text and f"/admin/sessions/{community}" not in r.text
    r = tc.get("/admin/experiments", params={"base": "fx-bloom-off"})
    assert "Δ vs fx-bloom-off" in r.text
    r = tc.get("/admin/experiments", params={"base": "<script>"})
    assert r.status_code == 200 and "Δ vs fx-base" in r.text and "&lt;script&gt;" not in r.text, "an invalid baseline falls back to fx-base"
    r = tc.get("/admin/experiments.csv")
    assert r.status_code == 200 and r.headers["content-type"].startswith("text/csv")
    rows = list(csv.DictReader(io.StringIO(r.text.lstrip("\ufeff"))))
    assert len(rows) == 4 and list(rows[0])[:2] == ["experiment", "prefix"]
    assert {x["experiment"] for x in rows} == {"fx-base", "fx-bloom-off", "fx-ao-off"} and {x["prefix"] for x in rows} == {"fx-"}
    assert "install_hash" not in rows[0]
