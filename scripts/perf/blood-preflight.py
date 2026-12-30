"""Measure two native, read-only preflight implementations on the same APFS tree."""

import json
from pathlib import Path
import re
import statistics
import subprocess
import sys
import tempfile

PROBE = r"""
#include <fcntl.h>
#include <stdint.h>
#include <sys/stat.h>
#include <unistd.h>

extern int32_t devtrim_uv_permanent_preflight(int32_t, uint64_t, uint64_t, uint32_t);
int main(int argc, char **argv) {
    if (argc != 2) return 2;
    int dir = open(argv[1], O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC);
    struct stat st;
    if (dir < 0 || fstat(dir, &st)) return 2;
    int safe = devtrim_uv_permanent_preflight(dir, (uint32_t)st.st_dev, st.st_ino, st.st_gen);
    if (close(dir)) return 2;
    return safe == 1 ? 0 : 1;
}
"""


def sample(probe, root):
    result = subprocess.run(["/usr/bin/time", "-lp", probe, root], capture_output=True,
                            text=True, check=True, timeout=60)
    rss = re.search(r"(\d+)\s+maximum resident set size", result.stderr)
    elapsed = re.search(r"real\s+(\d+(?:\.\d+)?)", result.stderr)
    if not rss or not elapsed:
        raise ValueError(result.stderr)
    return [float(elapsed[1]), int(rss[1])]


def main(previous, current):
    with tempfile.TemporaryDirectory(dir="/private/tmp", prefix="devtrim-preflight-") as folder:
        base = Path(folder)
        root = base / ".cache/uv"
        root.mkdir(parents=True)
        (root / "CACHEDIR.TAG").write_text("Signature: 8a477f597d28d172789f06886806bc55\n")
        for i in range(32):
            bucket = root / f"sdists-v{i}"
            bucket.mkdir()
            (bucket / ".git").touch()
            for j in range(1024):
                (bucket / f"entry-{j}").touch()
        probes = [base / "previous", base / "current"]
        for probe, repo in zip(probes, [previous, current]):
            subprocess.run(["/usr/bin/clang", "-O2", "-x", "c", "-", repo / "blood/trash_move.c",
                            repo / "blood/volume.c", "-framework", "Foundation", "-lobjc", "-o", probe],
                           input=PROBE, text=True, check=True, timeout=60)
            sample(probe, root)
        pairs = [[], []]
        for i in range(8):
            for side in (i % 2, 1 - i % 2):
                pairs[side].append(sample(probes[side], root))
        (root / "sdists-v31/.git").write_text("gitdir: ../checkout\n")
        for probe in probes:
            if subprocess.run([probe, root], timeout=60).returncode != 1:
                raise RuntimeError("nonempty Git marker must fail preflight")
        if (root / ".lock").exists():
            raise RuntimeError("preflight created the cache lock")
        print(json.dumps(dict(files=32768, samples_seconds_rss_bytes=pairs,
                              median_peak_rss_bytes=[statistics.median(x[1] for x in side) for side in pairs],
                              median_seconds=[statistics.median(x[0] for x in side) for side in pairs])))


if __name__ == "__main__":
    if sys.platform != "darwin" or len(sys.argv) != 3:
        sys.exit("On macOS, pass the two trusted source roots to compare.")
    main(Path(sys.argv[1]).resolve(strict=True), Path(sys.argv[2]).resolve(strict=True))
