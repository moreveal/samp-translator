"""Offline size/quality probe only. The reader dequantizes into FP32 on CPU."""
from pathlib import Path
import shutil

from safetensors import safe_open
from safetensors.torch import save_file
import torch
from transformers import BertConfig, BertModel

root = Path("target/audit2")
source = root / "awesome-align-with-co"
packed = root / "awesome-q4"
GROUP = 64
CHUNK = GROUP * 8192


@torch.inference_mode()
def prepare():
    torch.set_num_threads(4)
    packed.mkdir(exist_ok=True)
    model = BertModel.from_pretrained(source, add_pooling_layer=False, weights_only=True).eval()
    model.encoder.layer = model.encoder.layer[:8]
    model.config.num_hidden_layers = 8
    model.config.save_pretrained(packed)
    for name in ("vocab.txt", "tokenizer_config.json"):
        shutil.copyfile(source / name, packed / name)
    tensors = {}
    for key, weight in model.state_dict().items():
        if weight.ndim == 1:
            tensors[key] = weight.contiguous()
            continue
        assert weight.numel() % GROUP == 0
        data, scales = [], []
        for chunk in weight.flatten().split(CHUNK):
            groups = chunk.view(-1, GROUP)
            scale = (groups.abs().amax(dim=1, keepdim=True) / 7).clamp_min(1e-7)
            values = ((groups / scale).round().clamp(-7, 7) + 7).to(torch.uint8)
            data.append(values[:, ::2] | (values[:, 1::2] << 4))
            scales.append(scale.half())
        tensors[key + ".q4"] = torch.cat(data)
        tensors[key + ".scale"] = torch.cat(scales)
    save_file(tensors, packed / "q4.safetensors")
    print("q4 artifacts bytes", sum((packed / name).stat().st_size for name in
          ("vocab.txt", "tokenizer_config.json", "config.json", "q4.safetensors")))


@torch.inference_mode()
def load():
    model = BertModel(BertConfig.from_pretrained(packed), add_pooling_layer=False).eval()
    with safe_open(packed / "q4.safetensors", framework="pt", device="cpu") as file:
        for key, weight in model.state_dict().items():
            if weight.ndim == 1:
                weight.copy_(file.get_tensor(key))
                continue
            data = file.get_tensor(key + ".q4")
            scales = file.get_tensor(key + ".scale")
            assert scales.shape == (weight.numel() // GROUP, 1)
            assert data.shape == (weight.numel() // GROUP, GROUP // 2)
            for i, chunk in enumerate(weight.flatten().split(CHUNK)):
                begin = i * (CHUNK // GROUP)
                end = begin + chunk.numel() // GROUP
                block = data[begin:end]
                decoded = torch.stack((block & 15, block >> 4), dim=-1).view(-1, GROUP)
                chunk.copy_(((decoded.float() - 7) * scales[begin:end]).flatten())
    return model


if __name__ == "__main__":
    prepare()
