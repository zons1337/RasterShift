"""Generate THIRD_PARTY_NOTICES.md from the locked dependency graph."""

import json
import re
import subprocess
import sys
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TARGET = "x86_64-pc-windows-msvc"
LICENSE_FILE = re.compile(r"^(licen[cs]e|copying|copyright|notice|unlicense|patents)", re.I)
PREFERENCE = ["MIT", "BSD-3-Clause", "BSD-2-Clause", "Zlib", "ISC", "Apache-2.0"]


def cargo(*arguments):
    command = ["cargo", *arguments, "--locked"]
    return subprocess.run(command, cwd=ROOT, check=True, capture_output=True).stdout.decode("utf-8")


def tree(edges):
    output = cargo("tree", "--target", TARGET, "--edges", edges, "--prefix", "none", "--no-dedupe", "--format", "{p}")
    return {tuple(line.split()[:2]) for line in output.splitlines() if line.strip()}


def license_files(package):
    folder = Path(package["manifest_path"]).parent
    found = [path for path in folder.iterdir() if path.is_file() and LICENSE_FILE.match(path.name)]
    for nested in ("LICENSES", "vendor"):
        if (folder / nested).is_dir():
            found += [path for path in (folder / nested).iterdir() if path.is_file() and LICENSE_FILE.match(path.name)]
    return sorted(found)


def classify(text):
    head = " ".join(text.split())[:6000]
    if "Apache License" in head and "Version 2.0" in head and "TERMS AND CONDITIONS" in head:
        return "Apache-2.0"
    if "Permission is hereby granted, free of charge" in head:
        return "MIT"
    if "Permission to use, copy, modify, and" in head:
        return "ISC"
    if "Redistribution and use in source and binary forms" in head:
        return "BSD-3-Clause" if "endorse or promote" in head else "BSD-2-Clause"
    if "This software is provided 'as-is'" in head or 'provided "as-is"' in head:
        return "Zlib"
    return None


def select_texts(package):
    expression = package["license"].replace("/", " OR ")
    texts = []
    for path in license_files(package):
        text = path.read_text(encoding="utf-8", errors="replace").strip()
        if text:
            texts.append((classify(text), text))
    if " OR " in expression and " AND " not in expression:
        for wanted in PREFERENCE:
            chosen = [entry for entry in texts if entry[0] == wanted]
            if chosen:
                return chosen + [entry for entry in texts if entry[0] is None and "opyright" in entry[1] and len(entry[1]) < 2000]
    return texts


def link(package):
    return f"[{package['name']}](https://crates.io/crates/{package['name']}/{package['version']})"


def table(packages):
    rows = ["| Component | Version | License |", "| --- | --- | --- |"]
    rows += [f"| {link(package)} | {package['version']} | {package['license']} |" for package in packages]
    return "\n".join(rows)


def fence(text):
    return f"```text\n{text.replace('```', "'''")}\n```"


def main():
    data = json.loads(cargo("metadata", "--format-version", "1", "--filter-platform", TARGET))
    linked, used = tree("normal,no-proc-macro"), tree("normal,build")
    external = sorted((p for p in data["packages"] if p["source"]), key=lambda p: (p["name"], p["version"]))
    identify = lambda package: (package["name"], f"v{package['version']}")
    shipped = [package for package in external if identify(package) in linked]
    build_only = [package for package in external if identify(package) in used - linked]

    groups, missing = defaultdict(list), []
    originals = {}
    for package in shipped:
        if "Slint" in package["license"]:
            continue
        texts = select_texts(package)
        if not texts:
            missing.append(package)
        for _, text in texts:
            key = " ".join(text.split())
            originals.setdefault(key, text)
            label = f"{package['name']} {package['version']}"
            if label not in groups[key]:
                groups[key].append(label)

    header = (ROOT / "scripts" / "third_party_header.md").read_text(encoding="utf-8").strip()
    parts = [header, "## Components in the application", table(shipped)]
    parts += ["## Components used only while building", "These are not part of the distributed executable.", table(build_only)]
    if missing:
        parts.append("## Components without a bundled license file")
        parts.append("These packages declare the license below in their manifest. The matching standard text appears in this document.")
        parts += [f"- {link(p)}: {p['license']}. Authors: {', '.join(re.sub(r' *<[^>]*>', '', a) for a in p['authors']) or 'see the linked page'}" for p in missing]
    parts.append("## License texts")
    icons = (ROOT / "assets" / "icons" / "LICENSE").read_text(encoding="utf-8").strip()
    parts += ["### Lucide icons", fence(icons)]
    for key, users in sorted(groups.items(), key=lambda item: item[1][0].lower()):
        parts += [f"### {', '.join(users)}", fence(originals[key])]

    output = "\n\n".join(parts).replace("\n\n- ", "\n- ") + "\n"
    (ROOT / "THIRD_PARTY_NOTICES.md").write_text(output, encoding="utf-8", newline="\n")
    print(f"{len(shipped)} shipped, {len(build_only)} build-only, {len(groups)} texts, missing: {[p['name'] for p in missing]}")


if __name__ == "__main__":
    sys.exit(main())
