#!/usr/bin/env python3
"""Keep only actionable Strix SARIF results for GitHub Code Scanning.

Strix emits non-failing coverage results with ``"level": "none"`` (kind ``pass``,
``notApplicable`` or ``open``) alongside real findings. GitHub Code Scanning
only needs the findings, so this filter drops results whose level is ``none``
while preserving the rest of the SARIF document. It works on any number of
runs in the file.
"""

from __future__ import annotations

import argparse
import json
import sys
import tempfile
from pathlib import Path
from typing import Any


def filter_actionable(document: Any) -> tuple[dict[str, Any], int, int]:
    """Return ``(document, kept, dropped)`` with level ``none`` results removed."""
    if not isinstance(document, dict):
        raise ValueError("SARIF document must be a JSON object")
    runs = document.get("runs")
    if not isinstance(runs, list):
        raise ValueError("SARIF document has no runs[] array")

    kept = 0
    dropped = 0
    for index, run in enumerate(runs):
        if not isinstance(run, dict):
            raise ValueError(f"runs[{index}] must be an object")
        results = run.get("results", [])
        if not isinstance(results, list):
            raise ValueError(f"runs[{index}].results must be an array")
        filtered: list[dict[str, Any]] = []
        for result in results:
            if not isinstance(result, dict):
                raise ValueError(f"runs[{index}].results must contain objects")
            # SARIF's default level is warning, so a missing level is actionable.
            if result.get("level") == "none":
                dropped += 1
            else:
                filtered.append(result)
        kept += len(filtered)
        run["results"] = filtered
    return document, kept, dropped


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Filter a Strix findings.sarif to actionable results (level != none)."
    )
    parser.add_argument("input", type=Path, help="Path to the raw findings.sarif")
    parser.add_argument("output", type=Path, help="Where to write the filtered SARIF")
    args = parser.parse_args(argv)

    try:
        document = json.loads(args.input.read_text(encoding="utf-8"))
        filtered, kept, dropped = filter_actionable(document)
    except (OSError, json.JSONDecodeError, ValueError) as err:
        print(f"filter_strix_sarif: {err}", file=sys.stderr)
        return 1

    args.output.parent.mkdir(parents=True, exist_ok=True)
    payload = json.dumps(filtered, indent=2, ensure_ascii=False) + "\n"
    with tempfile.NamedTemporaryFile(
        mode="w",
        encoding="utf-8",
        dir=args.output.parent,
        prefix=f".{args.output.name}.",
        suffix=".tmp",
        delete=False,
    ) as tmp:
        tmp.write(payload)
        tmp_path = Path(tmp.name)
    tmp_path.replace(args.output)

    print(f"filter_strix_sarif: {kept} actionable result(s), dropped {dropped} level=none result(s)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
