#!/usr/bin/env python3
"""Optional PDF geometry preflight. Manual page-by-page visual QA is still required."""

from __future__ import annotations

import argparse
import sys
from pathlib import Path


def audit(path: Path) -> dict:
    try:
        import fitz
    except ImportError as e:
        raise RuntimeError("PyMuPDF required for geometry QA; render and inspect pages manually") from e
    doc = fitz.open(path)
    problems = []
    small = []
    page_counts = []
    for i, page in enumerate(doc):
        rect = page.rect
        words = page.get_text("words")
        page_counts.append(len(words))
        for word in words:
            x0, y0, x1, y1, text, *_ = word
            if x0 < -1 or y0 < -1 or x1 > rect.width + 1 or y1 > rect.height + 1:
                problems.append(f"page {i + 1}: outside-page text {text!r}")
        for block in page.get_text("dict").get("blocks", []):
            if "lines" not in block:
                continue
            for line in block["lines"]:
                for span in line.get("spans", []):
                    if span.get("text", "").strip() and span.get("size", 99) < 7.4:
                        small.append(f"page {i + 1}: tiny {span['size']:.1f}pt {span['text'][:22]!r}")
    return {"pages": len(doc), "word_counts": page_counts, "out_of_bounds": problems, "tiny_text": small}


def main() -> int:
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("pdf", type=Path)
    a = p.parse_args()
    try:
        result = audit(a.pdf)
    except (RuntimeError, OSError) as e:
        print("NOT CHECKED:", e, file=sys.stderr)
        return 2
    print("Pages:", result["pages"], "words per page:", result["word_counts"])
    for label in ("out_of_bounds", "tiny_text"):
        for x in result[label][:20]:
            print("WARNING:", label, x)
    if result["out_of_bounds"]:
        return 1
    print("PASS: no text outside PDF page bounds; still inspect all rendered pages")
    return 0


if __name__ == "__main__":
    sys.exit(main())
