"""The admin dashboard: 404 without ADMIN_TOKEN, Bearer / cookie auth, throttling, pages, CSV."""

import csv
import io
import json

from app import admin
from app import sessions as S
from conftest import HEADERS
from test_sessions import post as post_session
from test_sessions import report

TOKEN = "f" * 64


def make(make_app, **kw):
    # https: the Secure cookie is only sent over https.
    return make_app(base_url="https://testserver", admin_token=TOKEN, **kw)


def test_no_token_means_no_admin(make_app):
    tc, _, _ = make_app(base_url="https://testserver")
    for path in ("/admin", "/admin/export.csv", "/admin/sessions/0123456789abcdef", "/admin/sessions/0123456789abcdef/log.txt"):
        assert tc.get(path, headers={"Authorization": f"Bearer {TOKEN}"}).status_code == 404, path
    assert tc.post("/admin/login", data={"token": TOKEN}).status_code == 404


def test_bearer(make_app):
    tc, _, _ = make(make_app)
    r = tc.get("/admin")
    assert r.status_code == 401 and '<form class="login"' in r.text, "no credentials: the login form"
    r = tc.get("/admin", headers={"Authorization": "Bearer wrong"})
    assert r.status_code == 401 and "login" not in r.text
    assert tc.get("/admin/export.csv").status_code == 401
    r = tc.get("/admin", headers={"Authorization": f"Bearer {TOKEN}"})
    assert r.status_code == 200 and "Project Alpha · sessões" in r.text
    assert "default-src 'none'" in r.headers["Content-Security-Policy"] and r.headers["Cache-Control"] == "no-store"
    assert "<script src" not in r.text and "http://" not in r.text and "https://" not in r.text, "no external scripts or CDNs"


def test_cookie_login_flow(make_app):
    tc, _, _ = make(make_app)
    r = tc.post("/admin/login", data={"token": "wrong"}, follow_redirects=False)
    assert r.status_code == 401 and "Token incorreto" in r.text and "set-cookie" not in r.headers
    r = tc.post("/admin/login", data={"token": TOKEN}, follow_redirects=False)
    assert r.status_code == 303 and r.headers["location"] == "/admin"
    sc = r.headers["set-cookie"]
    for flag in ("HttpOnly", "Secure", "SameSite=strict", "Path=/admin"):
        assert flag.lower() in sc.lower(), flag
    assert TOKEN not in sc and TOKEN not in r.headers["location"], "the token is never in the cookie or a URL"
    assert tc.get("/admin").status_code == 200, "the cookie logs in"
    assert tc.get("/admin/export.csv").status_code == 200
    tc.post("/admin/logout", follow_redirects=False)
    assert tc.get("/admin").status_code == 401


def test_tampered_or_expired_cookie(make_app):
    tc, _, _ = make(make_app)
    tc.cookies.set(admin.COOKIE, "9999999999." + "0" * 64, domain="testserver", path="/admin")
    assert tc.get("/admin").status_code == 401
    tc.cookies.clear()
    tc.cookies.set(admin.COOKIE, "1." + "0" * 64, domain="testserver", path="/admin")
    assert tc.get("/admin").status_code == 401


def test_throttle(make_app):
    tc, _, _ = make(make_app)
    for _ in range(5):
        assert tc.post("/admin/login", data={"token": "nope"}).status_code == 401
    assert tc.post("/admin/login", data={"token": TOKEN}).status_code == 429, "blocked even with the right token"
    assert tc.get("/admin", headers={"Authorization": f"Bearer {TOKEN}"}).status_code == 429
    t = admin.Throttle(per_ip=2, overall=3, window_s=10)
    t.fail("a", now=0)
    t.fail("a", now=1)
    assert t.blocked("a", now=2) and not t.blocked("b", now=2)
    t.fail("b", now=3)
    assert t.blocked("c", now=4), "global cap"
    assert not t.blocked("a", now=20), "the window passes"


def seeded(make_app):
    tc, fake, app = make(make_app)
    ids = []
    for i in range(3):
        r = report()
        if i == 2:
            r["hardware"]["gpu"]["name"] = "<script>alert(1)</script> GPU"
            r["hardware"]["gpu"]["vram_gb"] = 16
            r["session"]["exit_reason"] = "gpu_hung"
            r["session"]["device_removed_code"] = "0x887a0006"
        ids.append(post_session(tc, r).json()["id"])
    tc.post("/admin/login", data={"token": TOKEN})
    return tc, app, ids


def test_dashboard_renders_and_escapes(make_app):
    tc, _, ids = seeded(make_app)
    r = tc.get("/admin")
    assert r.status_code == 200
    assert "<script>alert(1)</script>" not in r.text and "&lt;script&gt;alert(1)&lt;/script&gt;" in r.text
    assert 'class="tag">mais estável' not in r.text, "no combo reaches the minimum yet"
    assert "0x887A0006" in r.text and "<svg" in r.text
    assert f"/admin/sessions/{ids[0]}" in r.text
    assert tc.get("/admin", params={"vram": "16"}).text.count("/admin/sessions/") == 1, "filters apply"
    assert tc.get("/admin", params={"vram": "'; DROP TABLE sessions;--"}).status_code == 200, "unknown filter values are ignored"


def test_pcs_page_compares_pcs_with_the_same_card(make_app):
    tc, _, _ = make(make_app)
    fast, slow = report(), report()
    fast["install_id"] = "11111111-1111-4111-8111-111111111111"
    slow["install_id"] = "22222222-2222-4222-8222-222222222222"
    fast["session"]["avg_fps"], slow["session"]["avg_fps"] = 27.0, 19.0
    slow["hardware"]["ram_gb"] = 31.9
    slow["settings"]["mip_drop"] = "auto"
    for r in (fast, slow):
        post_session(tc, r)
    tc.post("/admin/login", data={"token": TOKEN})
    gpu = fast["hardware"]["gpu"]["name"]
    assert "comparar PCs" in tc.get("/admin").text
    page = tc.get("/admin/pcs", params={"gpu": gpu})
    assert page.status_code == 200
    assert page.text.count("<tr") == 3, "a header and the two PCs"
    assert "tr class=best" in page.text, "the faster PC is the reference"
    assert page.text.count('class="diff"') >= 2, "RAM and texture setting differ"
    assert "27.0" in page.text and "19.0" in page.text


def test_fps_is_read_from_the_log_when_the_report_has_none(make_app):
    tc, _, _ = make(make_app)
    r = report()
    r["session"]["avg_fps"] = None
    r["log"]["lines"] = [
        "INFO victory_gpu::host: 24.0 fps, 41.7 ms/frame (0.2 preparing)",
        "INFO victory_gpu::host: 30.0 fps, 33.3 ms/frame (1.0 preparing)",
        "INFO victory_gpu::frame_times: frame times: 30 frames, median 33.3 ms, p95 40.0, p99 50.0, longest 50.0; 0 over 50 ms",
    ]
    sid = post_session(tc, r).json()["id"]
    tc.post("/admin/login", data={"token": TOKEN})
    page = tc.get(f"/admin/sessions/{sid}").text
    assert "27.0" in page and "fps_from_log" in page
    got = S.fps_from_log(r["log"]["lines"])
    assert got == {"avg_fps": 27.0, "min_fps": 24.0, "max_fps": 30.0, "p1_low_fps": 20.0}
    assert S.fps_from_log(["no fps here"])["avg_fps"] is None


def test_best_combo_is_highlighted(make_app):
    tc, _, _ = make(make_app, admin_min_combo=2)
    for _ in range(2):
        post_session(tc, report())
    tc.post("/admin/login", data={"token": TOKEN})
    assert 'class="best"' in tc.get("/admin").text


def test_session_page_and_log_download(make_app):
    tc, _, ids = seeded(make_app)
    r = tc.get(f"/admin/sessions/{ids[0]}")
    assert r.status_code == 200 and "window closed" in r.text and "baixar .txt" in r.text
    r = tc.get(f"/admin/sessions/{ids[0]}/log.txt")
    assert r.status_code == 200 and r.text == "\n".join(report()["log"]["lines"])
    assert "attachment" in r.headers["Content-Disposition"]
    assert tc.get("/admin/sessions/zzz").status_code == 404
    assert tc.get("/admin/sessions/0123456789abcdef/log.txt").status_code == 404


def test_csv_export(make_app):
    tc, _, ids = seeded(make_app)
    r = tc.get("/admin/export.csv")
    assert r.status_code == 200 and r.headers["content-type"].startswith("text/csv")
    rows = list(csv.DictReader(io.StringIO(r.text.lstrip("﻿"))))
    assert len(rows) == 3 and {x["id"] for x in rows} == set(ids)
    assert "install_hash" not in rows[0] and len(rows[0]["install"]) == 16
    assert not any("log" == k or "lines" == k for k in rows[0]), "no logs in the CSV"
    assert rows[0]["created_at"].endswith("Z")
    only16 = list(csv.DictReader(io.StringIO(tc.get("/admin/export.csv", params={"vram": "16"}).text.lstrip("﻿"))))
    assert len(only16) == 1 and only16[0]["exit_reason"] == "gpu_hung"
    assert admin.csv_safe("=HYPERLINK(1)") == "'=HYPERLINK(1)" and admin.csv_safe("-12.5") == "-12.5"
