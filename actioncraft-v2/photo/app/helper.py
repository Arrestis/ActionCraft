# ActionCraft V2. Copyright (C) 2026-2027 Arrestis and contributors.
# SPDX-License-Identifier: GPL-3.0-or-later
"""The optional AI helper: looks at pictures, judges the sculpts, and can draw missing views.

Free: Ollama or LM Studio on this PC, Gemini's free tier, or the copy-and-paste prompt.
Paid: Claude, Gemini image models, OpenAI. New pictures are only ever drawn by a hosted service.
Keys are encrypted for this Windows user and are never sent back to the page.
"""
import base64
import io
import json
import os
import re
import sys
import urllib.error
import urllib.request
import uuid
from pathlib import Path

from PIL import Image

FILE = Path(os.environ.get("ACTIONCRAFT_DATA") or Path(__file__).resolve().parent.parent) / "ai-helper.json"
WHO = {
    "chat": dict(name="Claude, in your chat", cost="No key. Uses your Claude plan", key=False, model="", draws=False),
    "ollama": dict(name="Ollama", cost="Free, on this PC", key=False, model="", draws=False),
    "lmstudio": dict(name="LM Studio", cost="Free, on this PC", key=False, model="", draws=False),
    "gemini": dict(name="Gemini", cost="Free tier for looking, paid for drawing", key=True, model="gemini-3.8-flash",
                   draws=True, image="gemini-nano-banana-2.1", get="https://aistudio.google.com/apikey"),
    "claude": dict(name="Claude", cost="Paid", key=True, model="claude-sonnet-5-6", draws=False,
                   get="https://platform.claude.com/settings/keys"),
    "openai": dict(name="OpenAI", cost="Paid", key=True, model="", draws=True, image="gpt-image-2.6-flare",
                   get="https://platform.openai.com/api-keys"),
}


# ---------------------------------------------------------------- settings and keys
def _crypt(data, lock):
    if sys.platform != "win32":
        return data
    import ctypes
    from ctypes import wintypes

    class Blob(ctypes.Structure):
        _fields_ = [("n", wintypes.DWORD), ("p", ctypes.POINTER(ctypes.c_char))]
    buf = ctypes.create_string_buffer(data, len(data))
    src, out = Blob(len(data), ctypes.cast(buf, ctypes.POINTER(ctypes.c_char))), Blob()
    f = ctypes.windll.crypt32.CryptProtectData if lock else ctypes.windll.crypt32.CryptUnprotectData
    if not f(ctypes.byref(src), None, None, None, None, 0, ctypes.byref(out)):
        raise RuntimeError("Windows could not open the saved key. Enter it again.")
    try:
        return ctypes.string_at(out.p, out.n)
    finally:
        ctypes.windll.kernel32.LocalFree(out.p)


def _load():
    try:
        return json.loads(FILE.read_text("utf-8"))
    except (OSError, ValueError):
        return {}


def _key(who):
    k = _load().get("keys", {}).get(who)
    if not k:
        raise RuntimeError(f"Add your {WHO[who]['name']} key first.")
    return _crypt(base64.b64decode(k), False).decode()


def save(req):
    s, who = _load(), req.get("who", "")
    if who not in WHO and who != "":
        raise ValueError("Unknown helper")
    s["who"] = who
    for field in ("model", "image"):
        if field in req and who:
            s.setdefault(field + "s", {})[who] = str(req[field])[:120].strip()
    if req.get("key") and who:
        s.setdefault("keys", {})[who] = base64.b64encode(_crypt(str(req["key"]).strip().encode(), True)).decode()
    if req.get("forget") and who:
        s.get("keys", {}).pop(who, None)
    FILE.write_text(json.dumps(s, indent=1), "utf-8")
    return settings()


def settings():
    s = _load()
    out = {k: {**v, "model": s.get("models", {}).get(k) or v["model"], "image": s.get("images", {}).get(k) or v.get("image", ""),
               "saved": k in s.get("keys", {})} for k, v in WHO.items()}
    return {"who": s.get("who", ""), "list": out}


# ---------------------------------------------------------------- talking to the services
def _call(url, body=None, headers=None, raw=None, timeout=300):
    data = raw if raw is not None else (json.dumps(body).encode() if body is not None else None)
    req = urllib.request.Request(url, data=data, headers={"Content-Type": "application/json", **(headers or {})})
    try:
        with urllib.request.urlopen(req, timeout=timeout) as r:
            return json.loads(r.read())
    except urllib.error.HTTPError as e:
        text = e.read().decode("utf-8", "replace")
        try:
            j = json.loads(text)
            j = j[0] if isinstance(j, list) else j
            text = j["error"]["message"] if isinstance(j.get("error"), dict) else str(j.get("error") or text)
        except (ValueError, KeyError, TypeError):
            pass
        hint = {401: "That key was not accepted. ", 403: "That key is not allowed to do this. ",
                429: "The limit for this key has been reached, or it needs billing turned on. "}.get(e.code, "")
        raise RuntimeError(hint + text[:400])
    except (urllib.error.URLError, TimeoutError) as e:
        if "127.0.0.1" in url:
            raise RuntimeError(("Ollama" if "11434" in url else "LM Studio's local server") + " is not running on this PC.")
        raise RuntimeError(f"Could not reach the AI service: {getattr(e, 'reason', e)}")


def _jpeg(img, side=1024, back=(150, 150, 150)):
    img = img.convert("RGBA")
    img.thumbnail((side, side), Image.LANCZOS)
    flat = Image.new("RGB", img.size, back)
    flat.paste(img, (0, 0), img)
    b = io.BytesIO()
    flat.save(b, "JPEG", quality=92)
    return base64.b64encode(b.getvalue()).decode()


OLLAMA, LMS = "http://127.0.0.1:11434", "http://127.0.0.1:1234/v1"


def models(who):
    """Models this helper can use, for the page's list."""
    if who == "ollama":
        found = []
        for m in _call(OLLAMA + "/api/tags", timeout=8).get("models", []):
            try:
                if "vision" in _call(OLLAMA + "/api/show", {"model": m["name"]}, timeout=8).get("capabilities", []):
                    found.append(m["name"])
            except RuntimeError:
                pass
        return found
    if who == "lmstudio":
        try:
            all_ = _call(LMS.replace("/v1", "/api/v0") + "/models", timeout=8).get("data", [])
            return [m["id"] for m in all_ if m.get("type") == "vlm"]
        except RuntimeError:
            return [m["id"] for m in _call(LMS + "/models", timeout=8).get("data", [])]
    if who == "gemini":
        r = _call("https://generativelanguage.googleapis.com/v1beta/models?pageSize=200", headers={"x-goog-api-key": _key(who)}, timeout=20)
        return [m["name"].split("/")[-1] for m in r.get("models", []) if "generateContent" in m.get("supportedGenerationMethods", [])]
    if who == "claude":
        r = _call("https://api.anthropic.com/v1/models?limit=100", headers={"x-api-key": _key(who), "anthropic-version": "2023-06-01"}, timeout=20)
        return [m["id"] for m in r.get("data", [])]
    if who == "openai":
        r = _call("https://api.openai.com/v1/models", headers={"Authorization": "Bearer " + _key(who)}, timeout=20)
        skip = re.compile(r"audio|realtime|transcri|tts|embed|moderation|instruct|search|codex|whisper|dall|babbage|davinci|sora")
        return [m["id"] for m in sorted(r.get("data", []), key=lambda m: -m.get("created", 0)) if not skip.search(m["id"])]
    return []


def _pick(who):
    m = settings()["list"][who]["model"]
    if m:
        return m
    found = [x for x in models(who) if "image" not in x]
    if not found:
        raise RuntimeError({"ollama": "Ollama has no model that can see pictures. Add one in Ollama first.",
                            "lmstudio": "LM Studio has no model that can see pictures. Download one in LM Studio first."}
                           .get(who, "No suitable model was found. Type one in."))
    return found[0]


def look(text, pictures, who=None):
    """Ask about pictures. `pictures` is a list of (caption, image). Returns the answer's text."""
    who = who or settings()["who"]
    if who not in WHO:
        raise RuntimeError("Choose an AI helper first.")
    model = _pick(who)
    side = 768 if who in ("ollama", "lmstudio") else 1400
    pics = [(c, _jpeg(i, side)) for c, i in pictures[:16]]
    if who == "ollama":
        listing = "\n".join(f"Picture {n + 1}: {c}" for n, (c, _) in enumerate(pics))
        r = _call(OLLAMA + "/api/chat", {"model": model, "stream": False, "keep_alive": 0, "format": "json", "messages": [
            {"role": "user", "content": listing + "\n\n" + text, "images": [b for _, b in pics]}]}, timeout=900)
        return r["message"]["content"]
    if who in ("lmstudio", "openai"):
        parts = []
        for c, b in pics:
            parts += [{"type": "text", "text": c}, {"type": "image_url", "image_url": {"url": "data:image/jpeg;base64," + b}}]
        body = {"model": model, "messages": [{"role": "user", "content": parts + [{"type": "text", "text": text}]}]}
        if who == "lmstudio":
            r = _call(LMS + "/chat/completions", {**body, "ttl": 5}, timeout=900)
        else:
            r = _call("https://api.openai.com/v1/chat/completions", body, {"Authorization": "Bearer " + _key(who)})
        return r["choices"][0]["message"]["content"]
    if who == "claude":
        parts = []
        for c, b in pics:
            parts += [{"type": "text", "text": c}, {"type": "image", "source": {"type": "base64", "media_type": "image/jpeg", "data": b}}]
        r = _call("https://api.anthropic.com/v1/messages", {"model": model, "max_tokens": 4000, "messages": [
            {"role": "user", "content": parts + [{"type": "text", "text": text}]}]},
            {"x-api-key": _key(who), "anthropic-version": "2023-06-01"})
        return "".join(p.get("text", "") for p in r["content"])
    parts = []
    for c, b in pics:
        parts += [{"text": c}, {"inline_data": {"mime_type": "image/jpeg", "data": b}}]
    r = _call(f"https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent",
              {"contents": [{"role": "user", "parts": parts + [{"text": text}]}]}, {"x-goog-api-key": _key(who)})
    got = (r.get("candidates") or [{}])[0].get("content", {}).get("parts", [])
    if not got:
        raise RuntimeError("Gemini gave no answer for these pictures.")
    return "".join(p.get("text", "") for p in got if not p.get("thought"))


def parse(text):
    """The JSON object in an answer, whatever is wrapped round it."""
    a, b = text.find("{"), text.rfind("}")
    if a < 0 or b < a:
        raise RuntimeError("The helper's answer could not be read. Try again or choose another model.")
    try:
        return json.loads(text[a:b + 1])
    except ValueError:
        raise RuntimeError("The helper's answer could not be read. Try again or choose another model.")


# ---------------------------------------------------------------- the three jobs
def notes_line(notes):
    notes = str(notes or "").strip()[:2000]
    return f"\nNotes from the person making it, to follow where they fit: {notes}" if notes else ""


def advise(pictures, notes):
    """Check the pictures before a long run."""
    text = ("You are helping someone turn pictures of a costumed figure into a 3D printed sculpt. A 3D program will use the "
            "pictures in the named boxes, and needs straight-on views: same pose, level camera, whole part in frame, no "
            "perspective, hands clear of the body, and 'Facing left' meaning the figure looks towards the left edge of the "
            "picture. Pictures called Reference are for your eyes only." + notes_line(notes) +
            '\nAnswer with JSON only: {"summary": "two or three short sentences", "pictures": [{"box": "the box name", '
            '"ok": true or false, "say": "one short sentence"}], "next": "the single most useful thing to do next"}')
    r = parse(look(text, pictures))
    return {"summary": str(r.get("summary", ""))[:900], "next": str(r.get("next", ""))[:400],
            "pictures": [{"box": str(p.get("box", ""))[:40], "ok": bool(p.get("ok")), "say": str(p.get("say", ""))[:300]}
                         for p in r.get("pictures", []) if isinstance(p, dict)][:20]}


def for_chat(folder, pictures, notes):
    """Leave the pictures where Claude can open them from the chat, and give a message to paste."""
    folder.mkdir(exist_ok=True)
    for old in folder.glob("*.png"):
        old.unlink()
    for c, i in pictures:
        i.save(folder / (re.sub(r"[^\w ]", "", c).strip()[:60] + ".png"))
    (folder / "notes.txt").write_text(str(notes or "")[:2000], "utf-8")
    return {"copy": "Please check my ActionCraft pictures. They are in this folder on my PC: " + str(FILE.parent / "Ask Claude") +
                    " and my notes are with them. Tell me which ones will work and what to change."}


def judge(name, sheets, pictures, notes):
    """Choose the best of several sculpts of one part. Returns (index, reason)."""
    shown = [(f"Target picture, {c}", i) for c, i in pictures[:6]] + [(f"Sculpt {n + 1}", i) for n, i in enumerate(sheets)]
    text = (f"These are {len(sheets)} plain grey sculpts of the same {name.lower()}, each shown from the front and both sides, and the "
            "target pictures they were made from. Ignore colour. Choose the sculpt that looks most like the target: shape of the "
            "face or hand, eyes open as in the picture, the same expression, correct fingers, clean detail, no lumps or damage."
            + notes_line(notes) + '\nAnswer with JSON only: {"best": the sculpt number, "why": "one short sentence"}')
    r = parse(look(text, shown))
    n = int(r.get("best", 0))
    if not 1 <= n <= len(sheets):
        raise RuntimeError("The helper did not choose a sculpt.")
    return n - 1, str(r.get("why", ""))[:240]


SHEETS = {
    "body": ("the whole figure, head to toe", "four views in one row, in this order: front, facing left, facing right, back",
             "Standing straight, arms hanging slightly away from the body, hands relaxed and clear of the legs, feet slightly apart. "
             "The same pose in every view."),
    "head": ("the head and hair only, from the top of the hair to just below the collar",
             "four views in one row, in this order: front, facing left, facing right, back",
             "Head level, eyes open and looking straight ahead, mouth closed, calm face. Show eyelids, lips and strands of hair clearly."),
    "left hand": ("the figure's own left hand, from the fingertips to just above the cuff",
                  "three views in one row, in this order: from the front of the figure, from behind the figure, from the figure's left side",
                  "The hand hangs down relaxed, fingers pointing at the floor and slightly curled, exactly as in the full-length pictures. Five fingers, clear knuckles and nails."),
    "right hand": ("the figure's own right hand, from the fingertips to just above the cuff",
                   "three views in one row, in this order: from the front of the figure, from behind the figure, from the figure's right side",
                   "The hand hangs down relaxed, fingers pointing at the floor and slightly curled, exactly as in the full-length pictures. Five fingers, clear knuckles and nails."),
}


def sheet_prompt(part, notes):
    what, views, pose = SHEETS[part]
    return (f"Make one reference sheet for a sculptor from the attached pictures, showing {what}. {views[0].upper() + views[1:]}. "
            f"{pose} Every view is the same size and lined up at the same height, seen straight on from a level camera with no "
            "perspective, sharp all over, with soft even light. Keep the same character, hair and costume as in the pictures, fully "
            "clothed. Plain mid-grey background, clear space between the views, and no words, labels, borders or props."
            + notes_line(notes))


def draw(part, pictures, notes):
    """A new reference sheet from a hosted image service."""
    who = settings()["who"]
    if who not in WHO or not WHO[who]["draws"]:
        raise RuntimeError("This helper can't draw pictures. Choose Gemini or OpenAI, or use Copy prompt with a free chat app.")
    model, prompt = settings()["list"][who]["image"], sheet_prompt(part, notes)
    pics = [_jpeg(i, 2048) for _, i in pictures[:10]]
    if not pics:
        raise RuntimeError("Add at least one picture first.")
    if who == "gemini":
        r = _call("https://generativelanguage.googleapis.com/v1beta/interactions",
                  {"model": model, "input": [{"type": "text", "text": prompt}] +
                   [{"type": "image", "mime_type": "image/jpeg", "data": p} for p in pics],
                   "response_format": {"type": "image", "aspect_ratio": "16:9", "image_size": "4K"}},
                  {"x-goog-api-key": _key(who)}, timeout=600)
    else:
        edge = uuid.uuid4().hex
        out = io.BytesIO()
        for k, v in (("model", model), ("prompt", prompt), ("size", "1536x1024"), ("quality", "high")):
            out.write(f'--{edge}\r\nContent-Disposition: form-data; name="{k}"\r\n\r\n{v}\r\n'.encode())
        for n, p in enumerate(pics):
            out.write(f'--{edge}\r\nContent-Disposition: form-data; name="image[]"; filename="{n}.jpg"\r\nContent-Type: image/jpeg\r\n\r\n'.encode())
            out.write(base64.b64decode(p) + b"\r\n")
        out.write(f"--{edge}--\r\n".encode())
        r = _call("https://api.openai.com/v1/images/edits", raw=out.getvalue(), timeout=600,
                  headers={"Authorization": "Bearer " + _key(who), "Content-Type": f"multipart/form-data; boundary={edge}"})
    found = _images_in(r)
    if not found:
        raise RuntimeError("The service sent no picture back. It may have declined the request. Try changing the notes.")
    return Image.open(io.BytesIO(base64.b64decode(found[-1])))


def _images_in(x):
    """Every base64 picture anywhere in a reply, so small changes in a service's format don't matter."""
    out = []
    if isinstance(x, dict):
        kind = str(x.get("mime_type") or x.get("mimeType") or "")
        if isinstance(x.get("data"), str) and (kind.startswith("image/") or x.get("type") == "image"):
            out.append(x["data"])
        if isinstance(x.get("b64_json"), str):
            out.append(x["b64_json"])
        for v in x.values():
            out += _images_in(v)
    elif isinstance(x, list):
        for v in x:
            out += _images_in(v)
    return out
