#!/usr/bin/env python3
"""Offline documentation checks for a consumer-owned manifest.

The checker never executes renderer instructions. A separate isolated build
produces replay outputs, whose bytes can be compared with committed exports.
"""

from __future__ import annotations

import argparse
import datetime as dt
import hashlib
import json
import re
import sys
from pathlib import Path, PurePosixPath
from urllib.parse import unquote, urlsplit
from xml.etree import ElementTree as ET

CAP_ROOT = Path(__file__).resolve().parents[1]
TOKENS = CAP_ROOT / "docs/design-system/tokens.json"
ROLES = (
    "complete",
    "in_flight",
    "planned",
    "blocked",
    "denied",
    "candidate",
    "isolated",
    "unknown",
)
FIELDS = ("status", "qualification", "as of", "scope", "tracking")
HEX_DIGEST = re.compile(r"[0-9a-f]{64}\Z")
HEX_COLOR = re.compile(r"#[0-9a-fA-F]{6}\Z")
SVG_NS = "http://www.w3.org/2000/svg"
SVG_PREFIX = "{" + SVG_NS + "}"
MAX_SVG_BYTES = 8 * 1024 * 1024
SVG_COMMON = {
    "id",
    "class",
    "fill",
    "stroke",
    "stroke-width",
    "stroke-dasharray",
    "stroke-linecap",
    "stroke-linejoin",
    "transform",
    "font-family",
    "font-size",
    "font-weight",
    "text-anchor",
    "opacity",
    "fill-opacity",
    "stroke-opacity",
    "dominant-baseline",
}
SVG_ELEMENTS = {
    "svg": {"width", "height", "viewBox", "role", "aria-labelledby"},
    "g": set(),
    "title": set(),
    "desc": set(),
    "text": {"x", "y", "dx", "dy"},
    "tspan": {"x", "y", "dx", "dy"},
    "path": {"d"},
    "polygon": {"points"},
    "polyline": {"points"},
    "ellipse": {"cx", "cy", "rx", "ry"},
    "circle": {"cx", "cy", "r"},
    "rect": {"x", "y", "width", "height", "rx", "ry"},
    "line": {"x1", "y1", "x2", "y2"},
}
FENCE = re.compile(r" {0,3}(" + chr(96) + r"{3,}|~{3,})(.*)$")
QUOTE = re.compile(r" {0,3}> ?")
LIST_ITEM = re.compile(r"( {0,3}(?:[-*+]|(\d{1,9})[.)]))( +|$)")
RULE = re.compile(r" {0,3}([-*_])(?: *\1){2,} *$")
# An escaped character, or a backtick run with its matching closing run if there is one.
CODE_SPAN = re.compile(
    rf"\\.|({chr(96)}+)(?!{chr(96)})(?:.+?(?<!{chr(96)})\1(?!{chr(96)}))?", re.DOTALL
)
HEADING_MARKUP = re.compile(CODE_SPAN.pattern + r"|<[^>]+>", re.DOTALL)
BLOCK_START = re.compile(r"\s*(?:#{1,6}\s|[-*+]\s|\d+[.)]\s|>|\|)")
LINK_TARGET = re.compile(r"\(\s*(?:<([^>\n]+)>|([^\s)\n]+))")
REFERENCE_DEF = re.compile(r"(?m)^\s{0,3}\[([^\]\n]+)\]:\s*(?:<([^>\n]+)>|([^\s\n]+))")
REFERENCE_USE = re.compile(r"(?<!\\)\[([^\]\n]+)\]\[([^\]\n]*)\]")
HEADING = re.compile(r"^\s{0,3}#{1,6}\s+(.+?)\s*#*\s*$")
EXPLICIT_ANCHOR = re.compile(
    r"""<a\b[^>]*\b(?:id|name)\s*=\s*["']([^"']+)["']""", re.IGNORECASE
)


class ValidationError(ValueError):
    """A publication check failed."""


def require(condition: object, message: str) -> None:
    if not condition:
        raise ValidationError(message)


def nonempty(value: object, label: str) -> str:
    require(
        isinstance(value, str) and bool(value.strip()),
        f"{label}: nonempty string required",
    )
    return value


def sequence(value: object, label: str, *, required: bool = False) -> list:
    require(isinstance(value, list), f"{label}: list required")
    require(not required or bool(value), f"{label}: nonempty list required")
    return value


def mapping(value: object, label: str) -> dict:
    require(isinstance(value, dict), f"{label}: object required")
    return value


def canonical_path(value: object) -> str:
    s = nonempty(value, "path")
    parts = s.split("/")
    require(
        not s.startswith("/")
        and "\\" not in s
        and all(p not in ("", ".", "..") for p in parts),
        f"noncanonical repository-relative path: {s!r}",
    )
    require(
        not any(ord(ch) < 32 or ord(ch) == 127 for ch in s),
        f"control character in path: {s!r}",
    )
    return s


def local_file(root: Path, value: object) -> Path:
    relative = canonical_path(value)
    path = root / relative
    resolved = path.resolve(strict=True)
    require(resolved.is_relative_to(root), f"path escapes repository root: {relative}")
    # Symlink aliases make source/export provenance ambiguous, even inside root.
    require(path == resolved, f"symlink or path alias is unsupported: {relative}")
    require(path.is_file(), f"not a regular file: {relative}")
    return path


def glob_files(root: Path, patterns: object, label: str) -> set[str]:
    result = set()
    for raw in sequence(patterns, label):
        pattern = canonical_path(raw)
        matches = {
            p.relative_to(root).as_posix() for p in root.glob(pattern) if p.is_file()
        }
        require(bool(matches), f"{label}: pattern matches no files: {pattern}")
        for path in matches:
            local_file(root, path)
        result.update(matches)
    return result


def digest(path: Path) -> str:
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def check_digest(root: Path, item: dict, label: str) -> tuple[str, Path]:
    path = canonical_path(item.get("path"))
    claimed = item.get("sha256")
    require(
        isinstance(claimed, str) and HEX_DIGEST.fullmatch(claimed),
        f"{label}: invalid sha256: {path}",
    )
    actual = local_file(root, path)
    require(digest(actual) == claimed, f"{label}: stale sha256: {path}")
    return path, actual


def check_date(value: object, label: str) -> None:
    date = nonempty(value, label)
    require(re.fullmatch(r"\d{4}-\d{2}-\d{2}", date), f"{label}: ISO date required")
    try:
        dt.date.fromisoformat(date)
    except ValueError as exc:
        raise ValidationError(f"{label}: invalid date {date!r}") from exc


def rgb(color: str) -> tuple[float, float, float]:
    require(
        isinstance(color, str) and HEX_COLOR.fullmatch(color),
        f"invalid color {color!r}",
    )
    parts = [int(color[i : i + 2], 16) / 255 for i in (1, 3, 5)]
    return tuple(
        x / 12.92 if x <= 0.04045 else ((x + 0.055) / 1.055) ** 2.4 for x in parts
    )


def contrast(a: str, b: str) -> float:
    def luminance(c: str) -> float:
        r, g, blue = rgb(c)
        return 0.2126 * r + 0.7152 * g + 0.0722 * blue

    left, right = sorted((luminance(a), luminance(b)), reverse=True)
    return (left + 0.05) / (right + 0.05)


def check_tokens(path: Path = TOKENS) -> None:
    tokens = json.loads(path.read_text(encoding="utf-8"))
    require(tokens.get("$schema") == "cap-docs-colors/v1", "unexpected token schema")
    require(
        tokens.get("minimum_contrast") == {"text": 4.5, "boundary": 3.0},
        "contrast thresholds changed",
    )
    themes = tokens["themes"]
    require(set(themes) == {"light", "dark"}, "light and dark themes required")
    for name, colors in themes.items():
        require(
            contrast(colors["text"], colors["canvas"]) >= 4.5,
            f"{name}: canvas text contrast",
        )
        require(
            contrast(colors["line"], colors["canvas"]) >= 3,
            f"{name}: canvas boundary contrast",
        )
        for role in ROLES:
            fields = colors[role]
            require(
                contrast(fields["text"], fields["background"]) >= 4.5,
                f"{name}/{role}: text contrast",
            )
            require(
                contrast(fields["border"], fields["background"]) >= 3,
                f"{name}/{role}: boundary contrast",
            )


class SVGTreeBuilder(ET.TreeBuilder):
    def pi(self, target: str, text: str) -> None:
        raise ValidationError(f"SVG processing instruction rejected: {target}")

    def start_ns(self, prefix: str, uri: str) -> None:
        require(
            uri in {SVG_NS, "http://www.w3.org/1999/xlink"},
            f"unsupported SVG namespace: {uri}",
        )


def check_svg(path: Path) -> None:
    require(path.stat().st_size <= MAX_SVG_BYTES, f"SVG exceeds size bound: {path}")
    text = path.read_text(encoding="utf-8")
    require(
        not re.search(r"<!\s*(?:DOCTYPE|ENTITY)\b", text, re.IGNORECASE),
        "SVG DTD/entities are unsupported",
    )
    try:
        root = ET.fromstring(text, parser=ET.XMLParser(target=SVGTreeBuilder()))
    except ET.ParseError as exc:
        raise ValidationError(f"malformed SVG: {exc}") from exc
    require(root.tag == SVG_PREFIX + "svg", "not an SVG document")
    ids = {}
    for node in root.iter():
        tag = node.tag.removeprefix(SVG_PREFIX)
        require(
            node.tag == SVG_PREFIX + tag and tag in SVG_ELEMENTS,
            f"unsupported SVG element: {node.tag}",
        )
        for name, value in node.attrib.items():
            require(
                name in SVG_COMMON | SVG_ELEMENTS[tag],
                f"unsupported SVG attribute: {name}",
            )
            if name in {"fill", "stroke"}:
                require(
                    HEX_COLOR.fullmatch(value) or value in {"none", "transparent"},
                    f"unsafe or unsupported SVG paint: {value}",
                )
            if name == "font-size":
                match = re.fullmatch(r"(\d+(?:\.\d+)?)(px|pt)?", value)
                require(
                    match and float(match[1]) >= 12,
                    f"unsupported or tiny SVG font: {value}",
                )
        if "id" in node.attrib:
            ident = node.attrib["id"]
            require(ident and ident not in ids, f"empty or duplicate SVG id: {ident!r}")
            ids[ident] = node
    require(root.get("role") == "img", "SVG image role required")
    labels = root.get("aria-labelledby", "").split()
    require(
        len(labels) == 2 and len(set(labels)) == 2,
        "SVG title and description references required",
    )
    for ident, tag in zip(labels, ("title", "desc"), strict=True):
        node = ids.get(ident)
        require(
            node is not None
            and node.tag == SVG_PREFIX + tag
            and "".join(node.itertext()).strip(),
            f"SVG missing accessible {tag}: {ident}",
        )


class CodeBlocks:
    """Follow quotes, list items and fenced code line by line, as CommonMark does.

    A fenced block ends at its closing fence, or together with the quote or list
    item that holds it.
    """

    def __init__(self) -> None:
        # A quote is 0. A list item is the number of columns that indent its content.
        self.containers: list[int] = []
        self.marker = ""
        self.paragraph = False
        self.indented = False  # The last line was indented code.
        self.rest = ""  # The last line without its quote and list markers.

    def code(self, line: str) -> bool:
        """Report whether this line is a fence or lies between two fences."""
        rest = line.expandtabs(4)
        matched = 0
        for width in self.containers:
            if width == 0:
                quote = QUOTE.match(rest)
                if not quote:
                    break
                rest = rest[quote.end() :]
            elif not rest.strip():
                rest = ""
            elif rest[:width].strip():
                break
            else:
                rest = rest[width:]
            matched += 1
        self.rest = rest
        if self.marker:
            if matched == len(self.containers):
                closing = FENCE.match(rest)
                if (
                    closing
                    and closing[1][0] == self.marker[0]
                    and len(closing[1]) >= len(self.marker)
                    and not closing[2].strip()
                ):
                    self.marker = ""
                return True
            self.marker = ""  # The quote or list item ended, and the block with it.
        return self._open(rest, matched)

    def _open(self, rest: str, matched: int) -> bool:
        opened = []
        paragraph = self.paragraph
        while True:
            item = None if RULE.match(rest) else LIST_ITEM.match(rest)
            if quote := QUOTE.match(rest):
                opened.append(0)
                rest = rest[quote.end() :]
            elif item and not (
                # Text goes on if the item is empty or does not start at one.
                paragraph
                and matched == len(self.containers)
                and (item.end() == len(rest) or item[2] not in (None, "1"))
            ):
                spaces = len(item[3]) if item.end() < len(rest) else 1
                width = len(item[1]) + (spaces if 1 <= spaces <= 4 else 1)
                opened.append(width)
                rest = rest[width:]
            else:
                break
            paragraph = False
        self.rest = rest
        fence = FENCE.match(rest)
        # A one-line backtick span is not a fence.
        if fence and fence[1][0] == chr(96) and chr(96) in fence[2]:
            fence = None
        block = bool(fence or HEADING.match(rest) or RULE.match(rest))
        if opened or block or not rest.strip() or not self.paragraph:
            # Otherwise the line continues a paragraph, also without its markers.
            self.containers = self.containers[:matched] + opened
        if fence:
            self.marker = fence[1]
        self.indented = rest.startswith("    ") and not (self.paragraph and not opened)
        self.paragraph = bool(rest.strip()) and not block and not self.indented
        return bool(fence)


def text_lines(text: str) -> list[str]:
    """Split at line ends only. Form feeds and U+2028 are ordinary characters."""
    return text.replace("\r\n", "\n").replace("\r", "\n").split("\n")


def without_code_spans(text: str) -> str:
    """Remove inline code per paragraph and keep every line boundary.

    A span can wrap over lines, but it ends with its paragraph or list item.
    """

    def blank(match: re.Match) -> str:
        span = match[0]
        if span[0] != chr(96) or span == match[1]:
            return span  # An escape, or a run without a closing run.
        return "\n" * span.count("\n")

    result = []
    block = []
    blocks = CodeBlocks()

    def flush() -> None:
        if block:
            result.append(CODE_SPAN.sub(blank, "\n".join(block)))
            block.clear()

    for line in text.split("\n"):
        if blocks.code(line) or blocks.indented:
            flush()
            result.append(line)
            continue
        if not line.strip() or BLOCK_START.match(line):
            flush()
        block.append(line)
        if not line.strip() or HEADING.match(line):
            flush()
    flush()
    return "\n".join(result)


def opens_comment(lines: list[str], number: int, position: int) -> bool:
    line = lines[number]
    if "-->" in line[position + 4 :]:
        return True
    indent = len(line) - len(line.lstrip())
    if position == indent:
        # An indented one can belong to a list item, so it needs an end somewhere.
        return indent < 4 or any("-->" in later for later in lines[number + 1 :])
    for later in lines[number + 1 :]:
        if not later.strip():
            return False
        if "-->" in later:
            return True
    return False


def without_comments(text: str) -> str:
    """Blank HTML comments outside code and keep every line boundary.

    An unclosed comment at the start of a line hides the rest of the document, as
    it does on GitHub. Elsewhere it is text unless it closes in its paragraph.
    """
    blocks = CodeBlocks()
    commented = False
    result = []
    lines = text_lines(text)
    for number, line in enumerate(lines):
        if not commented and blocks.code(line):
            result.append(line)
            continue
        kept = []
        position = 0
        while position < len(line):
            if commented:
                end = line.find("-->", position)
                if end < 0:
                    break
                commented = False
                position = end + 3
            elif line.startswith(("<!-->", "<!--->"), position):
                position = line.index(">", position) + 1
            elif line.startswith("<!--", position):
                if not opens_comment(lines, number, position):
                    kept.append("<!--")
                    position += 4
                    continue
                commented = True
                position += 4
            elif line[position] == "\\":
                kept.append(line[position : position + 2])
                position += 2
            elif line[position] == chr(96):
                run = re.match(chr(96) + "+", line[position:])[0]
                span = re.match(
                    re.escape(run)
                    + rf"(?!{chr(96)}).*?(?<!{chr(96)}){run}(?!{chr(96)})",
                    line[position:],
                )
                code = span[0] if span else run
                kept.append(code)
                position += len(code)
            else:
                kept.append(line[position])
                position += 1
        result.append("".join(kept))
    return "\n".join(result)


def inline_links(text: str) -> list[str]:
    """Return targets of inline links, including nested images and wrapped text."""
    links = []
    for block in re.split(r"\n[ \t]*\n", text):
        opened = 0
        position = 0
        while position < len(block):
            char = block[position]
            if char == "\\":
                position += 2
                continue
            if char == "[":
                opened += 1
            elif char == "]" and opened:
                opened -= 1
                target = LINK_TARGET.match(block, position + 1)
                if target:
                    links.append(target[1] or target[2])
            position += 1
    return links


def visible_markdown(text: str, *, strip_inline_code: bool = True) -> str:
    """Remove fenced and inline code, not ordinary headings or prose."""
    blocks = CodeBlocks()
    text = without_comments(text)
    # Find the code blocks first. Without its inline code a line can look different.
    lines = text.split("\n")
    hidden = [blocks.code(line) for line in lines]
    if strip_inline_code:
        lines = without_code_spans(text).split("\n")
    result = ["" if code else line for line, code in zip(lines, hidden, strict=True)]
    return "\n".join(result)


def heading_code(match: re.Match) -> str:
    """Drop tags outside code. GitHub keeps a tag inside code as heading text."""
    return "" if match[0][0] == "<" else match[0].strip(chr(96))


def markdown_anchors(raw: str) -> set[str]:
    # Unlike link scanning, keep heading text inside inline code; remove only
    # the delimiter characters before generating a GitHub-style slug.
    blocks = CodeBlocks()
    result = set()
    seen = {}
    raw = without_comments(raw)
    # Both views need the same number of lines, also when the last one becomes empty.
    lines = raw.split("\n")
    # A tag inside inline code is text. Headings keep their code text for the slug.
    outside_code = without_code_spans(raw).split("\n")
    for index, line in enumerate(lines):
        if blocks.code(line):
            continue
        result.update(EXPLICIT_ANCHOR.findall(outside_code[index]))
        # GitHub also gives an anchor to a heading in a list item or quote.
        heading = HEADING.match(blocks.rest)
        name = heading[1] if heading else ""
        if (
            not name
            and line.strip()
            and index + 1 < len(lines)
            and re.fullmatch(r"\s*(?:=+|-+)\s*", lines[index + 1])
            and not line.lstrip().startswith(("-", "*", "+", ">", "|"))
        ):
            name = line.strip()
        if not name:
            continue
        name = re.sub(r"\[([^\]]+)\]\([^)]+\)", r"\1", name)
        name = HEADING_MARKUP.sub(heading_code, name).lower()
        slug = re.sub(r"[^\w\s-]", "", name).strip().replace(" ", "-")
        if slug:
            occurrence = seen.get(slug, 0)
            candidate = slug if occurrence == 0 else f"{slug}-{occurrence}"
            while candidate in result:
                occurrence += 1
                candidate = f"{slug}-{occurrence}"
            seen[slug] = occurrence + 1
            result.add(candidate)
    return result


def markdown_targets(text: str) -> tuple[list[str], list[str]]:
    """Return all checked targets and the targets actually used in visible links."""
    content = visible_markdown(text)
    definitions = {}
    for match in REFERENCE_DEF.finditer(content):
        definitions[match[1].casefold()] = match[2] or match[3]
    content = REFERENCE_DEF.sub("", content)
    links = inline_links(content)
    for match in REFERENCE_USE.finditer(content):
        label = (match[2] or match[1]).casefold()
        require(label in definitions, f"missing Markdown reference definition: {label}")
        links.append(definitions[label])
    return links + list(definitions.values()), links


def reference_target(root: Path, owner: str, target: str) -> str | None:
    """Resolve a relative local target; external links are never contacted."""
    try:
        value = urlsplit(target)
    except ValueError as exc:
        raise ValidationError(f"{owner}: invalid link {target!r}: {exc}") from exc
    if value.scheme:
        require(
            value.scheme in {"https", "http", "mailto", "tel"},
            f"{owner}: unsupported link scheme {value.scheme}",
        )
        return None
    require(not value.netloc, f"{owner}: protocol-relative link is unsupported")
    require(not value.query, f"{owner}: local query strings are unsupported")
    part = unquote(value.path)
    require(
        not part.startswith("/")
        and "\\" not in part
        and not any(ord(c) < 32 for c in part),
        f"{owner}: invalid relative link {target!r}",
    )
    base = root / owner
    path = (base.parent / part).resolve() if part else base.resolve()
    require(path.is_relative_to(root), f"{owner}: link escapes repository: {target}")
    require(path.exists(), f"{owner}: broken local link: {target}")
    frag = unquote(value.fragment)
    if frag and path.suffix.lower() in {".md", ".markdown"} and path.is_file():
        text = path.read_text(encoding="utf-8")
        line = re.fullmatch(r"L(\d+)(?:-L(\d+))?", frag)
        if line:
            first = int(line[1])
            last = int(line[2] or first)
            require(
                1 <= first <= last <= len(text.splitlines()),
                f"{owner}: invalid line anchor: {target}",
            )
        else:
            require(
                frag in markdown_anchors(text),
                f"{owner}: missing heading anchor: {target}",
            )
    return path.relative_to(root).as_posix()


def check_documents(root: Path, manifest: dict) -> int:
    docs = glob_files(root, manifest.get("document_globs"), "document_globs")
    metadata = glob_files(root, manifest.get("metadata_globs"), "metadata_globs")
    indexed = glob_files(root, manifest.get("index_globs"), "index_globs")
    require(
        metadata <= docs and indexed <= docs,
        "metadata/index scope outside document scope",
    )
    indexes = {canonical_path(p) for p in sequence(manifest.get("indexes"), "indexes")}
    require(indexes <= docs, "index path outside document scope")
    require(not indexed or indexes, "indexed docs require at least one index")
    index_targets = set()
    for path in sorted(docs):
        require(
            PurePosixPath(path).suffix.lower() in {".md", ".markdown"},
            f"document must be Markdown: {path}",
        )
        content = local_file(root, path).read_text(encoding="utf-8")
        checked, used = markdown_targets(content)
        for target in checked:
            reference_target(root, path, target)
        if path in indexes:
            for target in used:
                resolved = reference_target(root, path, target)
                if resolved:
                    index_targets.add(resolved)
        if path in metadata:
            # Metadata must be a nonempty visible line, not a fenced example.
            visible = visible_markdown(content, strip_inline_code=False)
            for field in FIELDS:
                # Horizontal-space separators only; bold markers must be paired.
                pattern = (
                    r"(?im)^[ \t]*(?:[-*][ \t]+)?"
                    + r"(?:\*\*"
                    + re.escape(field)
                    + r":\*\*|"
                    + re.escape(field)
                    + r":)[ \t]*(?P<value>[^\r\n]*)$"
                )
                values = [m["value"].strip() for m in re.finditer(pattern, visible)]
                require(
                    any(value and value.strip("*_ \t" + chr(96)) for value in values),
                    f"{path}: missing metadata {field}",
                )
    missing = (indexed - indexes) - index_targets
    require(
        not missing, f"documents not linked from configured index: {sorted(missing)}"
    )
    return len(docs)


def check_figures(
    root: Path, manifest: dict, replay: Path | None, manual_required: bool
) -> int:
    scope = glob_files(root, manifest.get("figure_globs"), "figure_globs")
    ids, sources_seen, outputs_seen = set(), set(), set()
    figures = sequence(manifest.get("figures"), "figures")
    for obj in figures:
        item = mapping(obj, "figure")
        ident = nonempty(item.get("id"), "figure.id")
        require(ident not in ids, f"duplicate figure id: {ident}")
        ids.add(ident)
        for field in (
            "model",
            "level",
            "question",
            "description",
            "legend",
            "authority",
            "qualification",
        ):
            nonempty(item.get(field), f"{ident}.{field}")
        require(
            item["question"].strip().endswith("?"), f"{ident}: reader question required"
        )
        check_date(item.get("as_of"), f"{ident}.as_of")
        for ref in sequence(
            item.get("references"), f"{ident}.references", required=True
        ):
            reference_target(root, "manifest-reference", nonempty(ref, "reference"))
        entry_sources = set()
        for source in sequence(item.get("sources"), f"{ident}.sources", required=True):
            p, _ = check_digest(root, mapping(source, "source"), ident)
            require(p not in entry_sources, f"{ident}: duplicate source {p}")
            entry_sources.add(p)
            if p.lower().endswith((".md", ".markdown")):
                nonempty(source.get("locator"), f"{ident}: embedded source locator")
        sources_seen.update(entry_sources)
        renderer = mapping(item.get("renderer"), f"{ident}.renderer")
        for field in ("name", "version", "environment", "instructions"):
            nonempty(renderer.get(field), f"{ident}.renderer.{field}")
        version = renderer["version"]
        require(
            re.fullmatch(
                r"(?:v?\d+(?:\.\d+)+(?:[-+][\w.-]+)?|[0-9a-f]{40,64})", version
            ),
            f"{ident}: renderer version must be exact",
        )
        environment = renderer["environment"]
        if not re.fullmatch(r"sha256:[0-9a-f]{64}", environment):
            require(
                canonical_path(environment) in entry_sources,
                f"{ident}: renderer lock must be a hashed source",
            )
        formats = set()
        for output in sequence(item.get("outputs"), f"{ident}.outputs", required=True):
            p, file = check_digest(root, mapping(output, "output"), ident)
            require(p not in outputs_seen, f"duplicate figure output: {p}")
            require(p in scope, f"figure output outside configured scope: {p}")
            fmt = output.get("format")
            require(
                fmt in {"svg", "stl", "step", "pdf", "png"}
                and file.suffix.lower() == "." + fmt,
                f"{ident}: invalid output format/path: {p}",
            )
            formats.add(fmt)
            outputs_seen.add(p)
            if fmt == "svg":
                check_svg(file)
            if replay is not None:
                regenerated = local_file(replay, p)
                require(
                    regenerated != file,
                    f"replay must be independent of checked-in output: {p}",
                )
                # Compare all bytes, not just the expected SHA from the manifest.
                with file.open("rb") as left, regenerated.open("rb") as right:
                    while True:
                        a, b = left.read(1024 * 1024), right.read(1024 * 1024)
                        require(a == b, f"non-reproducible output: {p}")
                        if not a:
                            break
        require("svg" in formats, f"{ident}: accessible SVG preview required")
        qa = mapping(item.get("manual_qa"), f"{ident}.manual_qa")
        status = qa.get("status")
        require(
            status in {"pending", "passed", "failed"},
            f"{ident}: invalid manual QA status",
        )
        require(
            not manual_required or status == "passed", f"{ident}: manual QA not passed"
        )
        if status == "passed":
            nonempty(qa.get("reviewer"), f"{ident}.manual_qa.reviewer")
            check_date(qa.get("date"), f"{ident}.manual_qa.date")
            widths = sequence(qa.get("widths"), f"{ident}.manual_qa.widths")
            require(
                "full" in widths and "800px" in widths,
                f"{ident}: full and 800px visual QA required",
            )
            nonempty(qa.get("notes"), f"{ident}.manual_qa.notes")
    require(not sources_seen & outputs_seen, "source and output paths must be distinct")
    require(
        scope <= sources_seen | outputs_seen,
        f"unmanifested figure paths: {sorted(scope - sources_seen - outputs_seen)}",
    )
    return len(figures)


def verify(
    root: Path,
    manifest_path: Path,
    replay: Path | None = None,
    manual_required: bool = False,
) -> tuple[int, int]:
    root = root.resolve(strict=True)
    require(root.is_dir(), "repository root must be a directory")
    resolved = manifest_path.resolve(strict=True)
    require(resolved.is_relative_to(root), "manifest must be inside repository root")
    manifest = mapping(json.loads(resolved.read_text(encoding="utf-8")), "manifest")
    require(
        manifest.get("schema") == "cap-documentation/v1",
        "unsupported documentation manifest schema",
    )
    if replay is not None:
        replay = replay.resolve(strict=True)
        require(
            replay.is_dir() and replay != root,
            "replay directory must be independent of repository root",
        )
    check_tokens()
    docs = check_documents(root, manifest)
    figures = check_figures(root, manifest, replay, manual_required)
    require(docs or figures, "empty documentation scope is not verification")
    return docs, figures


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, required=True)
    parser.add_argument(
        "--manifest",
        type=Path,
        required=True,
        help="Manifest path relative to --root, or absolute within it",
    )
    parser.add_argument(
        "--replay-dir",
        type=Path,
        help="Independent output mirror for exact byte comparison",
    )
    parser.add_argument(
        "--require-manual-qa",
        action="store_true",
        help="Require declared full/800px manual QA",
    )
    args = parser.parse_args()
    manifest = (
        args.manifest if args.manifest.is_absolute() else args.root / args.manifest
    )
    try:
        docs, figures = verify(
            args.root, manifest, args.replay_dir, args.require_manual_qa
        )
    except (ValidationError, OSError, ValueError, KeyError, TypeError) as exc:
        print(f"documentation verification failed: {exc}", file=sys.stderr)
        return 1
    print(f"OK: {docs} documents, {figures} figure records, shared token contrast")
    print(
        "Replay: exact output bytes compared"
        if args.replay_dir
        else "Replay: not performed (static hashes only)"
    )
    print("Manual QA: declarations checked; independent inspection is not automated")
    return 0


if __name__ == "__main__":
    sys.exit(main())
