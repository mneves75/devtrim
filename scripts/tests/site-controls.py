#!/usr/bin/env python3
"""Prove the slow Chrome check fails for the intended reason on each broken page."""
import runpy
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
measure = runpy.run_path(str(ROOT / "scripts/perf/site.py"))["measure"]


def main(chrome: str) -> int:
    manual = (ROOT / "MANUAL.html").read_bytes()
    # Move visible text after the first frame, while the LCP observer is settling.
    shifted = b"""<!doctype html><p id="moved">Visible text</p>
        <script>new PerformanceObserver((list, observer) => {
          observer.disconnect();
          document.body.style.paddingTop = '100px';
        }).observe({type: 'largest-contentful-paint', buffered: true});</script>"""
    cases = [
        ("missing.html", {}, "document status 404"),
        ("shift.html", {"shift.html": shifted}, "layout shifts"),
    ]
    # Only edit markup. A stale inline hash or any other unrelated error must fail the control.
    for before, after, reason in (
        (b'<a href="#philosophy"', b'<a href="#gone"', "Missing contents link"),
        (b'class="scale-strip"', b'class="missing"', "Missing or unstyled danger scale"),
        (b'<main id="content">', b'<main id="content"><button class="copy-btn">Copy</button>', "Copy feedback"),
    ):
        if manual.count(before) != 1:
            sys.exit(f"site-controls: expected one manual anchor for {reason}")
        cases.append(("MANUAL.html", {"MANUAL.html": manual.replace(before, after)}, reason))

    for page, files, reason in cases:
        result = measure(chrome, [page], files)
        if result.returncode != 2 or reason not in result.stderr:
            sys.exit(f"site-controls: expected {reason!r}, got exit {result.returncode}: {result.stderr[-1000:]}")
        print(f"REFUSED {reason}", flush=True)
    return 0


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit("usage: site-controls.py <chrome>")
    sys.exit(main(sys.argv[1]))
