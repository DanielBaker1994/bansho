from __future__ import annotations

import importlib
import threading

from . import HelperError, method

# ONE bad module/JSON must not kill the worker: import every method group
# through this guard. A failed import becomes an _Unavailable placeholder -
# its methods answer with a clear HelperError while ping and every other
# group keep working.
_MODULES = {
    "confluence_pages": "confluence_pages",
    "config_text": "config_text",
    "jira_boards": "jira_boards",
    "jira_directory": "jira_directory",
    "jira_fields": "jira_fields",
    "jira_search": "jira_search",
    "jira_setup": "jira_setup",
    "jsonmgr": "jsonmgr",
}


class _Unavailable:
    def __init__(self, name, error):
        self._name = name
        self._error = error

    def __getattr__(self, attr):
        raise HelperError("helper module %s is unavailable (%s: %s)" %
                          (self._name, type(self._error).__name__, self._error))


for _mod, _alias in _MODULES.items():
    try:
        globals()[_alias] = importlib.import_module(_mod)
    except Exception as _e:  # noqa: BLE001 - deliberately broad: keep the worker alive
        globals()[_alias] = _Unavailable(_mod, _e)

# Requests run concurrently now; handle allocation must not race.
_HANDLE_LOCK = threading.Lock()


@method("config.line")
def _config_line(params: dict) -> dict:
    return {"line": config_text.config_line(params.get("key") or "", params.get("value") or "")}


@method("config.section_entries")
def _config_section_entries(params: dict) -> dict:
    lines = (params.get("text") or "").split("\n")
    entries = config_text.config_section_entries(lines, params.get("section") or "")
    return {"entries": [{"index": i, "key": k, "value": v} for i, k, v in entries]}


@method("config.setting")
def _config_setting(params: dict) -> dict:
    lines = (params.get("text") or "").split("\n")
    kv = []
    for pair in params.get("kv") or []:
        if isinstance(pair, list) and len(pair) == 2:
            kv.append((pair[0] if isinstance(pair[0], str) else "",
                       pair[1] if isinstance(pair[1], str) else None))
    return {"text": "\n".join(config_text.config_setting(lines, params.get("section") or "", kv))}


@method("config.decode")
def _config_decode(params: dict) -> dict:
    out = []
    for i, raw in enumerate((params.get("text") or "").split("\n")):
        record = {"index": i, "trimmed": raw.strip()}
        header = config_text.config_section_header(raw)
        if header is not None:
            record["header"] = header
        entry = config_text.config_entry(raw)
        if entry is not None:
            record["key"], record["value"] = entry
        out.append(record)
    return {"lines": out}


@method("jira.paths")
def _jira_paths(params: dict) -> dict:
    try:
        import jira_paths
    except Exception as e:
        raise HelperError("jira.paths: %s" % e)
    return {
        "configJson": jira_paths.CONFIG_JSON,
        "teamJson": jira_paths.TEAM_JSON,
        "legacyConfig": jira_paths.LEGACY_CONFIG,
        "cacheDir": jira_paths.CACHE_DIR,
        "outDir": jira_paths.OUT_DIR_DEFAULT,
        "cache": dict(jira_paths.CACHE),
        "tabs": dict(jira_paths.TABS),
        "sideDirs": dict(jira_paths.SIDE_DIRS),
    }


@method("jira.filter_kinds")
def _jira_filter_kinds(params: dict) -> dict:
    return {"kinds": jira_search.filter_kinds(params.get("catalog") or [])}


@method("jira.criteria")
def _jira_criteria(params: dict) -> dict:
    return jira_search.criteria(params)


@method("jira.directory")
def _jira_directory(params: dict) -> dict:
    return jira_directory.load(params.get("path") or "")


@method("jira.options")
def _jira_options(params: dict) -> dict:
    kind = params.get("kind") or ""
    if kind == "value":
        return {"options": jira_directory.value_options(params.get("values") or [])}
    d = jira_directory.load(params.get("path") or "")
    if kind == "project":
        return {"options": jira_directory.project_options(d, params.get("scope") or [])}
    if kind == "user":
        return {"options": jira_directory.user_options(d, params.get("me") is not False)}
    if kind == "status":
        return {"options": jira_directory.status_options(
            d, params.get("words") or {}, params.get("categoryNames") or None)}
    if kind == "label":
        return {"options": jira_directory.label_options(d, params.get("scope"))}
    if kind == "version":
        return {"options": jira_directory.version_options(d, params.get("scope"))}
    raise HelperError("jira.options: unknown kind: %s" % kind)


@method("jira.board_columns")
def _jira_board_columns(params: dict) -> dict:
    return jira_boards.board_columns(params)


@method("jira.columns_parse")
def _jira_columns_parse(params: dict) -> dict:
    return {"columns": jira_fields.parse_columns(params.get("spec") or "")}


@method("jira.columns_serialize")
def _jira_columns_serialize(params: dict) -> dict:
    return {"spec": jira_fields.serialize_columns(params.get("columns") or [],
                                                  params.get("titles") is not False)}


@method("jira.project_keys")
def _jira_project_keys(params: dict) -> dict:
    return jira_setup.project_keys(params.get("raw") or "")


@method("confluence.preview_html")
def _confluence_preview_html(params: dict) -> dict:
    return {"html": confluence_pages.preview_html(params)}


@method("config.tri")
def _config_tri(params: dict) -> dict:
    return {"value": config_text.tri(params.get("text"))}


@method("config.resolve_binary")
def _config_resolve_binary(params: dict) -> dict:
    return {"path": config_text.resolve_binary(params.get("name") or "")}


