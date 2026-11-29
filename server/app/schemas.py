"""Request and response shapes of /v1/recommend, the launcher's values (launcher/src/config.rs,
rules.rs, hw.rs, exitreason.rs) and the input checks: strict types, size limits and no path-like
text (no usernames or folders ever leave the PC)."""

from __future__ import annotations

import re
from typing import Annotated, Literal
from uuid import UUID

from pydantic import AfterValidator, BaseModel, ConfigDict, Field, field_validator

# The launcher's choices (config.rs CONSOLES / DLSS / FRAMEGEN / MIP_DROP).
CONSOLES = ("series-s", "series-x")
DLSS = ("off", "dlaa", "quality", "balanced", "performance")
FRAMEGEN = ("0", "2", "3", "4", "5", "6")
MIP_DROP = ("auto", "0", "1", "2", "3")
# "off" = the launcher's residency_off = true (VICTORY_RESIDENCY_PRIORITY=0, the default);
# "on" = eviction by priority (experimental).
RESIDENCY = ("off", "on")
# exitreason.rs ExitReason.kind
EXIT_KINDS = ("crash", "gpu_hung", "out_of_ram", "gpu_command", "menu_restart", "closed", "suspended", "unknown")

LANGS = ("pt-BR", "en")

SETTING_FIELDS = ("console", "dlss", "framegen", "ray_tracing", "mip_drop", "residency", "keyboard_mouse")
SETTING_ENUMS: dict[str, tuple[str, ...]] = {
    "console": CONSOLES,
    "dlss": DLSS,
    "framegen": FRAMEGEN,
    "mip_drop": MIP_DROP,
    "residency": RESIDENCY,
}
# The Gráficos page's own items (launcher graphics.rs): "" = the game's own value.
ANISOTROPY = ("", "2", "4", "8", "16")
FPS_LIMITS = ("", "40", "60", "120", "none")
# graphics.rs EFFECTS: the optional effects the page can leave out.
EFFECTS = ("ao", "volbeams", "glare", "heathaze", "farshadow", "rtshadow", "waterlight")
SWITCH_NAME = re.compile(r"^VICTORY_[A-Z0-9_]{1,64}$")

# Path-like text: a backslash, a drive (C:\ or C:/), a UNC or file:// link, an environment
# variable (%USERPROFILE%), a home folder (~/) or an absolute path with two or more parts.
_PATHLIKE = re.compile(
    r"\\"
    r"|\b[A-Za-z]:[\\/]"
    r"|file://"
    r"|%[A-Za-z_][A-Za-z0-9_]*%"
    r"|(?:^|[\s\"'=(,;])~[\\/]"
    r"|(?:^|[\s\"'=(,;])/[\w.\-]+/[\w.\-]+"
)
_CONTROL = re.compile(r"[\x00-\x08\x0b-\x1f\x7f]")


def looks_like_path(text: str) -> bool:
    return bool(_PATHLIKE.search(text))


def _clean(text: str) -> str:
    if _CONTROL.search(text):
        raise ValueError("control characters are not allowed")
    if looks_like_path(text):
        raise ValueError("path-like content is not allowed")
    return text


def Text(max_len: int, min_len: int = 0):
    """A string with a length limit that carries no path and no control characters."""
    return Annotated[str, Field(min_length=min_len, max_length=max_len), AfterValidator(_clean)]


class Strict(BaseModel):
    model_config = ConfigDict(extra="forbid", strict=True, frozen=True)


# ---------------------------------------------------------------------------------------------
# Request
# ---------------------------------------------------------------------------------------------


class Gpu(Strict):
    name: Text(128)
    vendor: Text(32)
    vram_gb: float = Field(ge=0, le=512)
    rtx_generation: int = Field(ge=0, le=99)
    driver: Text(32)


class Cpu(Strict):
    name: Text(128)
    cores: int = Field(ge=0, le=1024)
    logical: int = Field(ge=0, le=4096)
    avx2: bool | None = None


class Hardware(Strict):
    gpu: Gpu
    ram_gb: float = Field(ge=0, le=8192)
    pagefile_gb: float = Field(ge=0, le=8192)
    cpu: Cpu
    windows_build: Annotated[str, Field(max_length=32, pattern=r"^[0-9]{0,6}(\.[0-9]{1,6})?$")]
    hags: bool
    # The launcher's hw.rs says ligado / desligado / desconhecido; on / off / unknown too.
    rebar: Literal["on", "off", "unknown", "ligado", "desligado", "desconhecido"]

    @field_validator("rebar")
    @classmethod
    def _rebar(cls, v: str) -> str:
        return {"ligado": "on", "desligado": "off", "desconhecido": "unknown"}.get(v, v)


def _overrides(v: dict[str, str]) -> dict[str, str]:
    for k, val in v.items():
        if not SWITCH_NAME.match(k):
            raise ValueError(f"invalid switch name: {k[:80]!r}")
        if len(val) > 200:
            raise ValueError(f"value of {k} is longer than 200 characters")
        _clean(val)
    return v


class CurrentGraphics(Strict):
    anisotropy: Literal[ANISOTROPY] = ""
    fps_limit: Literal[FPS_LIMITS] = ""
    vsync: bool = False
    effects_off: Annotated[list[Literal[EFFECTS]], Field(max_length=len(EFFECTS))] = []


class Current(Strict):
    console: Literal[CONSOLES]
    dlss: Literal[DLSS]
    framegen: Literal[FRAMEGEN]
    ray_tracing: bool
    mip_drop: Literal[MIP_DROP]
    residency: Literal[RESIDENCY]
    keyboard_mouse: bool
    overrides: Annotated[dict[str, str], Field(max_length=200), AfterValidator(_overrides)] = {}
    # The Gráficos page (launchers from 0.2.5 send it; older ones do not).
    graphics: CurrentGraphics | None = None


class Run(Strict):
    # The launcher's `dd/MM/yyyy HH:mm` or ISO 8601.
    date: Annotated[str, Field(max_length=32, pattern=r"^[0-9][0-9/:.\-T Z+]*$")]
    duration_s: int = Field(ge=0, le=10_000_000)
    exit_reason: Literal[EXIT_KINDS]
    exit_text: Text(200) = ""
    avg_fps: float | None = Field(default=None, ge=0, le=10_000)
    budget_line: Text(300) = ""


class RecommendRequest(Strict):
    install_id: UUID
    launcher_version: Annotated[str, Field(min_length=1, max_length=32, pattern=r"^[0-9A-Za-z.+_\-]+$")]
    hardware: Hardware
    current: Current
    history: Annotated[list[Run], Field(max_length=5)] = []
    # The language of summary / reasons / warnings.
    lang: Literal[LANGS] = "pt-BR"


# ---------------------------------------------------------------------------------------------
# Response
# ---------------------------------------------------------------------------------------------


class Settings(BaseModel):
    console: str
    dlss: str
    framegen: str
    ray_tracing: bool
    mip_drop: str
    residency: str
    keyboard_mouse: bool


class Reasons(BaseModel):
    console: str = ""
    dlss: str = ""
    framegen: str = ""
    ray_tracing: str = ""
    mip_drop: str = ""
    residency: str = ""
    keyboard_mouse: str = ""


class Switch(BaseModel):
    name: str
    value: str
    reason: str


class Graphics(BaseModel):
    anisotropy: str = ""
    fps_limit: str = ""
    vsync: bool = False
    effects_off: list[str] = []
    reason: str = ""


class RecommendResponse(BaseModel):
    summary: str
    settings: Settings
    reasons: Reasons
    switches: list[Switch]
    warnings: list[str]
    # The Gráficos page's items (absent in answers cached before it existed).
    graphics: Graphics | None = None
    model: str
    cached: bool


# ---------------------------------------------------------------------------------------------
# What the model must answer (structured outputs). Only type / properties / required / enum /
# items / additionalProperties: lengths and counts are enforced server-side afterwards.
# ---------------------------------------------------------------------------------------------


def _enum(values: tuple[str, ...]) -> dict:
    return {"type": "string", "enum": list(values)}


OUTPUT_SCHEMA: dict = {
    "type": "object",
    "properties": {
        "summary": {"type": "string"},
        "settings": {
            "type": "object",
            "properties": {
                "console": _enum(CONSOLES),
                "dlss": _enum(DLSS),
                "framegen": _enum(FRAMEGEN),
                "ray_tracing": {"type": "boolean"},
                "mip_drop": _enum(MIP_DROP),
                "residency": _enum(RESIDENCY),
                "keyboard_mouse": {"type": "boolean"},
            },
            "required": list(SETTING_FIELDS),
            "additionalProperties": False,
        },
        "reasons": {
            "type": "object",
            "properties": {k: {"type": "string"} for k in SETTING_FIELDS},
            "required": list(SETTING_FIELDS),
            "additionalProperties": False,
        },
        "switches": {
            "type": "array",
            "items": {
                "type": "object",
                "properties": {"name": {"type": "string"}, "value": {"type": "string"}, "reason": {"type": "string"}},
                "required": ["name", "value", "reason"],
                "additionalProperties": False,
            },
        },
        "warnings": {"type": "array", "items": {"type": "string"}},
        "graphics": {
            "type": "object",
            "properties": {
                "anisotropy": _enum(ANISOTROPY),
                "fps_limit": _enum(FPS_LIMITS),
                "vsync": {"type": "boolean"},
                "effects_off": {"type": "array", "items": _enum(EFFECTS)},
                "reason": {"type": "string"},
            },
            "required": ["anisotropy", "fps_limit", "vsync", "effects_off", "reason"],
            "additionalProperties": False,
        },
    },
    "required": ["summary", "settings", "reasons", "switches", "warnings", "graphics"],
    "additionalProperties": False,
}
