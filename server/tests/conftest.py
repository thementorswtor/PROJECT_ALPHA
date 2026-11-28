"""Test helpers: a fake Anthropic client (no network, no real API calls) and an app per test."""

from __future__ import annotations

import copy
import json
import sys
import uuid
from pathlib import Path
from types import SimpleNamespace

import pytest
from fastapi.testclient import TestClient

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from app.main import Config, create_app  # noqa: E402

HEADERS = {"X-Project-Alpha": "0.1.0-test"}

CATALOG = {
    "switches": [
        {"name": "VICTORY_TEXTURE_POOL", "description": "Pool de texturas", "values": ["0", "1"], "default": "1"},
        {"name": "VICTORY_THIN", "description": "Listas finas"},
        {"name": "VICTORY_ALLOCATOR_TRIM", "description": "Devolve memória ao Windows"},
    ]
}

MODEL_ANSWER = {
    "summary": "Configuração estável para 8 GB / 16 GB.",
    "settings": {
        "console": "series-s",
        "dlss": "performance",
        "framegen": "0",
        "ray_tracing": False,
        "mip_drop": "1",
        "residency": "off",
        "keyboard_mouse": False,
    },
    "reasons": {
        "console": "VRAM 8 GB.",
        "dlss": "Economiza VRAM.",
        "framegen": "Esgota a memória.",
        "ray_tracing": "Esgota a memória.",
        "mip_drop": "Ajuda 8 GB.",
        "residency": "Experimental.",
        "keyboard_mouse": "Mantido.",
    },
    "switches": [{"name": "VICTORY_ALLOCATOR_TRIM", "value": "1", "reason": "Libera RAM."}],
    "warnings": ["Feche o navegador antes de jogar."],
}


def request_body(**over) -> dict:
    body = {
        "install_id": str(uuid.uuid4()),
        "launcher_version": "0.1.0",
        "hardware": {
            "gpu": {"name": "NVIDIA GeForce RTX 4060", "vendor": "NVIDIA", "vram_gb": 8, "rtx_generation": 40, "driver": "581.29"},
            "ram_gb": 15.8,
            "pagefile_gb": 20,
            "cpu": {"name": "Intel(R) Core(TM) i5-14600KF", "cores": 14, "logical": 20, "avx2": True},
            "windows_build": "22631.4460",
            "hags": True,
            "rebar": "ligado",
        },
        "current": {
            "console": "series-s",
            "dlss": "performance",
            "framegen": "0",
            "ray_tracing": False,
            "mip_drop": "1",
            "residency": "off",
            "keyboard_mouse": False,
            "overrides": {"VICTORY_THIN": "1"},
        },
        "history": [
            {"date": "28/11/2026 17:30", "duration_s": 1380, "exit_reason": "closed", "exit_text": "A janela do jogo foi fechada.", "avg_fps": 21.4, "budget_line": "VRAM 7.1/8 GB, shared 2.3 GB"},
            {"date": "2026-11-27T21:02:00Z", "duration_s": 300, "exit_reason": "gpu_hung", "avg_fps": None, "budget_line": ""},
        ],
    }
    for k, v in over.items():
        body[k] = v
    return body


def message(data: dict | str | None = None, stop_reason: str = "end_turn", model: str = "claude-opus-5-5", usage: dict | None = None, iterations=None):
    text = json.dumps(MODEL_ANSWER if data is None else data) if not isinstance(data, str) else data
    u = {"input_tokens": 1000, "output_tokens": 2000, "cache_creation_input_tokens": 0, "cache_read_input_tokens": 3000}
    u.update(usage or {})
    content = [] if stop_reason == "refusal" else [SimpleNamespace(type="thinking", thinking=""), SimpleNamespace(type="text", text=text)]
    return SimpleNamespace(stop_reason=stop_reason, model=model, content=content, usage=SimpleNamespace(**u, iterations=iterations), _request_id="req_test")


class FakeMessages:
    def __init__(self, owner: "FakeClient", surface: str):
        self.owner = owner
        self.surface = surface

    async def create(self, **kwargs):
        self.owner.calls.append((self.surface, copy.deepcopy(kwargs)))
        item = self.owner.replies.pop(0) if self.owner.replies else message()
        if isinstance(item, BaseException):
            raise item
        return item


class FakeClient:
    """Stands in for anthropic.AsyncAnthropic: records every call, answers from `replies`."""

    def __init__(self):
        self.calls: list[tuple[str, dict]] = []
        self.replies: list = []
        self.messages = FakeMessages(self, "messages")
        self.beta = SimpleNamespace(messages=FakeMessages(self, "beta"))


@pytest.fixture
def catalog_file(tmp_path: Path) -> Path:
    p = tmp_path / "switches.json"
    p.write_text(json.dumps(CATALOG), encoding="utf-8")
    return p


@pytest.fixture
def make_app(tmp_path: Path, catalog_file: Path):
    def make(peer: tuple[str, int] = ("testclient", 50000), base_url: str = "http://testserver", **cfg_over):
        cfg = Config(**{"db_path": str(tmp_path / "db.sqlite3"), "sessions_db_path": str(tmp_path / "sessions.sqlite3"), "catalog_path": str(catalog_file), **cfg_over})
        fake = FakeClient()
        app = create_app(cfg, fake)
        return TestClient(app, client=peer, base_url=base_url), fake, app

    return make


@pytest.fixture
def api(make_app):
    tc, fake, app = make_app()
    return tc, fake, app
