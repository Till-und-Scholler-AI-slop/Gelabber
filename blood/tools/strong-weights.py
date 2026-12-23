#!/usr/bin/env python3
"""usage: uv run --with onnx --with numpy tools/strong-weights.py MODEL.tar.gz dsp/strong.weights
Writes the weights of DeepFilterNet3 (models/DeepFilterNet3_onnx.tar.gz at commit 7b14b89 of github.com/Rikorose/DeepFilterNet,
MIT or Apache-2.0) as half floats, in the order in which dsp/strong_model.blood reads them."""
import io, re, sys, tarfile, numpy as np, onnx
from onnx import numpy_helper as nh
tar = tarfile.open(sys.argv[1])
def graph(name):
    g = onnx.load_model(io.BytesIO(tar.extractfile(next(m for m in tar if m.name.endswith(name + ".onnx"))).read())).graph
    known = {i.name: nh.to_array(i) for i in g.initializer}
    for n in g.node:
        if n.op_type == "Constant": known[n.output[0]] = nh.to_array(n.attribute[0].t)
    # The weights of each node that has any, in the order of the graph.
    return [[known[i] for i in n.input[1:] if i in known and known[i].size > 0] for n in g.node if n.op_type in ("Conv", "ConvTranspose", "Einsum", "GRU")], known, g
out, sizes = [], []
def put(a): out.append(a.astype("<f2").tobytes()); sizes.append(a.size)
for name in ("enc", "erb_dec", "df_dec"):
    layers, known, g = graph(name)
    for layer in layers:
        for a in layer: put(a)
    # What decides about the local signal-to-noise ratio is a plain matrix.
    if name == "enc":
        put(next(known[i] for n in g.node if n.op_type == "MatMul" for i in n.input if i in known))
        put(next(a for k, a in known.items() if k.endswith("lsnr_fc.0.bias")))
open(sys.argv[2], "wb").write(b"".join(out))
print(sum(sizes), "numbers:", sizes)
