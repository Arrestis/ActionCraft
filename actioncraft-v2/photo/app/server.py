# ActionCraft V2. Copyright (C) 2026-2027 Arrestis and contributors.
# SPDX-License-Identifier: GPL-3.0-or-later
"""ActionCraft V2, sculpting from pictures: a small web server that only this computer can reach."""
import base64
import io
import json
import os
import re
import subprocess
import sys
import threading
import time
import traceback
import webbrowser
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from PIL import Image

import ai
import helper
import progress
import sections
import shape

CODE = Path(__file__).resolve().parent.parent
ROOT = Path(os.environ.get("ACTIONCRAFT_DATA") or CODE)     # models, downloads and settings live here
WEB, OUT = CODE / "web", ROOT / "My models"
DRAWN = ROOT / "Drawn by AI"
OUT.mkdir(parents=True, exist_ok=True)
PORT = int(os.environ.get("PHOTO3D_PORT", 8317))
HOSTS = {f"127.0.0.1:{PORT}", f"localhost:{PORT}"}
VIEWS = ("front", "back", "left", "right")
PARTS = ("head", "left hand", "right hand")
KEYS = VIEWS + tuple(f"{p} {v}" for p in PARTS for v in VIEWS)
TYPES = {".html": "text/html; charset=utf-8", ".js": "text/javascript", ".css": "text/css; charset=utf-8", ".png": "image/png",
         ".bin": "application/octet-stream"}
job = {"state": "idle", "text": ""}
lock = threading.Lock()
RESTART = 3


def number(v, lo, hi, default):
    try:
        return min(hi, max(lo, float(v)))
    except (TypeError, ValueError):
        return default


def png(img):
    buf = io.BytesIO()
    img.save(buf, "PNG")
    return "data:image/png;base64," + base64.b64encode(buf.getvalue()).decode()


def decode(data_url):
    return Image.open(io.BytesIO(base64.b64decode(data_url.split(",", 1)[-1])))


def new_folder(req, views):
    name = re.sub(r"[^\w -]", "", str(req.get("name", ""))).strip()[:40] or "Model"
    name += time.strftime(" %Y-%m-%d %H%M%S")
    folder = OUT / name
    folder.mkdir(parents=True, exist_ok=True)
    for k, img in views.items():
        img.save(folder / f"picture {k}.png")
    return name, folder


def super_detail(req, views, height, say, started, close, refs):
    """Section by section. Sections are kept in 'work' so that a stopped run carries on."""
    state = ai.status()
    if not state["ready"]:
        raise RuntimeError(state["why"])
    work = ROOT / "work"
    work.mkdir(exist_ok=True)
    head = [""]

    def part(text, title=False):
        if title:
            head[0] = text
        else:
            say(head[0] + text)
    tries, seed = int(number(req.get("tries"), 1, 6, 2)), int(number(req.get("seed"), 0, 2**31, 1234))
    shown = []

    def show(name, used, img):
        shown.append((name, used, img))
    judge = None
    if req.get("judge") and helper.settings()["who"] not in ("", "chat"):
        def judge(name, sheets, pictures):
            seen = list(pictures.items()) + ([(f"reference {i + 1}", r) for i, r in enumerate(refs)] if name == "Head" else [])
            return helper.judge(name, sheets, seen, req.get("notes"))
    canvas, notes = sections.build(views, height, lambda images, s: ai.volume(images, s, part), work,
                                   tries=tries, seed=seed, say=part, close=close, judge=judge,
                                   pick=req.get("pick") or {}, show=show,
                                   head_tries=int(number(req.get("headTries"), 1, 8, tries)))
    mesh = shape.tidy(sections.mesh_of(canvas, say))
    del canvas
    say("Thinning the flat areas")
    mesh = sections.thin(mesh, 3_000_000)
    small = sections.thin(mesh, 590_000)
    shape.scale_to(mesh, height)
    shape.scale_to(small, height)
    say("Saving")
    every = {**views, **{f"{p.lower()} {v}": i for p, d in close.items() for v, i in d.items()}}
    name, folder = new_folder(req, every)
    for i, r in enumerate(refs):
        r.save(folder / f"picture reference {i + 1}.png")
    for n, used, img in shown:
        img.save(folder / f"try {n} {used}.png")
    mesh.export(folder / "model.stl")
    small.export(folder / "model for joints.stl")
    (folder / "view.bin").write_bytes(shape.pack(sections.thin(mesh, 1_500_000)))
    (folder / "sections.txt").write_text("\n".join(notes), "utf-8")
    for old in sorted(work.glob("*.npz"), key=lambda p: p.stat().st_mtime, reverse=True)[40:]:
        old.unlink()
    info = {"name": name, "engine": "ai", "views": list(every) + [f"reference {i + 1}" for i in range(len(refs))], "detail": 512, "quality": "super", "seed": seed,
            "tries": tries, "notes": notes, "shown": [[n, used] for n, used, _ in shown], "pick": req.get("pick") or {}, "headTries": req.get("headTries"), "seconds": round(time.time() - started, 1), **shape.report(mesh)}
    (folder / "info.json").write_text(json.dumps(info), "utf-8")
    job.update(state="done", text="Done", result=info)


def build(req):
    started = time.time()

    def say(t):
        job["progress"] = progress.fraction(t, job.get("best") or 0)
        if " GB" not in t:
            job["best"] = job["progress"]
        job["text"] = t
        print(t, flush=True)
    try:
        say("Reading the cut-outs")
        views = {}
        for k in KEYS:
            if req.get("views", {}).get(k):
                views[k] = shape.cutout(decode(req["views"][k]))[0]
        if "front" not in views:
            raise ValueError("Add a front picture of the whole figure first.")
        close = {p.capitalize(): {v: views.pop(f"{p} {v}") for v in VIEWS if f"{p} {v}" in views} for p in PARTS}
        close = {p: v for p, v in close.items() if v}
        refs = [decode(r).convert("RGB") for r in req.get("refs", [])[:12]]
        detail = number(req.get("detail"), 96, 512, 224)
        height = number(req.get("height"), 1, 2000, 150)
        if req.get("engine") == "ai" and req.get("quality") == "super":
            return super_detail(req, views, height, say, started, close, refs)
        if req.get("engine") == "ai":
            mesh = ai.generate(views, "fast" if req.get("quality") == "fast" else "best",
                               detail, number(req.get("seed"), 0, 2**31, 1234), say)
            say("Cleaning the mesh")
            mesh = shape.tidy(mesh)
        else:
            mesh = shape.carve(views, detail, number(req.get("round"), 2, 6, 2.3),
                               number(req.get("smooth"), 0, 4, 1), say)
        shape.scale_to(mesh, height)
        say("Saving")
        name, folder = new_folder(req, views)
        shape.export(mesh, folder)
        (folder / "view.bin").write_bytes(shape.pack(mesh))
        info = {"name": name, "engine": req.get("engine"), "views": list(views), "detail": int(detail),
                "quality": req.get("quality"), "seed": req.get("seed"), "seconds": round(time.time() - started, 1),
                **shape.report(mesh)}
        (folder / "info.json").write_text(json.dumps(info), "utf-8")
        job.update(state="done", text="Done", result=info)
    except Exception as e:
        traceback.print_exc()
        job.update(state="error", text=str(e) or type(e).__name__)
    finally:
        lock.release()


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def send(self, body, kind="application/json", code=200):
        if not isinstance(body, bytes):
            body = json.dumps(body).encode()
        self.send_response(code)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(body)

    def allowed(self):
        origin = self.headers.get("Origin")
        ok = self.headers.get("Host") in HOSTS and (not origin or origin.split("//")[-1] in HOSTS)
        if not ok:
            self.send({"error": "Not allowed"}, code=403)
        return ok

    def do_GET(self):
        if not self.allowed():
            return
        path = self.path.split("?")[0]
        if path == "/api/status":
            return self.send(ai.status())
        if path == "/api/helper":
            return self.send(helper.settings())
        if path == "/api/job":
            return self.send(job)
        if path == "/api/models":
            found = sorted(OUT.glob("*/info.json"), key=lambda p: p.stat().st_mtime, reverse=True)
            return self.send([json.loads(p.read_text("utf-8")) for p in found[:30]])
        if path.startswith("/model/"):
            from urllib.parse import unquote
            base, want = OUT, unquote(path[7:]) + "/view.bin"
        elif path.startswith("/try/"):
            from urllib.parse import unquote
            name, _, which = unquote(path[5:]).rpartition("/")
            base, want = OUT, f"{name}/try {which}.png"
        elif path.startswith("/picture/"):
            from urllib.parse import unquote
            name, _, view = unquote(path[9:]).rpartition("/")
            base, want = OUT, f"{name}/picture {view}.png"
        else:
            base, want = WEB, path.lstrip("/") or "index.html"
        file = (base / want).resolve()
        if not file.is_relative_to(base.resolve()) or not file.is_file():
            return self.send({"error": "Not found"}, code=404)
        self.send(file.read_bytes(), TYPES.get(file.suffix, "application/octet-stream"))

    def do_POST(self):
        if not self.allowed():
            return
        size = int(self.headers.get("Content-Length") or 0)
        if size > 200_000_000:
            return self.send({"error": "Those pictures are too large."}, code=413)
        try:
            req = json.loads(self.rfile.read(size) or b"{}")
            if self.path == "/api/cutout":
                img, how = shape.cutout(decode(req["image"]), req.get("mode", "auto"),
                                        number(req.get("tol"), 2, 120, 24))
                pair = shape.two_hands(img) if "hand" in str(req.get("box", "")) else None
                return self.send({"how": how, "image": png(img), **({"pair": [png(i) for i in pair]} if pair else {})})
            if self.path == "/api/split":
                if "hand" in str(req.get("part", "")):
                    pair = shape.two_hands(shape.cutout(decode(req["image"]))[0])
                    if pair:
                        return self.send({"pair": [png(i) for i in pair]})
                return self.send({"images": [png(i) for i in shape.split_sheet(decode(req["image"]), int(number(req.get("want"), 2, 6, 4)), req.get("part") == "head")]})
            if self.path == "/api/helper/save":
                return self.send(helper.save(req))
            if self.path == "/api/helper/models":
                return self.send({"models": helper.models(req.get("who", ""))})
            if self.path == "/api/helper/prompt":
                return self.send({"prompt": helper.sheet_prompt(req["part"], req.get("notes"))})
            if self.path in ("/api/helper/check", "/api/helper/draw"):
                pics = [(str(c)[:60], decode(i)) for c, i in req.get("pictures", [])]
                if self.path.endswith("check"):
                    if not pics:
                        raise ValueError("Add some pictures first.")
                    if helper.settings()["who"] == "chat":
                        return self.send(helper.for_chat(ROOT / "Ask Claude", pics, req.get("notes")))
                    return self.send(helper.advise(pics, req.get("notes")))
                sheet = helper.draw(req["part"], pics, req.get("notes"))
                DRAWN.mkdir(exist_ok=True)
                sheet.convert("RGB").save(DRAWN / f"{req['part']} {time.strftime('%Y-%m-%d %H%M%S')}.png")
                return self.send({"images": [png(i) for i in shape.split_sheet(sheet, 3 if "hand" in req["part"] else 4, req["part"] == "head")]})
            if self.path == "/api/build":
                if not lock.acquire(blocking=False):
                    return self.send({"error": "A model is already being made."}, code=409)
                job.clear()
                job.update(state="working", text="Starting")
                threading.Thread(target=build, args=(req,), daemon=True).start()
                return self.send({"ok": True})
            if self.path == "/api/restart":
                if lock.locked() and not req.get("force"):
                    return self.send({"error": "Wait for the current model to finish."}, code=409)
                self.send({"ok": True})
                threading.Timer(0.3, os._exit, [RESTART]).start()
                return
            if self.path == "/api/open":
                folder = (OUT / str(req.get("name", ""))).resolve()
                if not folder.is_relative_to(OUT.resolve()) or not folder.is_dir():
                    folder = OUT
                if sys.platform == "win32":
                    os.startfile(folder)
                else:
                    subprocess.Popen(["xdg-open", str(folder)])
                return self.send({"ok": True})
            self.send({"error": "Not found"}, code=404)
        except Exception as e:
            traceback.print_exc()
            self.send({"error": str(e) or type(e).__name__}, code=400)


def drop_spares():
    """Delete the duplicate .ckpt weights that the first version of the app downloaded by mistake."""
    hub = ROOT / "ai-models" / "hub"
    for repo, sub in (("Hunyuan3D-2mv", "hunyuan3d-dit-v2-mv"), ("Hunyuan3D-2mv", "hunyuan3d-dit-v2-mv-turbo"),
                      ("Hunyuan3D-2", "hunyuan3d-vae-v2-0-turbo")):
        for spare in hub.glob(f"models--tencent--{repo}/snapshots/*/{sub}/model.fp16.ckpt"):
            used = spare.with_suffix(".safetensors")
            if used.is_file() and used.stat().st_size > 0.99 * spare.stat().st_size:
                try:
                    spare.unlink()
                    print(f"Removed a spare copy: {sub}/{spare.name}")
                except OSError as e:
                    print(f"Could not remove {spare}: {e}")


class Server(ThreadingHTTPServer):
    allow_reuse_address = sys.platform != "win32"   # Windows would let two copies share the address


def unfreeze():
    """A click in a Windows console selects text, and that stops the whole program. Turn that off."""
    if sys.platform == "win32":
        import ctypes
        from ctypes import wintypes
        k, mode = ctypes.windll.kernel32, wintypes.DWORD()
        k.GetStdHandle.restype = wintypes.HANDLE
        h = wintypes.HANDLE(k.GetStdHandle(-10))
        if k.GetConsoleMode(h, ctypes.byref(mode)):
            k.SetConsoleMode(h, (mode.value & ~0x40) | 0x80)


if __name__ == "__main__":
    unfreeze()
    if "--worker" not in sys.argv:       # this copy only watches, and starts the app again on request
        extra = sys.argv[1:]
        while True:
            code = subprocess.call([sys.executable, __file__, "--worker", *extra])
            if code != RESTART:
                sys.exit(code)
            extra = ["--no-browser"]
    url = f"http://127.0.0.1:{PORT}"
    try:
        httpd = Server(("127.0.0.1", PORT), Handler)
    except OSError:
        print("Another copy is already using this address.")
        sys.exit(4)
    drop_spares()
    print(f"The sculpting engine is ready at {url}")
    if "--no-browser" not in sys.argv:
        threading.Timer(0.8, webbrowser.open, [url]).start()
    httpd.serve_forever()
