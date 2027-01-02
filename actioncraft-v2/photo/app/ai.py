# ActionCraft V2. Copyright (C) 2026-2027 Arrestis and contributors.
# SPDX-License-Identifier: GPL-3.0-or-later
"""Hunyuan3D-2mv: the local AI engine. Setup downloads it. It needs an NVIDIA card."""
import importlib.util
import os
import sys
import threading
import time
from pathlib import Path

ROOT = Path(os.environ.get("ACTIONCRAFT_DATA") or Path(__file__).resolve().parent.parent)
SRC = ROOT / "hunyuan"
os.environ.setdefault("HF_HOME", str(ROOT / "ai-models"))
os.environ.setdefault("HF_HUB_DISABLE_SYMLINKS_WARNING", "1")
DEV = "cuda"
_pipe, _kind = None, None


def _fetch(repo, sub, progress):
    """Download only the one weights file the app uses, with visible progress. Resumes if stopped."""
    from huggingface_hub import get_hf_file_metadata, hf_hub_download, hf_hub_url, try_to_load_from_cache
    hf_hub_download(repo, f"{sub}/config.yaml")
    name = f"{sub}/model.fp16.safetensors"
    done = try_to_load_from_cache(repo, name)
    if isinstance(done, str):
        return Path(done).parent
    meta = get_hf_file_metadata(hf_hub_url(repo, name))
    total, tag = meta.size or 0, (meta.etag or "").strip('"')
    blobs = Path(os.environ["HF_HOME"]) / "hub" / ("models--" + repo.replace("/", "--")) / "blobs"
    stop = threading.Event()

    def watch():
        past = []
        while not stop.wait(1):
            try:
                got = max((f.stat().st_size for f in blobs.glob(f"{tag}*.incomplete")), default=0)
            except OSError:
                continue
            past = (past + [(time.time(), got)])[-20:]
            rate = (got - past[0][1]) / max(past[-1][0] - past[0][0], 1)
            left = f", about {max(1, round((total - got) / rate / 60))} min left" if rate > 1e4 else ""
            progress(f"Downloading the AI model, {got / 1e9:.2f} of {total / 1e9:.2f} GB{left}")
    threading.Thread(target=watch, daemon=True).start()
    try:
        return Path(hf_hub_download(repo, name)).parent
    except Exception as e:
        raise RuntimeError(f"The AI model download stopped. Press Make 3D model to carry on from there. ({e})")
    finally:
        stop.set()


def _patch(P, progress):
    """Route Hunyuan's loader through _fetch and build its parts in half precision to save memory."""
    import huggingface_hub
    import torch
    mod = sys.modules[P.__module__]

    def snapshot(repo_id, allow_patterns, **k):
        out = str(_fetch(repo_id, allow_patterns[0].split("/")[0], progress).parent)
        progress("Loading the AI model into memory. This can take a few minutes")
        return out
    huggingface_hub.snapshot_download = snapshot
    if not hasattr(mod, "_photo3d"):
        mod._photo3d = original = mod.instantiate_from_config

        def build(config, **k):
            if ".models." not in config.get("target", ""):
                return original(config, **k)
            torch.set_default_dtype(torch.float16)
            try:
                return original(config, **k)
            finally:
                torch.set_default_dtype(torch.float32)
        mod.instantiate_from_config = build


class Decoder:
    """Measure the shape on a half-size grid, then at full detail only near its surface."""
    say = staticmethod(lambda s: None)
    keep, last = False, None

    def __call__(self, latents, geo_decoder, bounds=1.01, num_chunks=20000, octree_resolution=256,
                 mc_level=0.0, **k):
        import numpy as np
        import torch
        from scipy import ndimage as ndi
        n = int(octree_resolution) // 2 * 2
        step = 2 * bounds / n

        def sample(ijk, label):
            out = np.empty(len(ijk), np.float32)
            for a in range(0, len(ijk), num_chunks):
                q = torch.from_numpy(ijk[a:a + num_chunks].astype(np.float32) * step - bounds)
                q = q.to(latents.device, latents.dtype)[None]
                out[a:a + num_chunks] = geo_decoder(queries=q, latents=latents).float().cpu().numpy().ravel()
                if a // num_chunks % 20 == 0:
                    self.say(f"{label}, {100 * a // len(ijk)}%")
            return out
        with torch.no_grad():
            c = n // 2 + 1
            low = sample(np.stack(np.unravel_index(np.arange(c**3), (c,) * 3), 1) * 2,
                         "Measuring the shape").reshape(c, c, c)
            full = ndi.zoom(low, (n + 1) / c, order=1, grid_mode=False)
            near = (ndi.maximum_filter(low, 3) > mc_level) & (ndi.minimum_filter(low, 3) < mc_level)
            near |= np.abs(low - mc_level) < 0.95
            fine = np.zeros((n + 1,) * 3, bool)
            fine[::2, ::2, ::2] = near
            ijk = np.argwhere(ndi.maximum_filter(fine, 3))
            full[tuple(ijk.T)] = sample(ijk, "Adding fine detail")
        if self.keep:
            self.last = full
        return torch.from_numpy(full)[None]


def status():
    if not (SRC / "hy3dgen").exists() or importlib.util.find_spec("torch") is None:
        return {"ready": False, "why": "The AI parts are not installed yet. Open Setup to download them."}
    try:
        import torch
    except Exception as e:
        return {"ready": False, "why": f"PyTorch would not start: {e}"}
    if not torch.cuda.is_available():
        return {"ready": False, "why": "No usable NVIDIA graphics card was found, or its driver is too old."}
    d = torch.cuda.get_device_properties(0)
    return {"ready": True, "gpu": d.name, "vram": round(d.total_memory / 2**30, 1)}


def _low_memory(pipe, torch):
    """Keep only the part in use on the card, for cards under 10 GB."""
    enc, exp = pipe.encode_cond, pipe._export

    def encode(*a, **k):
        pipe.conditioner.to(DEV)
        out = enc(*a, **k)
        pipe.conditioner.to("cpu")
        torch.cuda.empty_cache()
        pipe.model.to(DEV)
        return out

    def export(*a, **k):
        pipe.model.to("cpu")
        torch.cuda.empty_cache()
        pipe.vae.to(DEV)
        out = exp(*a, **k)
        pipe.vae.to("cpu")
        torch.cuda.empty_cache()
        return out

    pipe.encode_cond, pipe._export = encode, export
    pipe.device = torch.device(DEV)


def _load(quality, progress):
    global _pipe, _kind
    if _kind == quality:
        return _pipe
    import gc
    import torch
    _pipe = _kind = None
    gc.collect()
    torch.cuda.empty_cache()
    if str(SRC) not in sys.path:
        sys.path.insert(0, str(SRC))
    from hy3dgen.shapegen import Hunyuan3DDiTFlowMatchingPipeline as P
    _patch(P, progress)
    progress("Loading the AI model")
    low = torch.cuda.get_device_properties(0).total_memory < 10 * 2**30
    fast = quality == "fast"
    pipe = P.from_pretrained("tencent/Hunyuan3D-2mv", variant="fp16", device="cpu" if low else DEV,
                             subfolder="hunyuan3d-dit-v2-mv-turbo" if fast else "hunyuan3d-dit-v2-mv")
    if fast:
        pipe.enable_flashvdm()
    else:
        pipe.vae.volume_decoder = Decoder()
    if low:
        _low_memory(pipe, torch)
    _pipe, _kind = pipe, quality
    return pipe


def generate(views, quality="fast", octree=320, seed=1234, progress=lambda s: None):
    import torch
    import trimesh
    global _pipe, _kind
    pipe = _load(quality, progress)
    steps = 5 if quality == "fast" else 30
    step, count = pipe.scheduler.step, [0]

    def counted(*a, **k):
        count[0] += 1
        progress(f"Sculpting, step {count[0]} of {steps}")
        return step(*a, **k)
    pipe.scheduler.step = counted
    if isinstance(pipe.vae.volume_decoder, Decoder):
        pipe.vae.volume_decoder.say = progress
    progress("Studying your pictures")
    try:
        mesh = pipe(image=dict(views), num_inference_steps=steps,
                    octree_resolution=int(octree), num_chunks=20000,
                    generator=torch.manual_seed(int(seed)), output_type="trimesh")[0]
    except torch.cuda.OutOfMemoryError:
        _pipe = _kind = None
        torch.cuda.empty_cache()
        raise RuntimeError("The graphics card ran out of memory. Close other programs, or lower Detail.")
    finally:
        pipe.scheduler.step = step
    if mesh is None:
        raise RuntimeError("The AI model returned an empty shape. Try another seed or cleaner pictures.")
    v = mesh.vertices  # model frame: y up, front towards +z
    return trimesh.Trimesh(v[:, [0, 2, 1]] * [1, -1, 1], mesh.faces, process=True)


def volume(images, seed, progress=lambda s: None, size=512):
    """One section as a volume instead of a mesh, for sections.py."""
    import torch
    pipe = _load("best", progress)
    step, count, surface, dec = pipe.scheduler.step, [0], pipe.vae.surface_extractor, pipe.vae.volume_decoder

    def counted(*a, **k):
        count[0] += 1
        progress(f"sculpting, step {count[0]} of 30")
        return step(*a, **k)
    pipe.scheduler.step = counted
    dec.say, dec.keep = progress, True
    pipe.vae.surface_extractor = lambda grid, **k: [None] * len(grid)
    try:
        progress("studying the pictures")
        pipe(image=dict(images), num_inference_steps=30, octree_resolution=size, num_chunks=20000,
             generator=torch.manual_seed(int(seed)), output_type="trimesh")
        out = dec.last
    except torch.cuda.OutOfMemoryError:
        torch.cuda.empty_cache()
        raise RuntimeError("The graphics card ran out of memory. Close other programs, then press Make 3D model to carry on.")
    finally:
        pipe.scheduler.step, pipe.vae.surface_extractor = step, surface
        dec.keep, dec.last = False, None
    return out
