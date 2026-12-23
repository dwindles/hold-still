"""Writes the enlarge model as ONNX from Real-ESRGAN's published weights (BSD-3-Clause).

    python -I studio/enlarge_model.py realesr-general-x4v3.pth enlarge.onnx

The network is a chain of 3x3 convolutions with PReLU, then a 4x pixel shuffle. The picture itself,
enlarged by repeating pixels, is added by the app (crates/ml), not here. Only tensors are read from
the weight file: nothing stored in it is run.
"""
import io, pickle, struct, sys, zipfile
from collections import OrderedDict


class Weights(pickle.Unpickler):
    def find_class(self, module, name):
        if (module, name) == ("collections", "OrderedDict"):
            return OrderedDict
        if (module, name) == ("torch._utils", "_rebuild_tensor_v2"):
            return lambda storage, offset, size, stride, *_: (storage, offset, tuple(size), tuple(stride))
        if (module, name) == ("torch", "FloatStorage"):
            return "float32"
        raise pickle.UnpicklingError(f"refused {module}.{name}")

    def persistent_load(self, pid):
        kind, dtype, key = pid[0], pid[1], pid[2]
        assert (kind, dtype) == ("storage", "float32")
        return key


def varint(n):
    out = b""
    while n > 127:
        out += bytes([n & 127 | 128])
        n >>= 7
    return out + bytes([n])


def num(field, value):
    return varint(field << 3) + varint(value)


def data(field, value):
    value = value.encode() if isinstance(value, str) else value
    return varint(field << 3 | 2) + varint(len(value)) + value


def ints(name, values):
    return data(5, data(1, name) + b"".join(num(8, v) for v in values) + num(20, 7))


def node(op, inputs, output, attributes=b""):
    return data(1, b"".join(data(1, i) for i in inputs) + data(2, output) + data(3, output) + data(4, op) + attributes)


def tensor(name, dims, raw):
    return data(5, b"".join(num(1, d) for d in dims) + num(2, 1) + data(8, name) + data(9, raw))


def port(field, name, channels, height, width):
    dims = data(1, num(1, 1)) + data(1, num(1, channels)) + data(1, data(2, height)) + data(1, data(2, width))
    return data(field, data(1, name) + data(2, data(1, num(1, 1) + data(2, dims))))


def main(source, target):
    archive = zipfile.ZipFile(source)
    root = next(n for n in archive.namelist() if n.endswith("/data.pkl"))[: -len("data.pkl")]
    state = Weights(io.BytesIO(archive.read(root + "data.pkl"))).load()
    state = state.get("params", state)

    def raw(name, shape=None):
        key, offset, size, stride = state[name]
        count, expected = 1, []
        for s in reversed(size):
            expected.insert(0, count)
            count *= s
        assert offset == 0 and stride == tuple(expected), name
        blob = archive.read(f"{root}data/{key}")
        assert len(blob) == 4 * count, name
        return tensor(name, shape or size, blob)

    last = max(int(k.split(".")[1]) for k in state)
    nodes, weights, at = b"", b"", "picture"
    for i in range(last + 1):
        name = f"body.{i}"
        if f"{name}.bias" in state:
            weights += raw(f"{name}.weight") + raw(f"{name}.bias")
            nodes += node("Conv", [at, f"{name}.weight", f"{name}.bias"], f"x{i}", ints("kernel_shape", [3, 3]) + ints("pads", [1, 1, 1, 1]))
        else:
            weights += raw(f"{name}.weight", (state[f"{name}.weight"][2][0], 1, 1))
            nodes += node("PRelu", [at, f"{name}.weight"], f"x{i}")
        at = f"x{i}"
    size = data(5, data(1, "blocksize") + num(3, 4) + num(20, 2))
    mode = data(5, data(1, "mode") + data(4, "CRD") + num(20, 3))
    nodes += node("DepthToSpace", [at], "detail", size + mode)
    graph = nodes + data(2, "enlarge") + weights + port(11, "picture", 3, "h", "w") + port(12, "detail", 3, "H", "W")
    with open(target, "wb") as out:
        out.write(num(1, 7) + data(2, "studio/enlarge_model.py") + data(7, graph) + data(8, data(1, "") + num(2, 13)))
    print(f"{target}: {last + 1} steps")


main(*sys.argv[1:])
