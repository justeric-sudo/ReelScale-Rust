"""Build a tools-free portable release from the two already-built EXEs."""
import argparse
from pathlib import Path
import hashlib, re, zipfile, struct

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("binaries", type=Path)
parser.add_argument("output", type=Path)
parser.add_argument("--signed", action="store_true",
                    help="Name a release signed only after external Authenticode verification")
args = parser.parse_args()
root = Path(__file__).resolve().parent.parent
version = re.search(r'^version = "([^"]+)"', (root / "Cargo.toml").read_text(), re.M).group(1)
args.output.mkdir(parents=True, exist_ok=True)
name = f"ReelScale-{version}-Windows-x64-{'Signed-' if args.signed else ''}Portable.zip"
out = args.output / name
def sha(data):
    return hashlib.sha256(data).hexdigest()
with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED, compresslevel=6) as archive:
    for exe, expected in (("ReelScale-gui.exe", 2), ("ReelScale-terminal.exe", 3)):
        data = (args.binaries / exe).read_bytes()
        pe = struct.unpack_from("<I", data, 60)[0]
        if data[:2] != b"MZ" or data[pe:pe+4] != b"PE\0\0" or struct.unpack_from("<H", data, pe+4)[0] != 0x8664 or struct.unpack_from("<H", data, pe+24+68)[0] != expected:
            raise ValueError(f"Incorrect executable architecture/subsystem: {exe}")
        archive.writestr(exe, data)
        archive.writestr(exe + ".sha256", sha(data) + "  " + exe + "\n")
    for filename in ("LICENSE", "README.md", "THIRD-PARTY-NOTICES.txt", "PRIVACY.md", "SECURITY.md", "CODE-SIGNING.md", "example-job.json", "VALIDATION.txt"):
        if (root / filename).is_file():
            archive.write(root / filename, filename)
    for path in sorted((root / "licenses").rglob("*")):
        if path.is_file():
            archive.write(path, path.relative_to(root).as_posix())
    archive.write(root / "advanced/MMAGIC-LICENSE.txt", "licenses/MMAGIC-LICENSE.txt")
    for filename in ("ReelScale.ico", "ReelScale-Icon.png"):
        archive.write(root / "assets" / filename, "assets/" + filename)
with zipfile.ZipFile(out) as archive:
    if archive.testzip():
        raise ValueError("Corrupted release")
    entries = archive.namelist()
    required = {"ReelScale-gui.exe", "ReelScale-terminal.exe",
                "ReelScale-gui.exe.sha256", "ReelScale-terminal.exe.sha256",
                "LICENSE", "README.md", "THIRD-PARTY-NOTICES.txt",
                "licenses/MMAGIC-LICENSE.txt", "assets/ReelScale.ico",
                "assets/ReelScale-Icon.png"}
    if not required.issubset(entries) or any(e.startswith("ReelScale/") for e in entries):
        raise ValueError("Portable ZIP must contain executables and documentation at its root")
    if len(entries) != len(set(entries)):
        raise ValueError("Duplicate archive entries")
(out.parent / "SHA256SUMS.txt").write_text(sha(out.read_bytes()) + "  " + out.name + "\n")
print(out)
