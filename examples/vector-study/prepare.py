"""Generate a fresh synthetic corpus in an empty working directory."""
import math
import random
from array import array

rng = random.Random(731)
with open("vectors.bin", "xb") as binary, open("vectors.txt", "x") as rows:
    for i in range(1, 50056):
        values = [b - 127.5 for b in rng.randbytes(384)]
        norm = math.sqrt(sum(x * x for x in values))
        v = array("f", (x / norm for x in values))
        v.tofile(binary)
        rows.write(f"{i}|{i % 40}|{int(i % 7 != 0)}|[" +
                   ",".join(format(x, ".9g") for x in v) + "]\n")
