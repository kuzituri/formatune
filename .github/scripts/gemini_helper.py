#!/usr/bin/env python3
"""Google AI Studio (Gemini API) helper for Formatune GitHub Actions workflows.

Uses Python 3 standard library only so workflows run without extra pip installs.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
import urllib.error
import urllib.request
import xml.etree.ElementTree as ET
from pathlib import Path


DEFAULT_MODEL = "gemini-3.5-flash-lite"
API_BASE = "https://generativelanguage.googleapis.com/v1beta/models"
FORMAT_SPEC_RE = re.compile(r"%(?:\d+\$)?[+\-# 0,(]*\d*(?:\.\d+)?[sdfoxXc]|%%")


def run_git(args: list[str]) -> tuple[int, str]:
    proc = subprocess.run(
        ["git", *args],
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    return proc.returncode, proc.stdout.strip()


def call_gemini(prompt: str, max_output_tokens: int = 2048) -> str:
    api_key = os.environ.get("GEMINI_API_KEY", "").strip()
    if not api_key:
        raise RuntimeError("GEMINI_API_KEY is not set.")

    model = os.environ.get("GEMINI_MODEL", "").strip() or DEFAULT_MODEL
    url = f"{API_BASE}/{model}:generateContent"
    payload = {
        "contents": [{"parts": [{"text": prompt}]}],
        "generationConfig": {
            "temperature": 0.3,
            "maxOutputTokens": max_output_tokens,
        },
    }
    data = json.dumps(payload).encode("utf-8")
    req = urllib.request.Request(
        url,
        data=data,
        method="POST",
        headers={
            "Content-Type": "application/json",
            "x-goog-api-key": api_key,
        },
    )
    try:
        with urllib.request.urlopen(req, timeout=60) as resp:
            raw = resp.read().decode("utf-8", errors="replace")
    except urllib.error.HTTPError as exc:
        body = exc.read().decode("utf-8", errors="replace")
        raise RuntimeError(f"Gemini HTTP {exc.code}: {body[:500]}") from exc
    except urllib.error.URLError as exc:
        raise RuntimeError(f"Gemini request failed: {exc.reason}") from exc

    parsed = json.loads(raw)
    candidates = parsed.get("candidates") or []
    if not candidates:
        raise RuntimeError(f"Gemini returned no candidates: {raw[:500]}")
    parts = (candidates[0].get("content") or {}).get("parts") or []
    text = "".join(part.get("text", "") for part in parts).strip()
    if not text:
        raise RuntimeError("Gemini returned empty text.")
    return text


def find_previous_tag(tag: str) -> str | None:
    rc, desc = run_git(["describe", "--tags", "--abbrev=0", f"{tag}^"])
    if rc == 0 and desc:
        return desc
    rc, tags_raw = run_git(["tag", "--list", "v*", "--sort=-creatordate"])
    if rc == 0 and tags_raw:
        for line in tags_raw.splitlines():
            cand = line.strip()
            if cand and cand != tag:
                return cand
    return None


def truncate_text(text: str, limit: int) -> str:
    if len(text) <= limit:
        return text
    return text[:limit] + f"\n\n... (truncated at {limit} chars)"


def write_or_print(text: str, output_path: str | None) -> None:
    if output_path:
        Path(output_path).write_text(text + "\n", encoding="utf-8")
    else:
        print(text)


def cmd_release_notes(args: argparse.Namespace) -> int:
    prev_tag = args.prev_tag or find_previous_tag(args.tag)
    if prev_tag:
        rev_range = f"{prev_tag}..{args.tag}"
        rc, log_text = run_git(["log", "--no-merges", "--pretty=format:- %h %s", rev_range])
        if rc != 0 or not log_text:
            rc, log_text = run_git(["log", "--no-merges", "-n", "30", "--pretty=format:- %h %s"])
        _, diff_stat = run_git(["diff", "--stat", rev_range])
    else:
        rc, log_text = run_git(["log", "--no-merges", "-n", "30", "--pretty=format:- %h %s"])
        diff_stat = ""

    context = truncate_text(
        f"Release Tag: {args.tag}\nPrevious Tag: {prev_tag or 'N/A'}\n\n"
        f"Commits:\n{log_text or '(no commits)'}\n\n"
        f"Diff Stat:\n{diff_stat or '(N/A)'}",
        18_000,
    )

    prompt = (
        "You are writing GitHub Release notes for **Formatune**, an Android chiptune & game audio "
        "player powered by Rust DSP + native audio decoders.\n"
        "Using ONLY facts from the commit list and diff stat below, write concise, clear release notes "
        "in **Japanese first**, followed by an **English** section (`---` separator between them).\n"
        "Include:\n"
        "1. Highlights / ハイライト\n"
        "2. New Features & Improvements / 新機能・改善点\n"
        "3. Fixes / 修正点 (omit section if none)\n"
        "4. Download Guide / APKの選び方: explain `Formatune-<tag>-arm64-v8a.apk` (recommended smaller build for modern Android devices) vs `Formatune-<tag>-universal.apk`.\n"
        "Do not invent features not supported by the commits. Output clean Markdown only.\n\n"
        f"{context}"
    )

    try:
        notes = call_gemini(prompt, max_output_tokens=2048)
    except Exception as exc:
        print(f"[gemini_helper] Notice: {exc}", file=sys.stderr)
        if args.fallback_on_error:
            return 0
        return 1

    write_or_print(notes, args.output)
    return 0


def cmd_review(args: argparse.Namespace) -> int:
    excludes = [
        "--",
        ".",
        ":(exclude)rust/vendor/**",
        ":(exclude)rust/Cargo.lock",
        ":(exclude)*.lock",
        ":(exclude)*.apk",
        ":(exclude)*.so",
        ":(exclude)*.jks",
    ]
    if args.base and args.head:
        rc, diff_text = run_git(["diff", "--unified=3", f"{args.base}..{args.head}", *excludes])
        target_desc = f"{args.base}..{args.head}"
    else:
        ref = args.head or "HEAD"
        rc, diff_text = run_git(["show", "--unified=3", ref, *excludes])
        target_desc = ref

    if rc != 0:
        print(f"[gemini_helper] git diff failed for {target_desc}", file=sys.stderr)
        return 1

    if not diff_text:
        msg = f"## Gemini Code Review (`{target_desc}`)\n\n対象差分がありませんでした（`rust/vendor` 等を除いた変更なし）。"
        write_or_print(msg, args.output)
        return 0

    prompt = (
        "あなたは Rust / C++ FFI・リアルタイム音声 DSP・Android Kotlin (Compose) に精通したシニアエンジニアです。\n"
        "以下はゲーム音楽プレイヤー **Formatune** のコード差分です。日本語で簡潔かつ実践的なコードレビューを行ってください。\n"
        "観点: (1) Rust/C++ FFI メモリ安全性・ライフタイム、(2) 音声スレッドでの割り当てやロック競合、(3) Android ライフサイクル / Compose 状態管理・リソースリーク、(4) ビルド・CI 設定上の注意点。\n"
        "問題がない場合は無理に欠点を作らず「LGTM（主な注意点のみ）」とまとめてください。\n\n"
        f"Diff target: {target_desc}\n```diff\n{truncate_text(diff_text, 40_000)}\n```"
    )

    try:
        review = call_gemini(prompt, max_output_tokens=2048)
    except Exception as exc:
        print(f"[gemini_helper] Notice: {exc}", file=sys.stderr)
        if args.fallback_on_error:
            fallback = (
                f"## Gemini Code Review (`{target_desc}`)\n\n"
                f"Gemini API を呼び出せませんでした (`{exc}`)。\n\n"
                "リポジトリの `Settings -> Secrets and variables -> Actions` に `GEMINI_API_KEY` を登録すると AI レビューが有効になります。"
            )
            write_or_print(fallback, args.output)
            return 0
        return 1

    write_or_print(f"## Gemini Code Review (`{target_desc}`)\n\n{review}", args.output)
    return 0


def parse_strings_xml(path: Path) -> dict[str, tuple[str, list[str]]]:
    tree = ET.parse(path)
    root = tree.getroot()
    out: dict[str, tuple[str, list[str]]] = {}
    for elem in root.findall("string"):
        if elem.attrib.get("translatable", "true").lower() == "false":
            continue
        name = elem.attrib.get("name", "").strip()
        if not name:
            continue
        text = "".join(elem.itertext())
        specs = [m for m in FORMAT_SPEC_RE.findall(text) if m != "%%"]
        out[name] = (text, specs)
    return out


def cmd_check_i18n(args: argparse.Namespace) -> int:
    en_path = Path(args.en)
    ja_path = Path(args.ja)
    en_map = parse_strings_xml(en_path)
    ja_map = parse_strings_xml(ja_path)

    missing_ja = [k for k in en_map if k not in ja_map]
    missing_en = [k for k in ja_map if k not in en_map]
    mismatches = [
        (k, en_map[k][1], ja_map[k][1])
        for k in en_map
        if k in ja_map and en_map[k][1] != ja_map[k][1]
    ]

    lines = [
        "## Android Strings i18n Check",
        "",
        f"- `{en_path.as_posix()}`: **{len(en_map)}** keys",
        f"- `{ja_path.as_posix()}`: **{len(ja_map)}** keys",
        f"- Missing in Japanese (`values-ja`): **{len(missing_ja)}**",
        f"- Missing in English (`values`): **{len(missing_en)}**",
        f"- Format specifier mismatches: **{len(mismatches)}**",
        "",
    ]

    if not missing_ja and not missing_en and not mismatches:
        lines.append("All string keys and format specifiers match cleanly. (No Gemini translation needed.)")
    else:
        if missing_ja:
            lines.append("### Missing in Japanese")
            for k in missing_ja:
                lines.append(f"- `{k}`: `{en_map[k][0]}`")
            lines.append("")
        if missing_en:
            lines.append("### Extra / Missing in English")
            for k in missing_en:
                lines.append(f"- `{k}`: `{ja_map[k][0]}`")
            lines.append("")
        if mismatches:
            lines.append("### Format Specifier Mismatches")
            for k, es, js in mismatches:
                lines.append(f"- `{k}`: EN={es} vs JA={js}")
            lines.append("")

        if missing_ja and os.environ.get("GEMINI_API_KEY", "").strip():
            payload_items = "\n".join(f'<string name="{k}">{en_map[k][0]}</string>' for k in missing_ja)
            prompt = (
                "Translate the following Android `strings.xml` entries from English to natural Japanese "
                "for a retro game music player app (Formatune). Keep all XML escaping (`&amp;`, `\\'`), "
                "and preserve every format specifier (`%1$d`, `%1$s`, etc.) unchanged.\n"
                "Output valid `<string ...>...</string>` XML lines only.\n\n"
                f"{payload_items}"
            )
            try:
                suggested = call_gemini(prompt, max_output_tokens=1024)
                lines.extend(["### Gemini Suggested Japanese Translations", "", "```xml", suggested, "```", ""])
            except Exception as exc:
                lines.extend([f"> Gemini translation skipped: `{exc}`", ""])

    report = "\n".join(lines).rstrip()
    write_or_print(report, args.output)
    if args.strict and (missing_ja or missing_en or mismatches):
        return 1
    return 0


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description="Formatune Gemini API CI helper")
    sub = parser.add_subparsers(dest="command", required=True)

    p_rel = sub.add_parser("release-notes", help="Generate release notes from git log")
    p_rel.add_argument("--tag", required=True)
    p_rel.add_argument("--prev-tag", default="")
    p_rel.add_argument("--output", default="")
    p_rel.add_argument("--fallback-on-error", action="store_true")
    p_rel.set_defaults(func=cmd_release_notes)

    p_rev = sub.add_parser("review", help="Review git diff with Gemini")
    p_rev.add_argument("--base", default="")
    p_rev.add_argument("--head", default="HEAD")
    p_rev.add_argument("--output", default="")
    p_rev.add_argument("--fallback-on-error", action="store_true")
    p_rev.set_defaults(func=cmd_review)

    p_i18n = sub.add_parser("check-i18n", help="Check EN/JA Android strings.xml parity")
    p_i18n.add_argument("--en", default="android/app/src/main/res/values/strings.xml")
    p_i18n.add_argument("--ja", default="android/app/src/main/res/values-ja/strings.xml")
    p_i18n.add_argument("--output", default="")
    p_i18n.add_argument("--strict", action="store_true")
    p_i18n.set_defaults(func=cmd_check_i18n)

    return parser


def main() -> int:
    parser = build_parser()
    args = parser.parse_args()
    return args.func(args)


if __name__ == "__main__":
    raise SystemExit(main())
